#!/usr/bin/env python3
"""
Software Factory Verification Runner.

Enforces:
1. Executable Feature Map consistency (paths, test_paths, test_commands, symbols).
2. Reverse orphan-file detection (fails if source/test files were added and forgotten in feature_map.json).
3. Deterministic architecture & dependency boundaries across Rust and TypeScript.
4. Experiment log presence (`docs/EXPERIMENT_LOG.md`).
5. Per-feature verification execution (`--run-gates`), failing if any feature lacks or fails its test command.
"""

from __future__ import annotations

import argparse
import json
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

    # Reverse check: catch code/test files forgotten from feature_map.json
    unmapped = sorted(collect_repo_code_files() - mapped_files)
    for rel in unmapped:
        errors.append(
            f"Unmapped file '{rel}': every source/test file must belong to a feature in factory/feature_map.json"
        )

    return errors, active_features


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


def check_experiment_log() -> list[str]:
    log_path = ROOT / "docs" / "EXPERIMENT_LOG.md"
    if not log_path.exists():
        return ["Missing docs/EXPERIMENT_LOG.md"]
    content = log_path.read_text(encoding="utf-8").strip()
    if "## Entry " not in content:
        return ["docs/EXPERIMENT_LOG.md must contain at least one '## Entry ...' section"]
    return []


def check_toolchains() -> list[str]:
    warnings: list[str] = []
    for tool in ("rustc", "cargo", "wasm-pack", "node", "npm"):
        if not shutil.which(tool):
            warnings.append(f"Toolchain not found on PATH: {tool}")
    return warnings


def run_feature_gates(active_features: list[dict[str, Any]]) -> list[str]:
    errors: list[str] = []
    executed: set[str] = set()

    for feat in active_features:
        fid = feat["id"]
        cmds = feat.get("test_commands", [])
        if not cmds:
            errors.append(f"{fid}: has no 'test_commands' to execute")
            continue

        for cmd in cmds:
            if cmd in executed:
                print(f"[GATE {fid}] (cached pass) {cmd}")
                continue

            print(f"[GATE {fid}] Running: {cmd}")
            argv = shlex.split(cmd)
            res = subprocess.run(argv, cwd=ROOT)
            if res.returncode != 0:
                errors.append(f"{fid}: verification command failed ({cmd})")
            else:
                executed.add(cmd)

    return errors


def main() -> int:
    parser = argparse.ArgumentParser(description="Run Software Factory checks")
    parser.add_argument("--check-toolchains", action="store_true", help="Inspect installed compilers")
    parser.add_argument("--run-gates", action="store_true", help="Execute per-feature test_commands")
    args = parser.parse_args()

    errors: list[str] = []
    warnings: list[str] = []

    fmap_errors, active_features = check_feature_map()
    errors.extend(fmap_errors)
    errors.extend(check_boundaries())
    errors.extend(check_experiment_log())

    if args.check_toolchains or args.run_gates:
        warnings.extend(check_toolchains())

    if args.run_gates and not errors:
        errors.extend(run_feature_gates(active_features))

    for w in warnings:
        print(f"[WARN] {w}")

    if errors:
        for err in errors:
            print(f"[FAIL] {err}", file=sys.stderr)
        print(f"\nFactory verification FAILED ({len(errors)} error(s)).", file=sys.stderr)
        return 1

    print("[PASS] Executable feature map & orphan-file check verified.")
    print("[PASS] Deterministic boundary rules verified.")
    print("[PASS] Experiment log verified.")
    if args.run_gates:
        print("[PASS] All active feature test_commands passed.")
    if warnings:
        print(f"[INFO] Completed with {len(warnings)} toolchain warning(s).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
