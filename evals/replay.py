"""Replay private, test-backed changes through two review binaries. No historical code is executed."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import re
import subprocess
from tempfile import TemporaryDirectory
from typing import Literal, TypedDict

Side = Literal["old", "fix"]


class Row(TypedDict):
    """One historical change, its partition and the evidence for its correction."""

    family: str
    branch: str
    split: Literal["train", "holdout"]
    base: str
    old: str
    fix: str
    path: str
    test: str
    blob: str
    names: list[str]
    red: int
    green: int


class Source(TypedDict):
    """Identify a passage supplied to the reviewer."""

    file: str
    line: int
    end_line: int
    origin: str


class FileCoverage(TypedDict):
    """Account for the files reviewed and the reason for each exclusion."""

    reviewed: list[str]
    excluded: dict[str, str]


class Coverage(FileCoverage, total=False):
    """Include the supporting excerpts when the reviewer received context."""

    context: list[Source]


class ReviewResult(TypedDict):
    """Describe the scope and outcome checked before scoring a review."""

    base: str
    merge_base: str
    head: str
    since: str | None
    status: Literal["complete", "incomplete"]
    coverage: Coverage
    errors: list[str]
    findings: list[dict[str, object]]


class Report(ReviewResult, total=False):
    """Include claims that still require an executable test after verification."""

    needs_test: list[dict[str, object]]


def environment() -> dict[str, str]:
    """Keep the caller's environment without Git overrides from the working repository."""
    return {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}


def git(repo: Path | str, *args: str, data: bytes | None = None) -> bytes:
    """Run Git with literal paths and fixed fixture identities and return raw stdout."""
    env = dict(
        environment(),
        GIT_CONFIG_GLOBAL=os.devnull,
        GIT_CONFIG_NOSYSTEM="1",
        GIT_NO_REPLACE_OBJECTS="1",
        GIT_NO_LAZY_FETCH="1",
        GIT_LITERAL_PATHSPECS="1",
        GIT_AUTHOR_NAME="Fixture",
        GIT_AUTHOR_EMAIL="fixture@example.invalid",
        GIT_COMMITTER_NAME="Fixture",
        GIT_COMMITTER_EMAIL="fixture@example.invalid",
    )
    return subprocess.check_output(
        [
            "git",
            "-C",
            repo,
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "protocol.allow=never",
            *args,
        ],
        env=env,
        input=data,
        timeout=60,
    )


def validate(repo: Path, rows: list[Row]) -> None:
    """Check all partitions before selecting one. These attestations cannot prove severity."""
    seen: set[str] = set()
    splits: dict[tuple[str, str], str] = {}
    for row in rows:
        key = row["family"]
        if not re.fullmatch("[0-9a-f]{64}", key) or key in seen:
            raise ValueError("Invalid or repeated family")
        seen.add(key)
        if row["split"] not in ("train", "holdout"):
            raise ValueError("Unknown split")
        for field in ("branch", "old", "fix", "path"):
            group = ("revision" if field in ("old", "fix") else field, row[field])
            if splits.setdefault(group, row["split"]) != row["split"]:
                raise ValueError(f"Cross-partition overlap for {key}")
        for field in ("old", "fix", "base"):
            if not re.fullmatch("[0-9a-f]{40}", row[field]):
                raise ValueError("Expected a complete commit ID")
        git(repo, "merge-base", "--is-ancestor", row["base"], row["old"])
        git(repo, "merge-base", "--is-ancestor", row["old"], row["fix"])
        test = git(repo, "cat-file", "blob", row["fix"] + ":" + row["test"])
        if (
            min(row["red"], row["green"]) < 2
            or not isinstance(row["names"], list)
            or not row["names"]
            or hashlib.sha256(test).hexdigest() != row["blob"]
            or any(not name or name.encode() not in test for name in row["names"])
        ):
            raise ValueError(f"Missing test evidence for {key}")
        if row["path"] == row["test"] or row["path"] == "REVIEW.md":
            raise ValueError("Expected a production file")
        versions = [
            git(repo, "ls-tree", "-z", row[side], "--", row["path"])
            for side in ("base", "old", "fix")
        ]
        if any(
            entry and not entry.startswith((b"100644 blob ", b"100755 blob "))
            for entry in versions
        ):
            raise ValueError("Expected a regular file")
        if len(set(versions)) != 3 or not all(versions[1:]):
            raise ValueError(f"Missing or identical patch for {key}")


def snapshot(repo: Path, root: Path, row: Row, side: Side) -> tuple[str, str]:
    """Expose just one file, with neutral commit messages and no connection to the original repository."""
    git(root, "init", "-q")
    path = row["path"]

    def commit(revision: str, *parent: str) -> str:
        """Copy the selected blob into the isolated index and commit the resulting tree."""
        entry = git(repo, "ls-tree", "-z", revision, "--", path)
        if entry:
            mode, _, oid = entry.split(b"\t", 1)[0].decode().split()
            git(
                root,
                "hash-object",
                "-w",
                "--stdin",
                data=git(repo, "cat-file", "blob", oid),
            )
            git(root, "update-index", "--add", "--cacheinfo", mode, oid, path)
        tree = git(root, "write-tree").decode().strip()
        return (
            git(root, "commit-tree", tree, *parent, "-m", "snapshot").decode().strip()
        )

    base = commit(row["base"])
    return base, commit(row[side], "-p", base)


def main() -> None:
    """Validate both partitions and optionally compare the builds on the selected split."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("--split", choices=["train", "holdout"], required=True)
    parser.add_argument("--model", required=True)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument(
        "--with-definitions",
        action="store_true",
        help="Enable excerpts in the candidate only.",
    )
    parser.add_argument(
        "--run",
        action="store_true",
        help="Consume model quota. Default only validates inputs.",
    )
    args = parser.parse_args()
    os.umask(0o077)
    manifest = args.manifest.read_bytes()
    rows: list[Row] = [json.loads(line) for line in manifest.splitlines()]
    validate(args.repo, rows)
    engines = {
        "baseline": args.baseline.resolve(),
        "candidate": args.candidate.resolve(),
    }
    jobs: list[tuple[Row, Side, str]] = [
        (row, side, arm)
        for row in rows
        if row["split"] == args.split
        for side in ("old", "fix")
        for arm in engines
    ]
    if not jobs:
        parser.error("Empty partition")
    random.Random(42).shuffle(jobs)
    print(f"{len(jobs)} planned calls")
    if not args.run:
        return
    args.out.mkdir(parents=True, exist_ok=False)
    plan = dict(
        model=args.model,
        with_definitions=args.with_definitions,
        manifest=hashlib.sha256(manifest).hexdigest(),
        binaries={
            k: hashlib.sha256(v.read_bytes()).hexdigest() for k, v in engines.items()
        },
        jobs=[(row["family"], side, arm) for row, side, arm in jobs],
    )
    (args.out / "plan.json").write_text(json.dumps(plan))
    for index, (row, side, arm) in enumerate(jobs):
        with TemporaryDirectory() as tmp:
            base, head = snapshot(args.repo, Path(tmp), row, side)
            options = (
                ["--with-definitions"]
                if arm == "candidate" and args.with_definitions
                else []
            )
            result = subprocess.run(
                [
                    engines[arm],
                    *options,
                    "--base",
                    base,
                    "--head",
                    head,
                    "--model",
                    args.model,
                    "--json",
                ],
                cwd=tmp,
                env=environment(),
                stdout=subprocess.PIPE,
                timeout=640,
            )
        (args.out / f"{index}.json").write_bytes(result.stdout)
        report: Report = json.loads(result.stdout)
        if (
            report["status"] != "complete"
            or report["errors"]
            or report["coverage"]["excluded"]
            or not isinstance(report["findings"], list)
            or result.returncode != int(bool(report["findings"]))
            or report["merge_base"] != base
            or report["since"] is not None
            or report["coverage"]["reviewed"] != [row["path"]]
            or report["head"] != head
            or report["base"] != base
        ):
            raise RuntimeError(
                f"Incomplete run at {index}. Exclude the campaign from comparisons."
            )
        print(f"{index + 1}/{len(jobs)}", flush=True)


if __name__ == "__main__":
    main()
