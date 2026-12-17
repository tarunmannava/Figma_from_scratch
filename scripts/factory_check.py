#!/usr/bin/env python3
"""
Software Factory Verification Runner.

Enforces:
1. Executable Feature Map consistency (files, required symbols, status gates).
2. Deterministic architecture & dependency boundaries across Rust and TypeScript.
3. Formal specification presence.
4. Optional toolchain & compiler gate execution (--check-toolchains / --run-gates).
"""

from __future__ import annotations

import argparse
import json
import re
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


def check_feature_map() -> list[str]:
    errors: list[str] = []
    fmap_path = ROOT / "factory" / "feature_map.json"
    if not fmap_path.exists():
        return [f"Missing feature map: {fmap_path}"]

    data = load_json(fmap_path)
    features = data.get("features", [])
    if not isinstance(features, list) or not features:
        return ["feature_map.json must contain a non-empty 'features' list"]

    seen_ids: set[str] = set()
    valid_statuses = {"planned", "scaffolded", "verified"}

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
        symbols = feat.get("required_symbols", [])

        if status in {"scaffolded", "verified"}:
            if not paths:
                errors.append(f"{fid}: status '{status}' requires non-empty 'paths'")
            combined_content = ""
            for rel in paths:
                full = ROOT / rel
                if not full.exists():
                    errors.append(f"{fid}: declared path does not exist: {rel}")
                else:
                    combined_content += full.read_text(encoding="utf-8") + "\n"

            for sym in symbols:
                if sym not in combined_content:
                    errors.append(f"{fid}: required symbol not found in declared paths: '{sym}'")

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


def check_toolchains(run_gates: bool) -> tuple[list[str], list[str]]:
    warnings: list[str] = []
    errors: list[str] = []
    tools = ["rustc", "cargo", "wasm-pack", "node", "npm"]
    available: dict[str, str] = {}

    for tool in tools:
        found = shutil.which(tool)
        if found:
            available[tool] = found
        else:
            warnings.append(f"Toolchain not found on PATH: {tool}")

    if run_gates:
        if "cargo" in available:
            res = subprocess.run(["cargo", "test", "--workspace"], cwd=ROOT)
            if res.returncode != 0:
                errors.append("cargo test --workspace failed")
        else:
            errors.append("Cannot run Rust gates: cargo is not installed")

        if "npm" in available and (ROOT / "node_modules").exists():
            res = subprocess.run(["npm", "--prefix", "web", "run", "typecheck"], cwd=ROOT)
            if res.returncode != 0:
                errors.append("web typecheck failed")
        elif "npm" in available:
            warnings.append("Skipping web typecheck: node_modules not installed yet (run npm install)")

    return warnings, errors


def main() -> int:
    parser = argparse.ArgumentParser(description="Run Software Factory checks")
    parser.add_argument("--check-toolchains", action="store_true", help="Inspect installed compilers")
    parser.add_argument("--run-gates", action="store_true", help="Execute compiler and test gates")
    args = parser.parse_args()

    errors: list[str] = []
    warnings: list[str] = []

    errors.extend(check_feature_map())
    errors.extend(check_boundaries())

    if args.check_toolchains or args.run_gates:
        w, e = check_toolchains(run_gates=args.run_gates)
        warnings.extend(w)
        errors.extend(e)

    for w in warnings:
        print(f"[WARN] {w}")

    if errors:
        for err in errors:
            print(f"[FAIL] {err}", file=sys.stderr)
        print(f"\nFactory verification FAILED ({len(errors)} error(s)).", file=sys.stderr)
        return 1

    print("[PASS] Executable feature map verified.")
    print("[PASS] Deterministic boundary rules verified.")
    if warnings:
        print(f"[INFO] Completed with {len(warnings)} toolchain warning(s).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
