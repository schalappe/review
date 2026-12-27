"""Offline checks for the historical replay protocol."""

import hashlib
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from replay import Row, git, snapshot, validate


class ReplayTest(unittest.TestCase):
    """Check evidence validation, partition separation and isolated snapshots."""

    def setUp(self) -> None:
        """Create a three-commit history with a regression test and a private review guide."""
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name)
        git(self.repo, "init", "-q")
        test = b"def test_contract(): pass"
        revisions: dict[str, str] = {}
        path = "product [1].py"
        test_path = "test_product.py"
        for side in ("base", "old", "fix"):
            (self.repo / path).write_text(side)
            if side == "fix":
                (self.repo / test_path).write_bytes(test)
                (self.repo / "REVIEW.md").write_text("The answer")
            git(self.repo, "add", "-A")
            git(self.repo, "commit", "-qm", "Diagnosis")
            revisions[side] = git(self.repo, "rev-parse", "HEAD").decode().strip()
        self.row = Row(
            base=revisions["base"],
            old=revisions["old"],
            fix=revisions["fix"],
            family="a" * 64,
            split="train",
            branch="work",
            red=2,
            green=2,
            names=["test_contract"],
            blob=hashlib.sha256(test).hexdigest(),
            path=path,
            test=test_path,
        )

    def test_isolated_pairs_share_only_the_base(self) -> None:
        """Expose only the target file and neutral commit messages in each snapshot."""
        validate(self.repo, [self.row])
        for side in ("old", "fix"):
            with TemporaryDirectory() as tmp:
                base, head = snapshot(self.repo, Path(tmp), self.row, side)
                path = self.row["path"]
                self.assertEqual(
                    git(tmp, "ls-tree", "--name-only", head).decode().splitlines(),
                    [path],
                )
                self.assertEqual(git(tmp, "show", base + ":" + path), b"base")
                self.assertEqual(git(tmp, "show", head + ":" + path), side.encode())
                self.assertEqual(
                    git(tmp, "log", "--format=%s", head), b"snapshot\nsnapshot\n"
                )

    def test_invalid_evidence_cannot_enter_either_partition(self) -> None:
        """Reject insufficient observations, altered test bytes or unknown test names."""
        invalid: dict[str, Row] = {
            "red": {**self.row, "red": 1},
            "green": {**self.row, "green": 1},
            "blob": {**self.row, "blob": "0" * 64},
            "names": {**self.row, "names": ["other"]},
        }
        for field, row in invalid.items():
            with (
                self.subTest(field=field),
                self.assertRaisesRegex(ValueError, "test evidence"),
            ):
                validate(self.repo, [row])

    def test_leakage_across_partitions_is_rejected(self) -> None:
        """Reject any branch, path or reviewed revision shared between partitions."""
        other: Row = {
            **self.row,
            "family": "b" * 64,
            "split": "holdout",
            "branch": "other",
            "old": "1" * 40,
            "fix": "2" * 40,
            "path": "other.py",
        }
        for field in ("path", "branch", "old", "fix"):
            overlapping = other.copy()
            overlapping[field] = self.row[field]
            with (
                self.subTest(field=field),
                self.assertRaisesRegex(ValueError, "overlap"),
            ):
                validate(self.repo, [self.row, overlapping])


if __name__ == "__main__":
    unittest.main()
