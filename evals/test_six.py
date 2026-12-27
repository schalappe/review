"""Check the frozen study design and its matched controls without network access."""

from collections import Counter
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from replay import git
from six import MANIFEST, Case, ManifestCase, omit_compiled, prepare


class CampaignTest(unittest.TestCase):
    """Check the frozen campaign and the optional reduction of generated files."""

    def test_six_projects_with_five_distinct_changes_each(self) -> None:
        """Require thirty unique introductions evenly distributed across six repositories."""
        cases: list[ManifestCase] = json.loads(MANIFEST.read_text())
        self.assertEqual(len({case["change"] for case in cases}), 30)
        self.assertEqual(
            sorted(Counter(case["project"] for case in cases).values()), [5] * 6
        )
        for case in cases:
            for field in ("change", "fix"):
                self.assertRegex(case[field], "^[a-f0-9]{40}$")

    def test_replay_preserves_both_diffs_and_excludes_later_evidence(self) -> None:
        """Keep both review diffs intact while excluding later tests and compiled examples."""
        with TemporaryDirectory() as tmp:
            repo = Path(tmp) / "vega-lite"
            repo.mkdir()
            git(repo, "init", "-q")

            def snapshot(files: dict[str, str]) -> str:
                """Commit the supplied files and return the new revision ID."""
                for name, text in files.items():
                    path = repo / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_text(text + "\n")
                git(repo, "add", "-A")
                git(repo, "commit", "-qm", "fixture")
                return git(repo, "rev-parse", "HEAD").decode().strip()

            snapshot({"src/a": "base", "examples/compiled/chart": "original"})
            change = snapshot(
                {
                    "src/a": "broken",
                    "test/a": "initial test",
                    "examples/compiled/chart": "new",
                }
            )
            fix = snapshot({"src/a": "fixed", "test/a": "later test"})
            root = Path(tmp) / "tree"
            entry = prepare(
                repo, root, Case(change=change, fix=fix, path="src/a", lines=3)
            )
            reduced = omit_compiled(root, entry)
            for side, value in (("change", "broken"), ("control", "fixed")):
                self.assertEqual(
                    git(root, "show", entry[side] + ":examples/compiled/chart"),
                    b"original\n",
                )
                self.assertEqual(
                    git(root, "show", reduced[side] + ":test/a"), b"initial test\n"
                )
                self.assertEqual(
                    git(root, "show", reduced[side] + ":src/a"), (value + "\n").encode()
                )
                self.assertEqual(git(root, "ls-tree", reduced[side], "examples"), b"")
                self.assertEqual(
                    git(root, "diff", entry["base"], entry[side]),
                    git(root, "diff", reduced["base"], reduced[side]),
                )
