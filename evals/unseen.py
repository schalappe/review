"""Replay the frozen comparison using two builds and six local Git object stores."""

import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
from hashlib import sha256
import json
import os
from pathlib import Path
import random
from tempfile import TemporaryDirectory
from typing import Literal, TypedDict

from oss import Revision, review
from replay import git
from six import MODEL

MANIFEST = Path(__file__).with_suffix(".json")
Side = Literal["change", "fix", "independent"]
SIDES: tuple[Side, ...] = ("change", "fix", "independent")


class Revisions(TypedDict):
    """Identify the introduction and its later upstream repair."""

    change: str
    fix: str


class History(Revisions, total=False):
    """Identify paths to restore on the introduction when requested."""

    omit: list[str]


class IndependentHistory(History):
    """Add an unrelated change from the same project as a comparison."""

    independent: str


class Case(IndependentHistory):
    """Locate a revision history in the local project cache."""

    project: str


def prepare(
    repo: Path, root: Path, case: History | IndependentHistory, side: Side
) -> Revision:
    """Compare one revision with its own parent, restoring omitted paths only for introductions."""
    head = case.get(side)
    if not isinstance(head, str):
        raise KeyError(side)
    base = git(repo, "rev-parse", head + "^").decode().strip()
    intent = git(repo, "show", "-s", "--format=%s", head).decode().strip()
    git(root, "init", "-q")
    objects = git(repo, "rev-parse", "--path-format=absolute", "--git-path", "objects")
    (root / ".git/objects/info/alternates").write_bytes(objects)
    if side == "change" and "omit" in case:
        git(root, "read-tree", head)
        git(root, "restore", "--source=" + base, "--staged", "--", *case["omit"])
        tree = git(root, "write-tree").decode().strip()
        head = (
            git(root, "commit-tree", tree, "-p", base, "-m", "candidate")
            .decode()
            .strip()
        )
    return Revision(base=base, head=head, intent=intent)


def main() -> None:
    """Run both builds on every revision and reject comparisons with limited searches."""
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "baseline", "candidate", "out"):
        parser.add_argument(key, type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    cases: list[Case] = json.loads(MANIFEST.read_text())
    builds = {
        "baseline": args.baseline.resolve(),
        "candidate": args.candidate.resolve(),
    }
    jobs: list[tuple[int, Side, str]] = [
        (i, s, b) for i in range(len(cases)) for s in SIDES for b in builds
    ]
    random.Random(613).shuffle(jobs)
    plan = dict(
        model=MODEL,
        builds={b: sha256(p.read_bytes()).hexdigest() for b, p in builds.items()},
        cases=cases,
        jobs=jobs,
    )
    args.out.mkdir(parents=True)
    (args.out / "plan.json").write_text(json.dumps(plan, indent=2))

    def run(job: tuple[int, Side, str]) -> str:
        """Review one isolated revision and return the validated report name."""
        i, side, build = job
        case = cases[i]
        repo = args.cache / case["project"].split("/")[1]
        path = args.out / f"{i + 1}-{side}-{build}.json"
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            entry = prepare(repo, root, case, side)
            review(
                builds[build],
                MODEL,
                root,
                entry,
                True,
                "head",
                path,
                audit=build == "candidate",
            )
            if "limit" in json.loads(path.read_text())["coverage"]["related"]:
                raise ValueError(f"Limited search in {path}")
        return path.stem

    failures = []
    with ThreadPoolExecutor(4) as pool:
        calls = {pool.submit(run, job): job for job in jobs}
        for call in as_completed(calls):
            if error := call.exception():
                failures.append(f"{calls[call]} {error}")
            else:
                print(call.result(), flush=True)
    if failures:
        raise SystemExit("\n".join(failures))


if __name__ == "__main__":
    main()
