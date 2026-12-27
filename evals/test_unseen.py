"""Check which historical evidence reaches each review without calling a model."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from replay import git
from unseen import MANIFEST, SIDES, prepare


class UnseenTest(unittest.TestCase):
    def test_six_projects_and_eighteen_unique_commits(self):
        cases = json.loads(MANIFEST.read_text())
        self.assertEqual(len(cases), 6)
        self.assertEqual(len({case["project"] for case in cases}), 6)
        commits = {case[side] for case in cases for side in SIDES}
        self.assertEqual(len(commits), 18)
        for commit in commits:
            self.assertRegex(commit, "^[0-9a-f]{40}$")

    def test_each_review_uses_its_own_parent_and_only_the_change_omits_data(self):
        with TemporaryDirectory() as tmp:
            repo = Path(tmp)
            git(repo, "init", "-q")
            case = {"omit": ["table"]}
            for name in ("base", *SIDES):
                for path in ("table", "code"):
                    (repo / path).write_text(name)
                git(repo, "add", "-A")
                git(repo, "commit", "-qm", name)
                case[name] = git(repo, "rev-parse", "HEAD").decode().strip()

            for side, parent in zip(SIDES, ("base", "change", "fix"), strict=True):
                with self.subTest(side=side), TemporaryDirectory() as work:
                    root = Path(work)
                    entry = prepare(repo, root, case, side)
                    self.assertEqual(entry["base"], case[parent])
                    self.assertEqual(entry["intent"], side)
                    head = entry["head"]
                    self.assertEqual(git(root, "show", head + ":code"), side.encode())
                    wanted = "base" if side == "change" else side
                    self.assertEqual(
                        git(root, "show", head + ":table"), wanted.encode()
                    )
