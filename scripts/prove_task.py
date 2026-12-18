#!/usr/bin/env python3
"""
Red/green proof runner for one BACKLOG task.

For every acceptance-criterion `proof` (`path::test_symbol`):
1. RED:   revert the task's implementation files to HEAD (or substitute working-tree
          `#[cfg(test)]` blocks into HEAD for same-file Rust tests) and run the proof;
          it must FAIL.
2. GREEN: restore the implementation and run the proof; it must PASS.

Test-only tasks (no implementation files in the diff) record RED as `skipped`.
Results land in `factory/proofs/<TASK>.json`, which `factory_check.py` requires before a
task with structured criteria may be `done`.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import socket
import stat
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from factory_check import (  # noqa: E402
    BOOKKEEPING_FILES,
    PROOF_DIR,
    PROOF_RE,
    ROOT,
    backlog_tasks,
    changed_files,
    has_proof_definition,
    load_json,
    sha256_file,
    strip_code_comments,
)

WASM_BUILD = ["wasm-pack", "build", "crates/canvas-wasm", "--target", "web", "--out-dir", "../../web/pkg"]
WEB_BUILD = ["npm", "--prefix", "web", "run", "build"]
BOMBADIL_ENV_ERRORS = (
    "Port 8787 is already serving",
    "Port 4173 is already serving",
    "collab-server binary missing",
    "Vite preview server failed to start",
    "collab-server failed to start",
)


class ProveAbortError(Exception):
    """Raised when an environment, prebuild, or structural error prevents proving."""


def is_port_busy(port: int) -> bool:
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=0.5):
            return True
    except OSError:
        return False


def _print_captured(label: str, res: subprocess.CompletedProcess[str]) -> None:
    out = (res.stdout or "").strip()
    err = (res.stderr or "").strip()
    if out:
        print(f"--- {label} stdout ---\n{out}", file=sys.stderr)
    if err:
        print(f"--- {label} stderr ---\n{err}", file=sys.stderr)


def _is_ident_char(ch: str) -> bool:
    return ch.isalnum() or ch == "_"


def _skip_rust_comment_or_literal(text: str, i: int) -> int:
    """If text[i:] starts a Rust comment or string/char literal, return index after it; else i."""
    n = len(text)
    ch = text[i]
    nxt = text[i + 1] if i + 1 < n else ""

    if ch == "/" and nxt == "/":
        j = i + 2
        while j < n and text[j] != "\n":
            j += 1
        return j

    if ch == "/" and nxt == "*":
        depth = 1
        j = i + 2
        while j < n and depth > 0:
            if text[j] == "/" and j + 1 < n and text[j + 1] == "*":
                depth += 1
                j += 2
            elif text[j] == "*" and j + 1 < n and text[j + 1] == "/":
                depth -= 1
                j += 2
            else:
                j += 1
        return j

    if ch in {"r", "b", "c"} and (i == 0 or not _is_ident_char(text[i - 1])):
        j = i
        if ch in {"b", "c"} and j + 1 < n and text[j + 1] == "r":
            j += 1
        if text[j] == "r":
            k = j + 1
            while k < n and text[k] == "#":
                k += 1
            if k < n and text[k] == '"':
                hashes = k - (j + 1)
                closing = '"' + ("#" * hashes)
                end = text.find(closing, k + 1)
                return n if end == -1 else end + len(closing)
        if ch in {"b", "c"} and i + 1 < n and text[i + 1] == '"':
            j = i + 2
            while j < n:
                if text[j] == "\\":
                    j += 2
                elif text[j] == '"':
                    return j + 1
                else:
                    j += 1
            return n
        if ch == "b" and i + 1 < n and text[i + 1] == "'":
            i = i + 1
            ch = "'"

    if ch == '"':
        j = i + 1
        while j < n:
            if text[j] == "\\":
                j += 2
            elif text[j] == '"':
                return j + 1
            else:
                j += 1
        return n

    if ch == "'":
        if i + 1 < n and text[i + 1] == "\\":
            j = i + 2
            while j < n and text[j] != "\n":
                if text[j] == "'":
                    return j + 1
                j += 1
            return i + 1
        if i + 2 < n and text[i + 1] != "\n" and text[i + 2] == "'":
            return i + 3
        return i

    return i


def _skip_rust_ws_and_comments(text: str, i: int) -> int:
    n = len(text)
    while i < n:
        if text[i].isspace():
            i += 1
            continue
        if text[i] == "/" and i + 1 < n and text[i + 1] in {"/", "*"}:
            i = _skip_rust_comment_or_literal(text, i)
            continue
        break
    return i


def _skip_rust_balanced(text: str, i: int, open_ch: str, close_ch: str) -> int | None:
    if i >= len(text) or text[i] != open_ch:
        return None
    depth = 1
    j = i + 1
    n = len(text)
    while j < n and depth > 0:
        skipped = _skip_rust_comment_or_literal(text, j)
        if skipped != j:
            j = skipped
            continue
        if text[j] == open_ch:
            depth += 1
        elif text[j] == close_ch:
            depth -= 1
        j += 1
    return j if depth == 0 else None


CFG_TEST_RE = re.compile(r"#\[\s*cfg\s*\(\s*test\s*\)\s*\]")
MOD_IDENT_RE = re.compile(r"mod\s+([A-Za-z_][A-Za-z0-9_]*)\b")
PUB_PREFIX_RE = re.compile(r"pub(?:\s*\([^)]*\))?\s+")


def find_rust_cfg_test_blocks(text: str, rel: str) -> list[tuple[int, int, str]]:
    """Locate all `#[cfg(test)] ... mod <ident> { ... }` blocks outside comments/literals."""
    blocks: list[tuple[int, int, str]] = []
    i = 0
    n = len(text)
    while i < n:
        skipped = _skip_rust_comment_or_literal(text, i)
        if skipped != i:
            i = skipped
            continue
        if text[i] == "#":
            m = CFG_TEST_RE.match(text, i)
            if m:
                block_start = i
                j = _skip_rust_ws_and_comments(text, m.end())
                while j < n and text[j] == "#" and j + 1 < n and text[j + 1] == "[":
                    attr_end = _skip_rust_balanced(text, j + 1, "[", "]")
                    if attr_end is None:
                        raise ProveAbortError(f"{rel}: unclosed attribute after #[cfg(test)]")
                    j = _skip_rust_ws_and_comments(text, attr_end)
                pub_m = PUB_PREFIX_RE.match(text, j)
                if pub_m:
                    j = _skip_rust_ws_and_comments(text, pub_m.end())
                mod_m = MOD_IDENT_RE.match(text, j)
                if mod_m:
                    mod_name = mod_m.group(1)
                    k = _skip_rust_ws_and_comments(text, mod_m.end())
                    if k < n and text[k] == "{":
                        end_idx = _skip_rust_balanced(text, k, "{", "}")
                        if end_idx is None:
                            raise ProveAbortError(
                                f"{rel}: unclosed #[cfg(test)] mod {mod_name} block"
                            )
                        blocks.append((block_start, end_idx, mod_name))
                        i = end_idx
                        continue
                    if k < n and text[k] == ";":
                        raise ProveAbortError(
                            f"{rel}: external #[cfg(test)] mod {mod_name}; cannot be substituted"
                        )
                    raise ProveAbortError(
                        f"{rel}: unexpected token after #[cfg(test)] mod {mod_name}"
                    )
        i += 1
    return blocks


def build_rust_red_version(head_text: str, working_text: str, rel: str) -> str:
    working_blocks = find_rust_cfg_test_blocks(working_text, rel)
    if not working_blocks:
        raise ProveAbortError(
            f"{rel}: cannot locate #[cfg(test)] mod <name> {{ ... }} block in working tree"
        )
    working_names = [name for _, _, name in working_blocks]
    if len(set(working_names)) != len(working_names):
        raise ProveAbortError(f"{rel}: duplicate #[cfg(test)] module names in working tree: {working_names}")

    head_blocks = find_rust_cfg_test_blocks(head_text, rel)
    head_names = [name for _, _, name in head_blocks]
    if len(set(head_names)) != len(head_names):
        raise ProveAbortError(f"{rel}: duplicate #[cfg(test)] module names in HEAD: {head_names}")

    working_by_name = {name: working_text[s:e] for s, e, name in working_blocks}

    if not head_blocks:
        appended = "\n\n".join(working_text[s:e] for s, e, _ in working_blocks)
        return head_text.rstrip() + "\n\n" + appended + "\n"

    if len(head_blocks) == 1 and len(working_blocks) == 1:
        hs, he, _ = head_blocks[0]
        ws, we, _ = working_blocks[0]
        return head_text[:hs] + working_text[ws:we] + head_text[he:]

    missing = [name for name in head_names if name not in working_by_name]
    if missing:
        raise ProveAbortError(
            f"{rel}: ambiguous #[cfg(test)] modules between HEAD ({head_names}) and working tree ({working_names})"
        )

    out = head_text
    for hs, he, name in reversed(head_blocks):
        out = out[:hs] + working_by_name[name] + out[he:]

    extra = [working_by_name[name] for name in working_names if name not in set(head_names)]
    if extra:
        out = out.rstrip() + "\n\n" + "\n\n".join(extra) + "\n"
    return out


def proof_kind(proof: str) -> str:
    rel, _ = proof.split("::", 1)
    parts = Path(rel).parts
    if parts[0] == "crates" and rel.endswith(".rs"):
        return "rust"
    if rel.startswith("web/tests/contract/") and rel.endswith(".mjs"):
        return "contract"
    if rel.startswith("web/tests/bombadil/") and rel.endswith(".ts"):
        return "bombadil"
    raise ProveAbortError(
        f"No proof runner for '{proof}' "
        "(supported: crates/**/*.rs, web/tests/contract/*.mjs, web/tests/bombadil/*.ts)"
    )


def needs_web_prebuilds(proofs: list[str]) -> bool:
    return any(proof_kind(p) in {"contract", "bombadil"} for p in proofs)


def run_prebuild(cmd: list[str], label: str) -> None:
    res = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
    if res.returncode != 0:
        _print_captured(label, res)
        raise ProveAbortError(f"Prebuild failed ({' '.join(cmd)})")


def _find_actions_export_span(text: str) -> tuple[int, int] | None:
    m = re.search(r"export\s+const\s+actions\s*=", text)
    if not m:
        return None
    i = m.end()
    n = len(text)
    depth = 0
    while i < n:
        ch = text[i]
        if ch in {'"', "'", "`"}:
            quote = ch
            i += 1
            while i < n:
                if text[i] == "\\":
                    i += 2
                elif text[i] == quote:
                    i += 1
                    break
                else:
                    i += 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            i += 2
            while i < n and text[i] != "\n":
                i += 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            end = text.find("*/", i + 2)
            i = n if end == -1 else end + 2
            continue
        if ch in {"(", "[", "{"}:
            depth += 1
        elif ch in {")", "]", "}"}:
            depth -= 1
        elif ch == ";" and depth == 0:
            return (m.start(), i + 1)
        i += 1
    return None


def build_focused_bombadil_spec(spec_text: str, symbol: str, rel: str) -> tuple[str, bool]:
    """Return (focused_spec_text, is_custom_action) for deterministic Bombadil proof execution."""
    stripped = strip_code_comments(spec_text, ".ts")
    action_m = re.search(
        rf"""\b(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*=\s*(?:registerCustomAction|checkedAction)\s*\(\s*["']{re.escape(symbol)}["']""",
        stripped,
    )
    if action_m:
        var_name = action_m.group(1)
        span = _find_actions_export_span(spec_text)
        if span is None:
            raise ProveAbortError(f"{rel}: cannot locate 'export const actions = ...;' to focus on '{symbol}'")
        focused = spec_text[: span[0]] + f"export const actions = weighted([[1, {var_name}()]]);" + spec_text[span[1] :]
        focused = re.sub(
            r'export\s+\*\s+from\s+["\']@antithesishq/bombadil/browser/defaults["\']\s*;',
            'export { noHttpErrorCodes, noUncaughtExceptions, noUnhandledPromiseRejections, noConsoleErrors } from "@antithesishq/bombadil/browser/defaults";',
            focused,
        )
        focused = re.sub(
            rf"^export\s+(const\s+(?!workbenchMountsWithWasm\b|{re.escape(symbol)}\b)\w+\s*=\s*eventually\b)",
            r"\1",
            focused,
            flags=re.MULTILINE,
        )
        return focused, True

    if re.search(
        rf"^\s*export\s+(?:const|let|var|function)\s+{re.escape(symbol)}\b",
        stripped,
        re.MULTILINE,
    ):
        return spec_text, False

    raise ProveAbortError(
        f"{rel}: '{symbol}' is neither a registerCustomAction nor an exported Bombadil property"
    )


def verify_bombadil_trace(trace_path: Path, symbol: str, is_custom_action: bool) -> bool:
    if not trace_path.is_file():
        return False
    bombadil_bin = ROOT / "node_modules" / ".bin" / "bombadil"
    res = subprocess.run(
        [str(bombadil_bin), "trace", "--json", str(trace_path)],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if res.returncode != 0:
        return False
    saw_state = False
    for line in res.stdout.splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            entry = json.loads(line)
        except json.JSONDecodeError:
            continue
        if "metadata" in entry:
            saw_state = True
            action = entry["metadata"].get("action")
        else:
            action = entry.get("action")
        if is_custom_action and isinstance(action, dict):
            custom = action.get("Custom")
            if isinstance(custom, dict) and custom.get("name") == symbol:
                return True
    return (not is_custom_action) and saw_state


def match_rust_test_result(stdout: str, returncode: int, symbol: str) -> str:
    """Classify a `cargo test` run as 'pass', 'fail', 'not_run', or 'ambiguous'."""
    if returncode != 0:
        return "fail"
    matches = re.findall(
        rf"^test (?:\S+::)?{re.escape(symbol)} \.\.\. ok$", stdout, re.MULTILINE
    )
    if len(matches) == 1:
        return "pass"
    if len(matches) == 0:
        return "not_run"
    return "ambiguous"


def run_proof(proof: str, phase: str) -> str:
    """Run one proof and return 'pass', 'fail', 'not_run', or 'ambiguous'."""
    rel, symbol = proof.split("::", 1)
    kind = proof_kind(proof)

    if kind == "rust":
        crate = Path(rel).parts[1]
        res = subprocess.run(
            ["cargo", "test", "-p", crate, "--", symbol],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )
        verdict = match_rust_test_result(res.stdout, res.returncode, symbol)
        if verdict != "pass":
            if verdict in {"not_run", "ambiguous"}:
                print(
                    f"[WARN] {phase} {proof}: exact test match verdict={verdict} for '{symbol}'",
                    file=sys.stderr,
                )
            _print_captured(f"{phase} {proof}", res)
        return verdict

    if kind == "contract":
        res = subprocess.run(["node", rel], cwd=ROOT, capture_output=True, text=True)
        if res.returncode != 0:
            _print_captured(f"{phase} {proof}", res)
            return "fail"
        return "pass"

    if kind == "bombadil":
        for port in (8787, 4173):
            if is_port_busy(port):
                raise ProveAbortError(
                    f"Port {port} is already busy; Bombadil proof '{proof}' requires a clean environment"
                )
        spec_text = (ROOT / rel).read_text(encoding="utf-8")
        focused_text, is_custom_action = build_focused_bombadil_spec(spec_text, symbol, rel)
        reports_dir = ROOT / "factory" / "reports"
        reports_dir.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="prove-bombadil-", dir=reports_dir) as tmp:
            tmp_path = Path(tmp)
            spec_path = tmp_path / "focused.spec.ts"
            trace_path = tmp_path / "trace.bin"
            spec_path.write_text(focused_text, encoding="utf-8")
            env = os.environ.copy()
            env["BOMBADIL_SPEC"] = str(spec_path)
            env["BOMBADIL_TRACE_PATH"] = str(trace_path)
            env["BOMBADIL_TIME_LIMIT"] = os.environ.get("PROVE_BOMBADIL_TIME_LIMIT", "6s")
            env["BOMBADIL_SKIP_SCREENSHOTS"] = "1"
            res = subprocess.run(
                ["bash", "scripts/run_bombadil_smoke.sh"],
                cwd=ROOT,
                env=env,
                capture_output=True,
                text=True,
            )
            combined = f"{res.stdout}\n{res.stderr}"
            if res.returncode != 0 and any(tok in combined for tok in BOMBADIL_ENV_ERRORS):
                _print_captured(f"{phase} {proof}", res)
                raise ProveAbortError(f"Bombadil environment error while running '{proof}'")
            ran = verify_bombadil_trace(trace_path, symbol, is_custom_action)
            if not ran:
                _print_captured(f"{phase} {proof}", res)
                print(
                    f"[WARN] {phase} {proof}: target symbol '{symbol}' did not demonstrably execute in trace",
                    file=sys.stderr,
                )
                return "not_run"
            if res.returncode != 0:
                _print_captured(f"{phase} {proof}", res)
                return "fail"
            return "pass"

    raise ProveAbortError(f"Unhandled proof kind '{kind}' for '{proof}'")


def head_bytes(rel: str) -> bytes | None:
    res = subprocess.run(["git", "show", f"HEAD:{rel}"], cwd=ROOT, capture_output=True)
    return res.stdout if res.returncode == 0 else None


def write_or_delete(path: Path, content: bytes | None, mode: int | None = None) -> None:
    if content is None:
        path.unlink(missing_ok=True)
    else:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
        if mode is not None:
            os.chmod(path, mode)


def is_same_file_rust_proof(rel: str, head_content: bytes | None) -> bool:
    parts = Path(rel).parts
    return (
        parts[0] == "crates"
        and rel.endswith(".rs")
        and "tests" not in parts
        and head_content is not None
    )


def main() -> int:
    parser = argparse.ArgumentParser(description="Red/green proof for one BACKLOG task")
    parser.add_argument("task_id")
    args = parser.parse_args()

    record_path = ROOT / PROOF_DIR / f"{args.task_id}.json"

    try:
        tasks = {t.get("id"): t for t in backlog_tasks(load_json(ROOT / "factory" / "BACKLOG.json"))}
        task = tasks.get(args.task_id)
        if task is None:
            raise ProveAbortError(f"Unknown task {args.task_id}")
        if task.get("status") not in {"in_progress", "critic_failed"}:
            raise ProveAbortError(
                f"{args.task_id} must be in_progress or critic_failed to prove (is '{task.get('status')}')"
            )

        criteria = task.get("acceptance_criteria", [])
        if not criteria or not all(isinstance(c, dict) and isinstance(c.get("proof"), str) for c in criteria):
            raise ProveAbortError(f"{args.task_id}: every criterion needs a string 'proof'")

        proofs = list(dict.fromkeys(c["proof"] for c in criteria))
        for proof in proofs:
            if not PROOF_RE.match(proof):
                raise ProveAbortError(f"{args.task_id}: invalid proof '{proof}' (must be 'path::test_symbol')")
            proof_kind(proof)
            rel, symbol = proof.split("::", 1)
            full = ROOT / rel
            if not full.is_file():
                raise ProveAbortError(f"{args.task_id}: proof file missing: {rel}")
            if not has_proof_definition(full, symbol):
                raise ProveAbortError(f"{args.task_id}: proof symbol '{symbol}' not defined in {rel}")

        proof_files = {p.split("::", 1)[0] for p in proofs}
        changed = changed_files()
        if changed is None:
            raise ProveAbortError("git diff unavailable")
        scope = {str(p) for p in task.get("files_scope", [])}

        scope_non_proof_changed = sorted(
            rel for rel in changed if rel in scope and rel not in proof_files and rel not in BOOKKEEPING_FILES
        )

        red_overrides: dict[str, bytes | None] = {}
        for rel in scope_non_proof_changed:
            red_overrides[rel] = head_bytes(rel)

        for rel in sorted(proof_files):
            if rel not in changed or rel not in scope or rel in BOOKKEEPING_FILES:
                continue
            hb = head_bytes(rel)
            if is_same_file_rust_proof(rel, hb):
                assert hb is not None
                working_text = (ROOT / rel).read_text(encoding="utf-8")
                red_text = build_rust_red_version(hb.decode("utf-8"), working_text, rel)
                red_overrides[rel] = red_text.encode("utf-8")

        impl_files = sorted(red_overrides.keys())
        need_prebuilds = needs_web_prebuilds(proofs)
        prebuilds_fresh = False

        red: dict[str, str] = {}
        if impl_files:
            backup_dir = Path(tempfile.mkdtemp(prefix=f"prove_{args.task_id}_"))
            saved: dict[str, tuple[bytes | None, int | None]] = {}
            for rel in impl_files:
                src = ROOT / rel
                if src.exists():
                    content = src.read_bytes()
                    mode = stat.S_IMODE(src.stat().st_mode)
                    saved[rel] = (content, mode)
                    dst = backup_dir / rel
                    dst.parent.mkdir(parents=True, exist_ok=True)
                    dst.write_bytes(content)
                    os.chmod(dst, mode)
                else:
                    saved[rel] = (None, None)

            red_built_wasm = False
            red_built_web = False
            restore_failed = False
            try:
                for rel, red_content in red_overrides.items():
                    mode = saved[rel][1]
                    write_or_delete(ROOT / rel, red_content, mode)

                if need_prebuilds:
                    print("[RED]   prebuild wasm-pack + web dist")
                    run_prebuild(WASM_BUILD, "RED wasm-pack")
                    red_built_wasm = True
                    run_prebuild(WEB_BUILD, "RED web build")
                    red_built_web = True

                for proof in proofs:
                    print(f"[RED]   {proof}")
                    red[proof] = run_proof(proof, "RED")
            finally:
                try:
                    for rel, (content, mode) in saved.items():
                        write_or_delete(ROOT / rel, content, mode)
                except BaseException:
                    restore_failed = True
                    print(
                        f"[ERROR] Failed to restore working-tree files; backup preserved at: {backup_dir}",
                        file=sys.stderr,
                    )
                    raise
                if not restore_failed:
                    shutil.rmtree(backup_dir, ignore_errors=True)
                if red_built_wasm or red_built_web:
                    print("[RESTORE] rebuilding web/pkg and web dist from restored sources")
                    if red_built_wasm:
                        run_prebuild(WASM_BUILD, "RESTORE wasm-pack")
                    if red_built_web:
                        run_prebuild(WEB_BUILD, "RESTORE web build")
                    prebuilds_fresh = True
        else:
            red = {proof: "skipped" for proof in proofs}

        if need_prebuilds and not prebuilds_fresh:
            print("[GREEN] prebuild wasm-pack + web dist")
            run_prebuild(WASM_BUILD, "GREEN wasm-pack")
            run_prebuild(WEB_BUILD, "GREEN web build")

        green: dict[str, str] = {}
        for proof in proofs:
            print(f"[GREEN] {proof}")
            green[proof] = run_proof(proof, "GREEN")

        bad = [
            p
            for p in proofs
            if not (
                (red[p] == "fail" or (not impl_files and red[p] == "skipped"))
                and green[p] == "pass"
            )
        ]
        for p in proofs:
            print(f"  {p}: red={red[p]} green={green[p]}")
        if bad:
            record_path.unlink(missing_ok=True)
            print(
                f"[FAIL] {args.task_id}: proofs must fail without the implementation and pass with it: {bad}",
                file=sys.stderr,
            )
            return 1

        tracked_files = sorted(set(impl_files) | set(proof_files))
        file_hashes = {rel: sha256_file(ROOT / rel) for rel in tracked_files}
        base_sha = subprocess.run(
            ["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True
        ).stdout.strip()
        record = {
            "task": args.task_id,
            "base": base_sha,
            "impl_files": impl_files,
            "proof_files": sorted(proof_files),
            "scope_non_proof_changed": scope_non_proof_changed,
            "file_hashes": file_hashes,
            "proofs": [{"proof": p, "red": red[p], "green": green[p]} for p in proofs],
        }
        (ROOT / PROOF_DIR).mkdir(parents=True, exist_ok=True)
        record_path.write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
        print(f"[PASS] {args.task_id}: red/green proof recorded in {PROOF_DIR}/{args.task_id}.json")
        return 0
    except ProveAbortError as exc:
        record_path.unlink(missing_ok=True)
        print(f"[ABORT] {args.task_id}: {exc}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        record_path.unlink(missing_ok=True)
        print(f"\n[ABORT] {args.task_id}: interrupted", file=sys.stderr)
        return 130


if __name__ == "__main__":
    raise SystemExit(main())
