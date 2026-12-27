"""Offline tests of the open-source evaluation using only local synthetic history."""

from dataclasses import replace
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from oss import Case, fixture, verify
from replay import git


class ControlTest(unittest.TestCase):
    """Exercise control preparation and probe checks on synthetic history."""

    def setUp(self) -> None:
        """Create a repair preceded by an unrelated edit that must stay out of the control."""
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.cache = Path(tmp.name)
        repo = self.cache / "demo"
        repo.mkdir()
        git(repo, "init", "-q")
        self.root = self.cache / "review"
        self.root.mkdir()

        def snapshot(files: dict[str, str]) -> str:
            """Commit the supplied files and return the new revision ID."""
            for name, text in files.items():
                (repo / name).write_text(text + "\n")
            git(repo, "add", "-A")
            git(repo, "commit", "-qm", "snapshot")
            return git(repo, "rev-parse", "HEAD").decode().strip()

        snapshot({"reader": "original"})
        change = snapshot(
            {"reader": "broken", "writer": "companion", "test": "original test"}
        )
        snapshot({"writer": "unrelated edit"})
        fix = snapshot({"reader": "corrected", "test": "later reproducer"})
        self.case = Case(
            "local/demo", change, fix, "reader", "test", "works", "fails", ""
        )

    def test_control_keeps_original_tree_except_for_the_repair(self) -> None:
        """Preserve the original companion file and test when applying the production fix."""
        control = fixture(self.cache, self.root, self.case)
        for file, text in (
            ("reader", "corrected"),
            ("writer", "companion"),
            ("test", "original test"),
        ):
            self.assertEqual(
                git(self.root, "show", control + ":" + file).decode().strip(), text
            )
        self.assertEqual(
            git(self.root, "diff", "--name-only", self.case.change + "^", control),
            b"reader\ntest\nwriter\n",
        )

    def test_fix_must_touch_upstream_test(self) -> None:
        """Reject an upstream correction without its promised regression test."""
        with self.assertRaisesRegex(ValueError, "missing upstream"):
            fixture(self.cache, self.root, replace(self.case, test="no-test"))

    def test_a_passing_upstream_fix_does_not_validate_a_broken_control(self) -> None:
        """Check the synthetic control independently of the upstream repair."""
        with patch(
            "oss.observe", side_effect=["works", "fails", "fails", "works", "fails"]
        ):
            with self.assertRaisesRegex(ValueError, "control"):
                verify(self.root, self.case, "synthetic")


if __name__ == "__main__":
    unittest.main()
