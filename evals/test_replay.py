"""Offline checks for the historical replay protocol."""

import hashlib
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from replay import git, snapshot, validate


class ReplayTest(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name)
        git(self.repo, "init", "-q")
        test = b"def test_contract(): pass"
        row = dict(
            family="a" * 64,
            split="train",
            branch="work",
            red=2,
            green=2,
            names=["test_contract"],
            blob=hashlib.sha256(test).hexdigest(),
            path="product [1].py",
            test="test_product.py",
        )
        for side in ("base", "old", "fix"):
            (self.repo / row["path"]).write_text(side)
            if side == "fix":
                (self.repo / row["test"]).write_bytes(test)
                (self.repo / "REVIEW.md").write_text("The answer")
            git(self.repo, "add", "-A")
            git(self.repo, "commit", "-qm", "Diagnosis")
            row[side] = git(self.repo, "rev-parse", "HEAD").decode().strip()
        self.row = row

    def test_isolated_pairs_share_only_the_base(self):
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

    def test_invalid_evidence_cannot_enter_either_partition(self):
        for change in (
            dict(red=1),
            dict(green=1),
            dict(blob="0" * 64),
            dict(names=["other"]),
        ):
            with (
                self.subTest(change=change),
                self.assertRaisesRegex(ValueError, "test evidence"),
            ):
                validate(self.repo, [self.row | change])

    def test_leakage_across_partitions_is_rejected(self):
        other = self.row | dict(
            family="b" * 64,
            split="holdout",
            branch="other",
            old="1" * 40,
            fix="2" * 40,
            path="other.py",
        )
        for field in ("path", "branch", "old", "fix"):
            with (
                self.subTest(field=field),
                self.assertRaisesRegex(ValueError, "overlap"),
            ):
                validate(self.repo, [self.row, other | {field: self.row[field]}])


if __name__ == "__main__":
    unittest.main()
