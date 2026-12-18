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
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
BLOCK_COMMENT_RE = re.compile(r"/\*.*?\*/", re.DOTALL)
LINE_COMMENT_RE = re.compile(r"//.*?$", re.MULTILINE)


def strip_code_comments(text: str, suffix: str) -> str:
    if suffix in {".rs", ".ts", ".tsx", ".js"}:
        text = BLOCK_COMMENT_RE.sub("", text)
        text = LINE_COMMENT_RE.sub("", text)
    return text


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
    for task in data.get("tasks", []):
        tid = task.get("id", "<unknown>")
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
        criteria_text = " ".join(str(c) for c in task.get("acceptance_criteria", []))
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

    tla_jar = os.environ.get("TLA2TOOLS_JAR")
    java_bin = shutil.which("java")
    if java_bin and tla_jar and Path(tla_jar).exists():
        for tla in tla_files:
            cfg = tla.with_suffix(".cfg")
            if cfg.exists():
                res = subprocess.run(
                    [java_bin, "-cp", tla_jar, "tlc2.TLC", "-config", str(cfg), str(tla)],
                    cwd=ROOT,
                )
                if res.returncode != 0:
                    errors.append(f"TLC model check failed for {tla.name}")
    else:
        notes.append("TLC model checker skipped (Java / TLA2TOOLS_JAR not configured); structural TLA+ check passed.")

    return errors, notes


def check_ui_gates() -> list[str]:
    errors: list[str] = []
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

    report_path.write_text(
        f"""# Software Factory Verification Report

**Overall Status**: {"PASS" if passed else "FAIL"}

## Feature Verification Gates
| Feature | Command | Result |
| :--- | :--- | :--- |
{rows}

## Review Artifacts
{artifacts_md}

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
        report_path = write_verification_report(gate_results, formal_notes, passed=not errors)
        print(f"[INFO] Verification report written to {report_path.relative_to(ROOT)}")

    for note in formal_notes:
        print(f"[INFO] {note}")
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
