from __future__ import annotations

import hashlib
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

SCRIPTS_DIR = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(SCRIPTS_DIR))

import factory_check as fc  # noqa: E402
import prove_task as pt  # noqa: E402


class TestRustRedBuilder(unittest.TestCase):
    def test_single_block_substitution(self) -> None:
        head = "pub fn val() -> i32 { 1 }\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn old() {}\n}\n"
        work = "pub fn val() -> i32 { 2 }\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn new_test() { assert_eq!(super::val(), 2); }\n}\n"
        red = pt.build_rust_red_version(head, work, "src/lib.rs")
        self.assertIn("pub fn val() -> i32 { 1 }", red)
        self.assertIn("fn new_test()", red)
        self.assertNotIn("fn old()", red)

    def test_multiple_named_blocks_and_extra_block(self) -> None:
        head = (
            "pub fn f() -> i32 { 1 }\n"
            "#[cfg(test)]\nmod unit_a { fn a() {} }\n"
            "#[cfg(test)]\nmod unit_b { fn b() {} }\n"
        )
        work = (
            "pub fn f() -> i32 { 2 }\n"
            "#[cfg(test)]\nmod unit_a { fn a_new() {} }\n"
            "#[cfg(test)]\nmod unit_b { fn b_new() {} }\n"
            "#[cfg(test)]\nmod unit_c { fn c_new() {} }\n"
        )
        red = pt.build_rust_red_version(head, work, "src/multi.rs")
        self.assertIn("pub fn f() -> i32 { 1 }", red)
        self.assertIn("fn a_new()", red)
        self.assertIn("fn b_new()", red)
        self.assertIn("fn c_new()", red)
        self.assertNotIn("fn a()", red)
        self.assertNotIn("fn b()", red)

    def test_head_without_test_module_appends(self) -> None:
        head = "pub fn val() -> i32 { 1 }\n"
        work = "pub fn val() -> i32 { 2 }\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n"
        red = pt.build_rust_red_version(head, work, "src/no_test.rs")
        self.assertIn("pub fn val() -> i32 { 1 }", red)
        self.assertIn("mod tests", red)

    def test_braces_in_strings_raw_strings_chars_and_nested_comments(self) -> None:
        head = "pub fn x<'a>(s: &'a str) -> &'a str { s }\n"
        work = (
            "pub fn x<'a>(s: &'a str) -> &'a str { \"changed\" }\n"
            "#[cfg(test)]\n"
            "mod tests {\n"
            "    #[test]\n"
            "    fn tricky() {\n"
            "        let a = \"} /* not comment */\";\n"
            "        let b = r#\"} \" } \"#;\n"
            "        let c = '}';\n"
            "        let d = '\\u{7d}';\n"
            "        /* outer /* } */ { */\n"
            "        let _ = (a, b, c, d);\n"
            "    }\n"
            "}\n"
        )
        red = pt.build_rust_red_version(head, work, "src/tricky.rs")
        self.assertIn("pub fn x<'a>(s: &'a str) -> &'a str { s }", red)
        self.assertIn("fn tricky()", red)
        self.assertIn("let _ = (a, b, c, d);", red)

    def test_missing_block_aborts(self) -> None:
        with self.assertRaises(pt.ProveAbortError):
            pt.build_rust_red_version("pub fn a() {}\n", "pub fn a() {}\n", "src/missing.rs")

    def test_external_mod_semicolon_aborts(self) -> None:
        with self.assertRaises(pt.ProveAbortError):
            pt.build_rust_red_version(
                "pub fn a() {}\n",
                "pub fn a() {}\n#[cfg(test)]\nmod external_tests;\n",
                "src/ext.rs",
            )


class TestProofDefinitionAndMatching(unittest.TestCase):
    def test_has_proof_definition_rs(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            p = Path(td) / "scene.rs"
            p.write_text(
                "// fn commented_fn()\n"
                "/* fn block_commented() {} */\n"
                "fn caller() { called_fn(); }\n"
                "pub async fn real_fn() {}\n",
                encoding="utf-8",
            )
            self.assertFalse(fc.has_proof_definition(p, "commented_fn"))
            self.assertFalse(fc.has_proof_definition(p, "block_commented"))
            self.assertFalse(fc.has_proof_definition(p, "called_fn"))
            self.assertTrue(fc.has_proof_definition(p, "real_fn"))

    def test_has_proof_definition_ts_and_mjs(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            for ext in (".ts", ".mjs"):
                p = Path(td) / f"spec{ext}"
                p.write_text(
                    "// const commentedConst = 1;\n"
                    "/* function commentedFn() {} */\n"
                    "calledOnly();\n"
                    'const myConst = "http://127.0.0.1:8787";\n'
                    "export function myFn() {}\n"
                    'const a1 = registerCustomAction("actOne", async () => {});\n'
                    'const a2 = checkedAction("actTwo", async () => {});\n',
                    encoding="utf-8",
                )
                self.assertFalse(fc.has_proof_definition(p, "commentedConst"))
                self.assertFalse(fc.has_proof_definition(p, "commentedFn"))
                self.assertFalse(fc.has_proof_definition(p, "calledOnly"))
                self.assertTrue(fc.has_proof_definition(p, "myConst"))
                self.assertTrue(fc.has_proof_definition(p, "myFn"))
                self.assertTrue(fc.has_proof_definition(p, "actOne"))
                self.assertTrue(fc.has_proof_definition(p, "actTwo"))

    def test_match_rust_test_result(self) -> None:
        stdout_exact = "running 1 test\ntest scene::tests::my_test ... ok\n"
        self.assertEqual(pt.match_rust_test_result(stdout_exact, 0, "my_test"), "pass")

        stdout_sub = "running 1 test\ntest scene::tests::my_test_extra ... ok\n"
        self.assertEqual(pt.match_rust_test_result(stdout_sub, 0, "my_test"), "not_run")

        stdout_zero = "running 0 tests\n"
        self.assertEqual(pt.match_rust_test_result(stdout_zero, 0, "my_test"), "not_run")

        stdout_dup = (
            "running 2 tests\n"
            "test a::tests::my_test ... ok\n"
            "test b::tests::my_test ... ok\n"
        )
        self.assertEqual(pt.match_rust_test_result(stdout_dup, 0, "my_test"), "ambiguous")

        self.assertEqual(pt.match_rust_test_result("error[E0425]", 101, "my_test"), "fail")


class TestFactoryCheckRecordsAndScope(unittest.TestCase):
    def _make_task(self, tid: str = "T099", proof: str = "crates/a/src/lib.rs::t") -> dict:
        return {
            "id": tid,
            "feature_id": "F1.1",
            "title": "Test",
            "status": "done",
            "retry_count": 0,
            "files_scope": ["crates/a/src/lib.rs"],
            "acceptance_criteria": [{"criterion": "c", "proof": proof}],
        }

    def test_check_proof_record_errors(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            proof_dir = root / fc.PROOF_DIR
            proof_dir.mkdir(parents=True)
            src = root / "crates/a/src/lib.rs"
            src.parent.mkdir(parents=True)
            src.write_text("fn t() {}\n", encoding="utf-8")
            src_hash = hashlib.sha256(src.read_bytes()).hexdigest()
            task = self._make_task()

            with mock.patch.object(fc, "ROOT", root):
                # Malformed JSON
                (proof_dir / "T099.json").write_text("{bad", encoding="utf-8")
                errs = fc.check_proof_record(task, {})
                self.assertTrue(any("malformed proof record" in e for e in errs))

                # Non-dict JSON
                (proof_dir / "T099.json").write_text("[]", encoding="utf-8")
                errs = fc.check_proof_record(task, {})
                self.assertTrue(any("must be a JSON object" in e for e in errs))

                # Non-list proofs
                (proof_dir / "T099.json").write_text(
                    json.dumps({"task": "T099", "proofs": "not-a-list"}), encoding="utf-8"
                )
                errs = fc.check_proof_record(task, {})
                self.assertTrue(any("'proofs' must be a list" in e for e in errs))

                # Task mismatch
                (proof_dir / "T099.json").write_text(
                    json.dumps({
                        "task": "T098",
                        "impl_files": ["crates/a/src/lib.rs"],
                        "file_hashes": {"crates/a/src/lib.rs": src_hash},
                        "proofs": [{"proof": "crates/a/src/lib.rs::t", "red": "fail", "green": "pass"}],
                    }),
                    encoding="utf-8",
                )
                errs = fc.check_proof_record(task, {})
                self.assertTrue(any("task mismatch" in e for e in errs))

                # red=skipped with impl_files non-empty
                (proof_dir / "T099.json").write_text(
                    json.dumps({
                        "task": "T099",
                        "impl_files": ["crates/a/src/lib.rs"],
                        "file_hashes": {"crates/a/src/lib.rs": src_hash},
                        "proofs": [{"proof": "crates/a/src/lib.rs::t", "red": "skipped", "green": "pass"}],
                    }),
                    encoding="utf-8",
                )
                errs = fc.check_proof_record(task, {})
                self.assertTrue(any("red=skipped" in e for e in errs))

                # Deleted hashed file reports error without crashing
                src.unlink()
                (proof_dir / "T099.json").write_text(
                    json.dumps({
                        "task": "T099",
                        "impl_files": ["crates/a/src/lib.rs"],
                        "file_hashes": {"crates/a/src/lib.rs": src_hash},
                        "proofs": [{"proof": "crates/a/src/lib.rs::t", "red": "fail", "green": "pass"}],
                    }),
                    encoding="utf-8",
                )
                errs = fc.check_proof_record(task, {})
                self.assertTrue(any("deleted after make prove" in e for e in errs))

    def test_check_task_scope_only_exempts_active_proof(self) -> None:
        tasks = [
            {
                "id": "T050",
                "status": "in_progress",
                "files_scope": ["crates/a/src/lib.rs"],
            }
        ]
        with mock.patch.object(
            fc,
            "changed_files",
            return_value=[
                "crates/a/src/lib.rs",
                "factory/proofs/T050.json",
                "factory/proofs/T049.json",
            ],
        ):
            errs = fc.check_task_scope(tasks)
        self.assertEqual(len(errs), 1)
        self.assertIn("factory/proofs/T049.json", errs[0])

    def test_backlog_tasks_tolerates_null_lists(self) -> None:
        self.assertEqual(fc.backlog_tasks({"tasks": None, "hotfixes": None}), [])
        self.assertEqual(fc.backlog_tasks({"tasks": [{"id": "T001"}], "hotfixes": None}), [{"id": "T001"}])

    def test_duplicate_task_ids_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            (root / "AGENTS.md").write_text("# Agents\n", encoding="utf-8")
            (root / "VISION.md").write_text("# Vision\n", encoding="utf-8")
            roles_dir = root / ".agents" / "roles"
            roles_dir.mkdir(parents=True)
            for role in ("architect.md", "executor.md", "critic.md", "retrospective.md"):
                (roles_dir / role).write_text("# Role\n", encoding="utf-8")
            (root / "factory").mkdir(parents=True)
            dup_task = {
                "id": "T001",
                "feature_id": "F1.1",
                "title": "Dup",
                "status": "done",
                "retry_count": 0,
                "files_scope": [],
                "acceptance_criteria": ["legacy criterion"],
            }
            (root / "factory" / "BACKLOG.json").write_text(
                json.dumps({"tasks": [dup_task], "hotfixes": [dup_task]}),
                encoding="utf-8",
            )
            with (
                mock.patch.object(fc, "ROOT", root),
                mock.patch.object(fc, "head_backlog_statuses", return_value={"T001": "done"}),
            ):
                errs = fc.check_vision_and_backlog({"F1.1"})
            self.assertTrue(any("duplicate task id 'T001'" in e for e in errs))

    def test_check_bombadil_checked_actions(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            good = Path(td) / "good.spec.ts"
            good.write_text(
                "function checkedAction(name: string, fn: any) {\n"
                "  return registerCustomAction(name, async (d, w) => { await fn(d, w); });\n"
                "}\n"
                'const a = checkedAction("a", async () => {});\n',
                encoding="utf-8",
            )
            self.assertEqual(fc.check_bombadil_checked_actions(good), [])

            bad = Path(td) / "bad.spec.ts"
            bad.write_text(
                "function checkedAction(name: string, fn: any) {\n"
                "  return registerCustomAction(name, async (d, w) => { await fn(d, w); });\n"
                "}\n"
                'const a = registerCustomAction("a", async () => {});\n',
                encoding="utf-8",
            )
            errs = fc.check_bombadil_checked_actions(bad)
            self.assertEqual(len(errs), 1)
            self.assertIn("outside checkedAction", errs[0])


if __name__ == "__main__":
    unittest.main()
