"""Check historical isolation and the paired verification input without a model."""

import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from field import MANIFEST, FieldCase, ManifestCase, Side, capture, fixture
from replay import git


class FieldTest(unittest.TestCase):
    """Check the held-out manifests, isolated controls and paired request replay."""

    def test_pinned_inputs(self) -> None:
        """Require distinct projects, pinned revisions and one correction strategy per case."""
        projects = set()
        for manifest in (MANIFEST, MANIFEST.with_name("horizon.json")):
            cases: list[ManifestCase] = json.loads(manifest.read_bytes())
            self.assertEqual(len(cases), 6)
            for case in cases:
                self.assertNotIn(case["project"], projects)
                projects.add(case["project"])
                for field in ("change", "fix"):
                    self.assertRegex(case[field], r"^[0-9a-f]{40}$")
                self.assertTrue(case["target"])
                self.assertNotEqual("copy" in case, "before" in case)

    def test_control_only_transplants_the_selected_region(self) -> None:
        """Keep unrelated code and tests out of controls, including when paths are omitted."""
        with TemporaryDirectory() as tmp:
            cache = Path(tmp)
            repo = cache / "project"
            repo.mkdir()
            git(repo, "init", "-q")

            def commit(text: str, subject: str) -> str:
                """Commit the source alongside a test that records the commit subject."""
                (repo / "src").write_text(text)
                (repo / "test").write_text(subject)
                git(repo, "add", "-A")
                git(repo, "commit", "-qm", subject)
                return git(repo, "rev-parse", "HEAD").decode().strip()

            base = commit("base", "before")
            change = commit("a [wrong] b", "intent")
            fix = commit("later [correct] code", "future")
            case = FieldCase(
                project="user/project",
                path="src",
                change=change,
                fix=fix,
                copy=["[", "]"],
                fix_paths=["src"],
            )
            expected_files: list[tuple[Side, str]] = [
                ("change", "a [wrong] b"),
                ("control", "a [correct] b"),
                ("fix", "later [correct] code"),
            ]
            for side, content in expected_files:
                with self.subTest(side=side), TemporaryDirectory() as t:
                    root = Path(t)
                    entry = fixture(cache, root, case, side)
                    self.assertEqual(entry["base"], change if side == "fix" else base)
                    self.assertEqual(
                        entry["intent"], "future" if side == "fix" else "intent"
                    )
                    self.assertEqual(
                        git(root, "show", entry["head"] + ":src"), content.encode()
                    )
                    self.assertEqual(
                        git(root, "show", entry["head"] + ":test"), b"intent"
                    )

            case["omit"] = ["test"]
            for side in ("change", "control"):
                with self.subTest(side=side, omit=True), TemporaryDirectory() as t:
                    root = Path(t)
                    entry = fixture(cache, root, case, side)
                    self.assertEqual(
                        git(root, "show", entry["head"] + ":test"), b"before"
                    )
                    expected = b"a [wrong] b" if side == "change" else b"a [correct] b"
                    self.assertEqual(
                        git(root, "show", entry["head"] + ":src"), expected
                    )

    def test_replay_removes_only_new_evidence_and_rejects_drift(self) -> None:
        """Preserve the recorded request except for evidence and reject a changed input."""
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            root = out / "bin"
            root.mkdir()
            payload = dict(
                candidates=[dict(title="test")], evidence=[dict(text="code")]
            )
            request = b"instructions\n" + json.dumps(payload).encode()
            (out / "final.input").write_bytes(request)
            for stage in ("first", "audit", "final"):
                (out / f"{stage}.schema").write_text("{}")
                if stage != "final":
                    (out / f"{stage}.input").write_text(stage)
                    (out / f"{stage}.json").write_text(stage)
            (out / "schema.json").write_text("{}")
            fake = out / "fake"
            fake.write_text("#!/bin/sh\ncat >answer\n")
            fake.chmod(0o700)
            with patch("field.shutil.which", return_value=str(fake)):
                capture(root, fake, out, replay=True)
            subprocess.run([root / "codex"], cwd=out, input=request, check=True)
            instructions, body = (out / "answer").read_bytes().split(b"\n")
            self.assertEqual(instructions, b"instructions")
            self.assertEqual(json.loads(body), {"candidates": payload["candidates"]})
            drift = subprocess.run(
                [root / "codex"], cwd=out, input=request + b"x", capture_output=True
            )
            self.assertNotEqual(drift.returncode, 0)
