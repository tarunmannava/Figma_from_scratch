#!/usr/bin/env python3
"""
Software Factory Verification Runner.

Enforces:
1. Executable Feature Map consistency (paths, test_paths, test_commands, symbols, ui_selectors).
2. Reverse orphan-file detection (fails if source/test files were added and forgotten in feature_map.json).
3. Deterministic architecture & dependency boundaries across Rust and TypeScript.
4. Formal TLA+ spec structural check (plus TLC model check when Java + TLA2TOOLS_JAR exist).
5. Experiment log presence (`docs/EXPERIMENT_LOG.md`).
6. Per-feature verification execution (`--run-gates`) + reviewable report (`factory/reports/latest.md`).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
PROOF_RE = re.compile(r"^[^:\s]+::\S+$")
TASK_ID_RE = re.compile(r"^T\d{3}$")
ACTIVE_TASK_STATUSES = {"in_progress", "critic_failed"}
BOOKKEEPING_FILES = {"factory/BACKLOG.json", "factory/feature_map.json", "docs/EXPERIMENT_LOG.md"}
PROOF_DIR = "factory/proofs"


def strip_code_comments(text: str, suffix: str) -> str:
    if suffix not in {".rs", ".ts", ".tsx", ".js", ".mjs"}:
        return text
    out: list[str] = []
    i = 0
    n = len(text)
    is_rust = suffix == ".rs"
    while i < n:
        ch = text[i]
        nxt = text[i + 1] if i + 1 < n else ""
        if ch == "/" and nxt == "/":
            i += 2
            while i < n and text[i] != "\n":
                i += 1
            continue
        if ch == "/" and nxt == "*":
            depth = 1
            i += 2
            while i < n and depth > 0:
                if is_rust and text[i] == "/" and i + 1 < n and text[i + 1] == "*":
                    depth += 1
                    i += 2
                elif text[i] == "*" and i + 1 < n and text[i + 1] == "/":
                    depth -= 1
                    i += 2
                else:
                    if text[i] == "\n":
                        out.append("\n")
                    i += 1
            continue
        if ch == '"' or (not is_rust and ch in {"'", "`"}):
            quote = ch
            out.append(ch)
            i += 1
            while i < n:
                c = text[i]
                out.append(c)
                i += 1
                if c == "\\" and i < n:
                    out.append(text[i])
                    i += 1
                elif c == quote:
                    break
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def sha256_file(path: Path) -> str:
    try:
        if not path.is_file():
            return "<deleted>"
        return hashlib.sha256(path.read_bytes()).hexdigest()
    except OSError:
        return "<deleted>"


def has_proof_definition(path: Path, symbol: str) -> bool:
    if not path.is_file():
        return False
    stripped = strip_code_comments(path.read_text(encoding="utf-8"), path.suffix)
    sym = re.escape(symbol)
    if path.suffix == ".rs":
        return re.search(rf"\bfn\s+{sym}\s*(?:<[^>]*>)?\s*\(", stripped) is not None
    if path.suffix in {".ts", ".tsx", ".mjs", ".js"}:
        return (
            re.search(rf"\b(?:const|let|var)\s+{sym}\b\s*(?::[^=]+)?=", stripped) is not None
            or re.search(rf"\bfunction\s+{sym}\s*(?:<[^>]*>)?\s*\(", stripped) is not None
            or re.search(rf"""\b(?:registerCustomAction|checkedAction)\s*\(\s*["']{sym}["']""", stripped) is not None
        )
    return False


def load_json(path: Path) -> Any:
    with path.open("r", encoding="utf-8") as fh:
        return json.load(fh)


def collect_repo_code_files() -> set[str]:
    tracked: set[str] = set()
    crates_dir = ROOT / "crates"
    if crates_dir.exists():
        for path in crates_dir.rglob("*.rs"):
            if "target" not in path.parts:
                tracked.add(path.relative_to(ROOT).as_posix())

    for web_sub in ("web/src", "web/tests"):
        sub_dir = ROOT / web_sub
        if sub_dir.exists():
            for ext in ("*.ts", "*.tsx"):
                for path in sub_dir.rglob(ext):
                    tracked.add(path.relative_to(ROOT).as_posix())

    return tracked


def is_user_facing_feature(feat: dict[str, Any]) -> bool:
    declared = list(feat.get("paths", [])) + list(feat.get("test_paths", []))
    return any(
        str(rel).startswith("web/src/")
        or str(rel) == "web/index.html"
        or str(rel).startswith("web/tests/bombadil/")
        for rel in declared
    )


def collect_ui_source_text() -> str:
    chunks: list[str] = []
    index_html = ROOT / "web" / "index.html"
    if index_html.exists():
        chunks.append(index_html.read_text(encoding="utf-8"))
    src_dir = ROOT / "web" / "src"
    if src_dir.exists():
        for path in src_dir.rglob("*"):
            if path.is_file() and path.suffix in {".ts", ".tsx", ".css", ".html"}:
                chunks.append(path.read_text(encoding="utf-8"))
    return "\n".join(chunks)


def collect_bombadil_text() -> str:
    chunks: list[str] = []
    bombadil_dir = ROOT / "web" / "tests" / "bombadil"
    if bombadil_dir.exists():
        for path in bombadil_dir.rglob("*"):
            if path.is_file():
                chunks.append(path.read_text(encoding="utf-8"))
    return "\n".join(chunks)


def check_feature_map() -> tuple[list[str], list[dict[str, Any]]]:
    errors: list[str] = []
    fmap_path = ROOT / "factory" / "feature_map.json"
    if not fmap_path.exists():
        return [f"Missing feature map: {fmap_path}"], []

    data = load_json(fmap_path)
    features = data.get("features", [])
    if not isinstance(features, list) or not features:
        return ["feature_map.json must contain a non-empty 'features' list"], []

    seen_ids: set[str] = set()
    valid_statuses = {"planned", "scaffolded", "verified"}
    mapped_files: set[str] = set()
    active_features: list[dict[str, Any]] = []
    ui_source = collect_ui_source_text()
    bombadil_source = collect_bombadil_text()

    for feat in features:
        fid = feat.get("id", "<unknown>")
        if fid in seen_ids:
            errors.append(f"Duplicate feature id: {fid}")
        seen_ids.add(fid)

        status = feat.get("status")
        if status not in valid_statuses:
            errors.append(f"{fid}: invalid status '{status}'")
            continue

        paths = feat.get("paths", [])
        test_paths = feat.get("test_paths", [])
        test_commands = feat.get("test_commands", [])
        symbols = feat.get("required_symbols", [])
        ui_selectors = feat.get("ui_selectors", [])

        for rel in list(paths) + list(test_paths):
            mapped_files.add(rel)

        if status in {"scaffolded", "verified"}:
            active_features.append(feat)
            if not paths:
                errors.append(f"{fid}: status '{status}' requires non-empty 'paths'")
            if not test_paths:
                errors.append(f"{fid}: status '{status}' requires non-empty 'test_paths'")
            if not test_commands:
                errors.append(
                    f"{fid}: status '{status}' requires non-empty 'test_commands' describing how to test it"
                )

            combined_content = ""
            for rel in paths + test_paths:
                full = ROOT / rel
                if not full.exists():
                    errors.append(f"{fid}: declared path does not exist: {rel}")
                else:
                    combined_content += full.read_text(encoding="utf-8") + "\n"

            for sym in symbols:
                if sym not in combined_content:
                    errors.append(f"{fid}: required symbol not found in declared paths: '{sym}'")

            if is_user_facing_feature(feat) and not ui_selectors:
                errors.append(
                    f"{fid}: user-facing feature requires non-empty 'ui_selectors'"
                )

            for sel in ui_selectors:
                token = sel[1:] if sel.startswith(("#", ".")) else sel
                if token not in combined_content:
                    errors.append(
                        f"{fid}: declared ui_selector '{sel}' not found in feature paths/tests"
                    )
                if token not in ui_source:
                    errors.append(
                        f"{fid}: ui_selector '{sel}' not found in UI source (web/index.html or web/src)"
                    )
                if token not in bombadil_source:
                    errors.append(
                        f"{fid}: ui_selector '{sel}' not found in Bombadil specs (web/tests/bombadil)"
                    )

    unmapped = sorted(collect_repo_code_files() - mapped_files)
    for rel in unmapped:
        errors.append(
            f"Unmapped file '{rel}': every source/test file must belong to a feature in factory/feature_map.json"
        )

    return errors, active_features


def check_vision_and_backlog(valid_feature_ids: set[str]) -> list[str]:
    errors: list[str] = []
    agents_path = ROOT / "AGENTS.md"
    if not agents_path.exists():
        errors.append("Missing AGENTS.md at repository root")
    else:
        line_count = len(agents_path.read_text(encoding="utf-8").splitlines())
        if line_count > 45:
            errors.append(f"AGENTS.md has {line_count} lines (max 45): move rules into code/lints instead of prose")

    vision_path = ROOT / "VISION.md"
    if not vision_path.exists():
        errors.append("Missing VISION.md at repository root")
    else:
        line_count = len(vision_path.read_text(encoding="utf-8").splitlines())
        if line_count > 60:
            errors.append(f"VISION.md has {line_count} lines (max 60): keep vision concise")

    for role in ("architect.md", "executor.md", "critic.md", "retrospective.md"):
        role_path = ROOT / ".agents" / "roles" / role
        if not role_path.exists():
            errors.append(f"Missing agent role spec: .agents/roles/{role}")
        else:
            line_count = len(role_path.read_text(encoding="utf-8").splitlines())
            if line_count > 40:
                errors.append(f".agents/roles/{role} has {line_count} lines (max 40)")

    docs_dir = ROOT / "docs"
    if docs_dir.exists():
        extra_docs = sorted(
            p.name for p in docs_dir.glob("*.md") if p.name != "EXPERIMENT_LOG.md"
        )
        for name in extra_docs:
            errors.append(
                f"Prose bloat: unexpected docs/{name} (encode rules in lints/types, keep only docs/EXPERIMENT_LOG.md)"
            )

    backlog_path = ROOT / "factory" / "BACKLOG.json"
    if not backlog_path.exists():
        errors.append("Missing factory/BACKLOG.json")
        return errors

    data = load_json(backlog_path)
    max_retries = data.get("max_critic_retries", 3)
    valid_statuses = {"todo", "in_progress", "critic_failed", "done"}
    tasks = backlog_tasks(data)
    head_statuses = head_backlog_statuses()
    errors.extend(check_task_scope(tasks))
    seen_task_ids: set[str] = set()
    for task in tasks:
        tid = task.get("id", "<unknown>")
        if tid in seen_task_ids:
            errors.append(f"BACKLOG: duplicate task id '{tid}'")
        seen_task_ids.add(tid)
        escaped_from = task.get("escaped_from")
        if escaped_from is not None and (
            not isinstance(escaped_from, str) or not TASK_ID_RE.match(escaped_from) or escaped_from == tid
        ):
            errors.append(f"BACKLOG task {tid}: escaped_from must name the earlier task id (e.g. 'T026')")
        errors.extend(check_acceptance_proofs(task, head_statuses))
        fid = task.get("feature_id")
        if fid not in valid_feature_ids:
            errors.append(f"BACKLOG task {tid}: unknown feature_id '{fid}'")
        status = task.get("status")
        if status not in valid_statuses:
            errors.append(f"BACKLOG task {tid}: invalid status '{status}'")
        retries = task.get("retry_count", 0)
        if not isinstance(retries, int) or retries < 0 or retries > max_retries:
            errors.append(f"BACKLOG task {tid}: retry_count {retries} exceeds max_critic_retries {max_retries}")
        if not task.get("acceptance_criteria"):
            errors.append(f"BACKLOG task {tid}: requires non-empty acceptance_criteria")
        files_scope = [str(p) for p in task.get("files_scope", [])]
        touches_ui = any(
            p == "web/index.html" or p.startswith("web/src/ui/") for p in files_scope
        )
        criteria_text = " ".join(criterion_text(c) for c in task.get("acceptance_criteria", []))
        if touches_ui:
            visible_ok = any(
                token in criteria_text
                for token in ("visible", "Visible", "offsetWidth", "Bombadil")
            )
            if not visible_ok:
                errors.append(
                    f"BACKLOG task {tid}: UI tasks require vertical-slice acceptance_criteria mentioning visible controls or Bombadil"
                )
            keyboard_only = (
                ("Cmd+" in criteria_text or "keyboard" in criteria_text.lower())
                and "button" not in criteria_text.lower()
                and "toolbar" not in criteria_text.lower()
                and "visible" not in criteria_text.lower()
            )
            if keyboard_only:
                errors.append(
                    f"BACKLOG task {tid}: keyboard-only UI acceptance_criteria are forbidden; require visible controls"
                )

    return errors


def backlog_tasks(data: dict[str, Any]) -> list[dict[str, Any]]:
    return list(data.get("tasks") or []) + list(data.get("hotfixes") or [])


def head_backlog_statuses() -> dict[str, str]:
    res = subprocess.run(
        ["git", "show", "HEAD:factory/BACKLOG.json"], cwd=ROOT, capture_output=True, text=True
    )
    if res.returncode != 0:
        return {}
    try:
        data = json.loads(res.stdout)
    except json.JSONDecodeError:
        return {}
    if not isinstance(data, dict):
        return {}
    return {
        str(t["id"]): str(t.get("status", ""))
        for t in backlog_tasks(data)
        if isinstance(t, dict) and t.get("id")
    }


def criterion_text(criterion: Any) -> str:
    if isinstance(criterion, dict):
        return str(criterion.get("criterion", ""))
    return str(criterion)


def check_acceptance_proofs(task: dict[str, Any], head_statuses: dict[str, str] | None = None) -> list[str]:
    """Each criterion must name the test that proves it as `path::symbol`.

    Plain-string criteria are tolerated only on tasks already `done` before proofs existed.
    Proofs on `done` tasks must resolve to a real symbol; proofs on open tasks must point at
    an existing file or one inside `files_scope`, so the Executor is allowed to write it.
    """
    errors: list[str] = []
    tid = task.get("id", "<unknown>")
    status = task.get("status")
    files_scope = {str(p) for p in task.get("files_scope", [])}
    for idx, criterion in enumerate(task.get("acceptance_criteria", []), start=1):
        if isinstance(criterion, str):
            if status != "done":
                errors.append(
                    f"BACKLOG task {tid}: criterion {idx} must be "
                    '{"criterion": ..., "proof": "path::test_symbol"}'
                )
            continue
        proof = criterion.get("proof") if isinstance(criterion, dict) else None
        if not isinstance(criterion, dict) or not criterion.get("criterion") or not isinstance(proof, str):
            errors.append(f"BACKLOG task {tid}: criterion {idx} needs non-empty 'criterion' and 'proof'")
            continue
        if not PROOF_RE.match(proof):
            errors.append(f"BACKLOG task {tid}: criterion {idx} proof '{proof}' must be 'path::test_symbol'")
            continue
        rel, symbol = proof.split("::", 1)
        full = ROOT / rel
        if status == "done":
            if not full.is_file():
                errors.append(f"BACKLOG task {tid}: proof file missing: {rel}")
            elif not has_proof_definition(full, symbol):
                errors.append(f"BACKLOG task {tid}: proof symbol '{symbol}' not defined in {rel}")
        elif not full.is_file() and rel not in files_scope:
            errors.append(f"BACKLOG task {tid}: proof file {rel} neither exists nor is in files_scope")
    if status == "done" and any(isinstance(c, dict) for c in task.get("acceptance_criteria", [])):
        errors.extend(check_proof_record(task, head_statuses or {}))
    return errors


def check_proof_record(task: dict[str, Any], head_statuses: dict[str, str] | None = None) -> list[str]:
    tid = task.get("id", "<unknown>")
    record_path = ROOT / PROOF_DIR / f"{tid}.json"
    if not record_path.exists():
        return [f"BACKLOG task {tid}: done without {PROOF_DIR}/{tid}.json; run `make prove TASK={tid}`"]
    try:
        record = load_json(record_path)
    except (OSError, json.JSONDecodeError) as exc:
        return [f"BACKLOG task {tid}: malformed proof record {PROOF_DIR}/{tid}.json: {exc}"]
    if not isinstance(record, dict):
        return [f"BACKLOG task {tid}: proof record {PROOF_DIR}/{tid}.json must be a JSON object"]

    errors: list[str] = []
    if record.get("task") != tid:
        errors.append(
            f"BACKLOG task {tid}: proof record task mismatch (expected '{tid}', got '{record.get('task')}')"
        )

    raw_proofs = record.get("proofs")
    if not isinstance(raw_proofs, list):
        return errors + [f"BACKLOG task {tid}: proof record 'proofs' must be a list"]

    results: dict[str, dict[str, Any]] = {}
    for entry in raw_proofs:
        if isinstance(entry, dict) and isinstance(entry.get("proof"), str):
            results[entry["proof"]] = entry
        else:
            errors.append(f"BACKLOG task {tid}: malformed entry in proof record 'proofs'")

    impl_files = record.get("impl_files")
    if impl_files is None:
        impl_files = []
    elif not isinstance(impl_files, list) or not all(isinstance(f, str) for f in impl_files):
        errors.append(f"BACKLOG task {tid}: proof record 'impl_files' must be a list of paths")
        impl_files = []
    test_only = len(impl_files) == 0

    scope_non_proof_changed = record.get("scope_non_proof_changed")
    if test_only and isinstance(scope_non_proof_changed, list) and scope_non_proof_changed:
        errors.append(
            f"BACKLOG task {tid}: impl_files is empty (red skipped) while non-proof scope files changed: "
            f"{scope_non_proof_changed}"
        )

    seen_proofs: list[str] = []
    for criterion in task.get("acceptance_criteria", []):
        if not isinstance(criterion, dict):
            continue
        proof = criterion.get("proof")
        if not isinstance(proof, str) or not PROOF_RE.match(proof):
            continue
        if proof in seen_proofs:
            continue
        seen_proofs.append(proof)
        result = results.get(proof)
        if result is None:
            errors.append(f"BACKLOG task {tid}: proof record lacks '{proof}'")
            continue
        red_ok = result.get("red") == "fail" or (test_only and result.get("red") == "skipped")
        if not red_ok or result.get("green") != "pass":
            errors.append(
                f"BACKLOG task {tid}: '{proof}' must fail without the implementation and pass with it "
                f"(red={result.get('red')}, green={result.get('green')})"
            )

    newly_done = (head_statuses or {}).get(tid) != "done"
    if newly_done:
        proof_files = {p.split("::", 1)[0] for p in seen_proofs}
        file_hashes = record.get("file_hashes")
        if not isinstance(file_hashes, dict) or not file_hashes:
            errors.append(
                f"BACKLOG task {tid}: proof record missing 'file_hashes'; rerun `make prove TASK={tid}`"
            )
        else:
            expected_tracked = set(impl_files) | proof_files
            missing_hashes = sorted(f for f in expected_tracked if f not in file_hashes)
            if missing_hashes:
                errors.append(
                    f"BACKLOG task {tid}: proof record missing hashes for {missing_hashes}; "
                    f"rerun `make prove TASK={tid}`"
                )
            for rel, expected_hash in sorted(file_hashes.items()):
                if not isinstance(rel, str) or not isinstance(expected_hash, str):
                    errors.append(f"BACKLOG task {tid}: invalid file_hashes entry in proof record")
                    continue
                target = ROOT / rel
                if expected_hash != "<deleted>" and not target.is_file():
                    errors.append(
                        f"BACKLOG task {tid}: hashed file deleted after make prove ({rel}); rerun `make prove TASK={tid}`"
                    )
                    continue
                actual_hash = sha256_file(target)
                if actual_hash != expected_hash:
                    errors.append(
                        f"BACKLOG task {tid}: code changed after make prove ({rel}); rerun `make prove TASK={tid}`"
                    )
        if test_only:
            changed = changed_files()
            if changed is not None:
                files_scope = {str(p) for p in task.get("files_scope", [])}
                non_proof_changed = sorted(
                    rel
                    for rel in changed
                    if rel in files_scope and rel not in proof_files and rel not in BOOKKEEPING_FILES
                )
                if non_proof_changed:
                    errors.append(
                        f"BACKLOG task {tid}: impl_files is empty (red skipped) while non-proof scope files "
                        f"differ from HEAD: {non_proof_changed}"
                    )
    return errors


def changed_files() -> list[str] | None:
    diff = subprocess.run(
        ["git", "diff", "--name-only", "HEAD"], cwd=ROOT, capture_output=True, text=True
    )
    untracked = subprocess.run(
        ["git", "ls-files", "--others", "--exclude-standard"], cwd=ROOT, capture_output=True, text=True
    )
    if diff.returncode != 0 or untracked.returncode != 0:
        return None
    return sorted({line for line in (diff.stdout + untracked.stdout).splitlines() if line})


def check_task_scope(tasks: list[dict[str, Any]]) -> list[str]:
    active = [t for t in tasks if t.get("status") in ACTIVE_TASK_STATUSES]
    if not active:
        return []
    if len(active) > 1:
        ids = ", ".join(str(t.get("id")) for t in active)
        return [f"BACKLOG: only one task may be in_progress/critic_failed at a time (found {ids})"]
    task = active[0]
    changed = changed_files()
    if changed is None:
        return []
    active_proof = f"{PROOF_DIR}/{task.get('id')}.json"
    allowed = {str(p) for p in task.get("files_scope", [])} | BOOKKEEPING_FILES | {active_proof}
    return [
        f"BACKLOG task {task.get('id')}: changed file outside files_scope: {rel}"
        for rel in changed
        if rel not in allowed
    ]


def escaped_defects() -> list[tuple[str, str]]:
    backlog_path = ROOT / "factory" / "BACKLOG.json"
    if not backlog_path.exists():
        return []
    return [
        (str(t.get("id")), str(t["escaped_from"]))
        for t in backlog_tasks(load_json(backlog_path))
        if t.get("escaped_from")
    ]


def check_boundaries() -> list[str]:
    errors: list[str] = []
    boundaries_path = ROOT / "factory" / "boundaries.json"
    if not boundaries_path.exists():
        return [f"Missing boundary config: {boundaries_path}"]

    data = load_json(boundaries_path)
    for rule in data.get("rules", []):
        rid = rule.get("id", "<unknown>")
        forbidden = rule.get("forbidden_substrings", [])
        files: list[Path] = []

        if "target_file" in rule:
            tf = ROOT / rule["target_file"]
            if not tf.exists():
                errors.append(f"{rid}: target_file missing: {rule['target_file']}")
                continue
            files.append(tf)
        elif "target_dir" in rule:
            td = ROOT / rule["target_dir"]
            if not td.exists():
                errors.append(f"{rid}: target_dir missing: {rule['target_dir']}")
                continue
            exts = set(rule.get("extensions", []))
            for candidate in td.rglob("*"):
                if candidate.is_file() and (not exts or candidate.suffix in exts):
                    files.append(candidate)

        for fpath in files:
            raw_text = fpath.read_text(encoding="utf-8")
            text = strip_code_comments(raw_text, fpath.suffix)
            rel = fpath.relative_to(ROOT)
            for token in forbidden:
                if token in text:
                    errors.append(
                        f"{rid}: forbidden '{token}' found in {rel} ({rule.get('description', '')})"
                    )

    return errors


def check_formal_specs() -> tuple[list[str], list[str]]:
    errors: list[str] = []
    notes: list[str] = []
    tla_files = sorted((ROOT / "spec" / "formal").glob("*.tla"))
    if not tla_files:
        return ["No .tla specs found under spec/formal/"], notes

    required_tokens = ("MODULE ", "Init ==", "Next ==", "Spec ==", "====")
    for tla in tla_files:
        text = tla.read_text(encoding="utf-8")
        rel = tla.relative_to(ROOT).as_posix()
        for tok in required_tokens:
            if tok not in text:
                errors.append(f"{rel}: missing TLA+ section '{tok}'")

        if not tla.with_suffix(".cfg").exists():
            errors.append(f"{rel}: missing model config {tla.with_suffix('.cfg').name}; an unbounded spec is never checked")

    tla_jar = os.environ.get("TLA2TOOLS_JAR")
    java = os.environ.get("JAVA_BIN") or shutil.which("java")
    java_ok = False
    if java:
        try:
            java_ok = subprocess.run([str(java), "-version"], capture_output=True).returncode == 0
        except OSError:
            java_ok = False
    if java_ok and tla_jar and Path(tla_jar).exists():
        deep = os.environ.get("FACTORY_TLC_DEEP") == "1"
        for tla in tla_files:
            cfg = tla.with_suffix(".cfg")
            deep_cfg = tla.with_name(f"{tla.stem}.deep.cfg")
            if deep and deep_cfg.exists():
                cfg = deep_cfg
            if not cfg.exists():
                continue
            with tempfile.TemporaryDirectory() as metadir:
                res = subprocess.run(
                    [str(java), "-XX:+UseParallelGC", "-cp", tla_jar, "tlc2.TLC", "-workers", "auto",
                     "-metadir", metadir, "-config", cfg.name, tla.name],
                    cwd=tla.parent,
                )
            if res.returncode != 0:
                errors.append(f"TLC model check failed for {tla.name}")
            else:
                notes.append(f"TLC model check passed for {tla.name} ({cfg.name}).")
    elif os.environ.get("FACTORY_REQUIRE_TLC") == "1":
        errors.append("FACTORY_REQUIRE_TLC=1 but Java or TLA2TOOLS_JAR is unavailable")
    else:
        notes.append("TLC model checker skipped (Java / TLA2TOOLS_JAR not configured); structural TLA+ check passed.")

    return errors, notes


def check_bombadil_checked_actions(path: Path) -> list[str]:
    text = strip_code_comments(path.read_text(encoding="utf-8"), path.suffix)
    calls = list(re.finditer(r"\bregisterCustomAction\s*\(", text))
    if not calls:
        return []
    helper_span: tuple[int, int] | None = None
    helper_m = re.search(r"\bfunction\s+checkedAction\s*\(", text)
    if helper_m:
        brace = text.find("{", helper_m.end())
        if brace != -1:
            depth = 1
            i = brace + 1
            n = len(text)
            while i < n and depth > 0:
                if text[i] == "{":
                    depth += 1
                elif text[i] == "}":
                    depth -= 1
                i += 1
            if depth == 0:
                helper_span = (brace, i)
    rel = path.relative_to(ROOT).as_posix() if path.is_relative_to(ROOT) else str(path)
    errors: list[str] = []
    for m in calls:
        if helper_span is None or not (helper_span[0] <= m.start() < helper_span[1]):
            errors.append(
                f"{rel}: direct registerCustomAction(...) call outside checkedAction helper; "
                "route custom actions through checkedAction so thrown errors trigger console.error"
            )
            break
    return errors


def check_ui_gates() -> list[str]:
    errors: list[str] = []
    bombadil_dir = ROOT / "web" / "tests" / "bombadil"
    if bombadil_dir.exists():
        for spec_path in sorted(bombadil_dir.glob("*.ts")):
            errors.extend(check_bombadil_checked_actions(spec_path))
    bombadil_source = collect_bombadil_text()
    if "offsetWidth" not in bombadil_source:
        errors.append(
            "Bombadil specs must assert visible controls with offsetWidth > 0"
        )

    index_html = ROOT / "web" / "index.html"
    html = index_html.read_text(encoding="utf-8") if index_html.exists() else ""
    if 'id="projects-hub"' in html:
        for token in (
            "projects-hub",
            "project-tabs",
            "btn-open-project",
            "navigateHubEditor",
        ):
            if token not in bombadil_source:
                errors.append(
                    f"Multi-view UI requires Bombadil coverage for '{token}'"
                )
        smoke = (ROOT / "scripts" / "run_bombadil_smoke.sh").read_text(encoding="utf-8")
        if "latest-hub.png" not in smoke or "latest-editor.png" not in smoke:
            errors.append(
                "scripts/run_bombadil_smoke.sh must capture factory/reports/latest-hub.png and latest-editor.png"
            )
    return errors


ENTRY_HEADING_RE = re.compile(r"^## Entry (\d+)\b.*$", re.MULTILINE)


def extract_entry_headings(text: str) -> list[tuple[int, str]]:
    headings: list[tuple[int, str]] = []
    for match in ENTRY_HEADING_RE.finditer(text):
        headings.append((int(match.group(1)), match.group(0).rstrip()))
    return headings


def check_experiment_log() -> list[str]:
    errors: list[str] = []
    log_path = ROOT / "docs" / "EXPERIMENT_LOG.md"
    if not log_path.exists():
        return ["Missing docs/EXPERIMENT_LOG.md"]
    content = log_path.read_text(encoding="utf-8")
    headings = extract_entry_headings(content)
    if not headings:
        return ["docs/EXPERIMENT_LOG.md must contain at least one '## Entry ...' section"]

    numbers = [num for num, _ in headings]
    expected = list(range(1, len(numbers) + 1))
    if numbers != expected:
        errors.append(
            "docs/EXPERIMENT_LOG.md entries must be strictly sequential "
            f"[1, 2, ..., N] with no gaps or duplicates; found {numbers}"
        )

    rev = subprocess.run(
        ["git", "rev-parse", "--verify", "HEAD"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if rev.returncode == 0:
        show = subprocess.run(
            ["git", "show", "HEAD:docs/EXPERIMENT_LOG.md"],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )
        if show.returncode == 0:
            working_headers = {header for _, header in headings}
            for _, header in extract_entry_headings(show.stdout):
                if header not in working_headers:
                    errors.append(
                        "docs/EXPERIMENT_LOG.md is append-only: "
                        f"HEAD header missing from working tree: '{header}'"
                    )

    return errors


def check_toolchains() -> list[str]:
    warnings: list[str] = []
    for tool in ("rustc", "cargo", "wasm-pack", "node", "npm"):
        if not shutil.which(tool):
            warnings.append(f"Toolchain not found on PATH: {tool}")
    return warnings


def run_feature_gates(active_features: list[dict[str, Any]]) -> tuple[list[str], list[tuple[str, str, str]]]:
    errors: list[str] = []
    executed: set[str] = set()
    results: list[tuple[str, str, str]] = []

    for feat in active_features:
        fid = feat["id"]
        cmds = feat.get("test_commands", [])
        if not cmds:
            errors.append(f"{fid}: has no 'test_commands' to execute")
            results.append((fid, "<none>", "FAIL"))
            continue

        for cmd in cmds:
            if cmd in executed:
                print(f"[GATE {fid}] (cached pass) {cmd}")
                results.append((fid, cmd, "PASS (cached)"))
                continue

            print(f"[GATE {fid}] Running: {cmd}")
            argv = shlex.split(cmd)
            res = subprocess.run(argv, cwd=ROOT)
            if res.returncode != 0:
                errors.append(f"{fid}: verification command failed ({cmd})")
                results.append((fid, cmd, "FAIL"))
            else:
                executed.add(cmd)
                results.append((fid, cmd, "PASS"))

    return errors, results


def write_verification_report(
    gate_results: list[tuple[str, str, str]],
    formal_notes: list[str],
    passed: bool,
    escaped: list[tuple[str, str]],
) -> Path:
    report_dir = ROOT / "factory" / "reports"
    report_dir.mkdir(parents=True, exist_ok=True)
    report_path = report_dir / "latest.md"

    rows = "\n".join(f"| `{fid}` | `{cmd}` | **{status}** |" for fid, cmd, status in gate_results)
    notes_md = "\n".join(f"- {note}" for note in formal_notes) if formal_notes else "- All formal checks ran."
    artifacts = []
    if (report_dir / "latest-ui.png").exists():
        artifacts.append("- UI Screenshot: `factory/reports/latest-ui.png`")
    if (report_dir / "latest-hub.png").exists():
        artifacts.append("- Projects Hub Screenshot: `factory/reports/latest-hub.png`")
    if (report_dir / "latest-editor.png").exists():
        artifacts.append("- Multi-Tab Editor Screenshot: `factory/reports/latest-editor.png`")
    if (report_dir / "bombadil-trace.bin").exists():
        artifacts.append("- Bombadil Trace: `factory/reports/bombadil-trace.bin`")
    artifacts_md = "\n".join(artifacts) if artifacts else "- None generated."
    escaped_md = (
        "\n".join(f"- `{fix}` fixes a defect that escaped `{origin}`" for fix, origin in escaped)
        if escaped
        else "- None recorded."
    )

    report_path.write_text(
        f"""# Software Factory Verification Report

**Overall Status**: {"PASS" if passed else "FAIL"}

## Feature Verification Gates
| Feature | Command | Result |
| :--- | :--- | :--- |
{rows}

## Review Artifacts
{artifacts_md}

## Escaped Defects ({len(escaped)})
{escaped_md}

## Formal Verification Notes
{notes_md}

## SaveStatus State Machine (`F1.3` Invariant)
```mermaid
stateDiagram-v2
    [*] --> Saved: open project (local_hash == head_hash)
    Saved --> UnsavedChanges: local Command -> Op
    UnsavedChanges --> Saving: sync/persist batch
    Saving --> Saved: db acks head_hash == local_hash
    Saving --> SaveError: network or storage failure
    SaveError --> Saving: retry sync
```
""",
        encoding="utf-8",
    )
    return report_path


def main() -> int:
    parser = argparse.ArgumentParser(description="Run Software Factory checks")
    parser.add_argument("--check-toolchains", action="store_true", help="Inspect installed compilers")
    parser.add_argument("--run-gates", action="store_true", help="Execute per-feature test_commands")
    args = parser.parse_args()

    errors: list[str] = []
    warnings: list[str] = []

    fmap_errors, active_features = check_feature_map()
    errors.extend(fmap_errors)
    fmap_data = load_json(ROOT / "factory" / "feature_map.json") if (ROOT / "factory" / "feature_map.json").exists() else {}
    valid_fids = {f.get("id") for f in fmap_data.get("features", []) if isinstance(f, dict) and f.get("id")}
    errors.extend(check_vision_and_backlog(valid_fids))
    errors.extend(check_boundaries())
    formal_errors, formal_notes = check_formal_specs()
    errors.extend(formal_errors)
    errors.extend(check_ui_gates())
    errors.extend(check_experiment_log())

    if args.check_toolchains or args.run_gates:
        warnings.extend(check_toolchains())

    gate_results: list[tuple[str, str, str]] = []
    if args.run_gates and not errors:
        gate_errors, gate_results = run_feature_gates(active_features)
        errors.extend(gate_errors)
        report_dir = ROOT / "factory" / "reports"
        if not (report_dir / "latest-ui.png").exists():
            errors.append("Bombadil/Chrome must capture factory/reports/latest-ui.png")
        html = (ROOT / "web" / "index.html").read_text(encoding="utf-8")
        if 'id="projects-hub"' in html:
            if not (report_dir / "latest-hub.png").exists():
                errors.append("Missing factory/reports/latest-hub.png screenshot")
            if not (report_dir / "latest-editor.png").exists():
                errors.append("Missing factory/reports/latest-editor.png screenshot")
        report_path = write_verification_report(
            gate_results, formal_notes, passed=not errors, escaped=escaped_defects()
        )
        print(f"[INFO] Verification report written to {report_path.relative_to(ROOT)}")

    for note in formal_notes:
        print(f"[INFO] {note}")
    for fix, origin in escaped_defects():
        print(f"[INFO] Escaped defect: {fix} fixes a bug that passed review in {origin}")
    for w in warnings:
        print(f"[WARN] {w}")

    if errors:
        for err in errors:
            print(f"[FAIL] {err}", file=sys.stderr)
        print(f"\nFactory verification FAILED ({len(errors)} error(s)).", file=sys.stderr)
        return 1

    print("[PASS] Executable feature map, ui_selectors, & orphan-file check verified.")
    print("[PASS] Deterministic boundary rules verified.")
    print("[PASS] Formal spec structure & experiment log verified.")
    if args.run_gates:
        print("[PASS] All active feature test_commands passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
