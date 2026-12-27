"""Reproduce upstream regressions in disposable trees and compare the same CLI with and without context."""

import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
from dataclasses import dataclass
import hashlib
import io
import json
import os
from pathlib import Path
import random
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
from typing import Literal, TypedDict

from replay import Report, environment, git

Side = Literal["change", "control"]


class Revision(TypedDict):
    """A single comparison with the intent from its head commit."""

    base: str
    head: str
    intent: str


class Pair(TypedDict):
    """An introduction and a matched control reviewed against the same base."""

    base: str
    change: str
    control: str
    intent: str


class Entry(Pair, total=False):
    """Record upstream provenance and any observations alongside a prepared pair."""

    project: str
    fix: str
    control_tree: str
    observations: dict[str, str]


@dataclass(frozen=True)
class Project:
    """Identify a GitHub repository by its owner and name."""

    project: str

    @property
    def name(self) -> str:
        """Return the repository directory name within the cache."""
        return self.project.split("/")[1]


@dataclass(frozen=True)
class Case(Project):
    """Pin a regression, its upstream test and the probe outputs on either side."""

    change: str
    fix: str
    production: str
    test: str
    expected: str
    broken: str
    probe: str


CASES = (
    Case(
        "networkx/networkx",
        "dba6e0fade37fc8a649ae31a9ec4f27a78773482",
        "772c8dcf1f615e239511277ee90241f3396c7648",
        "networkx/algorithms/shortest_paths/dense.py",
        "networkx/algorithms/shortest_paths/tests/test_dense.py",
        "0",
        "3",
        """import networkx as nx
g = nx.DiGraph()
g.add_edge("x", "x", weight=3)
print(nx.floyd_warshall_predecessor_and_distance(g)[1]["x"]["x"])
""",
    ),
    Case(
        "pallets/click",
        "262bdf02288daf9a37b9e815b44acafd62b5c6fe",
        "93c6966eb3a575c2b600434d1cc9f4b3aee505ac",
        "src/click/testing.py",
        "tests/test_chain.py",
        "0 first second",
        "1 first second Aborted!",
        """import click
from click.testing import CliRunner
@click.command()
@click.argument("source",type=click.File("r"))
def read(source):
    for line in source:
        click.echo(line.strip())
result = CliRunner().invoke(read, ["-"], input="first\\nsecond")
print(result.exit_code, *result.output.split())
""",
    ),
    Case(
        "d3/d3-array",
        "790f136fdad2aa5158fdfb19297071838830e655",
        "57225fc08cdcc6c53b0eca5a37774d95241b326f",
        "src/bin.js",
        "test/bin-test.js",
        "true",
        "false",
        """import bin from './src/bin.js'
import ticks from './src/ticks.js'
console.log(bin().thresholds(10)(ticks(1,2,10)).every(bucket => bucket.length === 1))
""",
    ),
    Case(
        "ruby/csv",
        "39da059c6d363136a80867a6cdb7f2ac42e48ecc",
        "8b94ac0f5fa859003c0f0113a20fa5accd09f974",
        "lib/csv.rb",
        "test/csv/test_interface.rb",
        "1",
        "2",
        """require './lib/csv'
rows = CSV.new("a,b\\nc,d\\n")
raise unless rows.shift == ["a","b"]
puts rows.count
""",
    ),
    Case(
        "python-humanize/humanize",
        "fb61d5aae902e4526cd733a90d7a96ecded11b0e",
        "11e62eeedb8990298c3612af82376dc2344d24f8",
        "src/humanize/filesize.py",
        "tests/test_filesize.py",
        "1 Bytes 1B",
        "1.125 Bytes 1.125B",
        """import runpy
size = runpy.run_path("src/humanize/filesize.py")["naturalsize"]
print(size(1.125), size(1.125,gnu=True))
""",
    ),
    Case(
        "shopspring/decimal",
        "bf7794e1a84f60c852064033cacc256c8b831e71",
        "3090cc487febd78d6016c2859c66308328a40e99",
        "decimal.go",
        "decimal_test.go",
        "16",
        "15",
        """package main
import (
    "fmt"
    "github.com/shopspring/decimal"
)
func main() {
    fmt.Println(decimal.New(1000000000000000, 0).NumDigits())
}
""",
    ),
)


def fixture(cache: Path, root: Path, case: Case) -> str:
    """Apply only the production fix to the original change and return the control commit."""
    repo = cache / case.name
    git(repo, "merge-base", "--is-ancestor", case.change, case.fix)
    paths = (
        git(repo, "diff", "--name-only", case.fix + "^", case.fix).decode().splitlines()
    )
    if not {case.production, case.test}.issubset(paths):
        raise ValueError(f"{case.name}: missing upstream fix or test")
    git(root, "init", "-q")
    objects = git(
        repo, "rev-parse", "--path-format=absolute", "--git-path", "objects"
    ).strip()
    (root / ".git/objects/info/alternates").write_bytes(objects + b"\n")
    git(root, "read-tree", case.change)
    patch = git(
        root,
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "-U1" if case.name == "decimal" else "-U3",
        case.fix + "^",
        case.fix,
        "--",
        case.production,
    )
    if case.name == "decimal":
        patch = patch.replace(
            b" \t\ti64 := v.Int64()\n", b" \t\ti64 := d.value.Int64()\n"
        )
    git(root, "apply", "--cached", "-", data=patch)
    tree = git(root, "write-tree").decode().strip()
    control = (
        git(root, "commit-tree", tree, "-p", case.change, "-m", "control")
        .decode()
        .strip()
    )
    if git(root, "diff", "--name-only", case.change, control).decode().splitlines() != [
        case.production
    ]:
        raise ValueError(f"{case.name}: invalid control")
    return control


def observe(repo: Path, case: Case, rev: str, work: Path) -> str:
    """Run the pinned probe in an exported revision and return its trimmed output."""
    with TemporaryDirectory(dir=work) as tmp:
        path = Path(tmp).resolve()
        archive = git(repo, "archive", "--format=tar", rev)
        with tarfile.open(fileobj=io.BytesIO(archive)) as files:
            files.extractall(path, filter="data")
        env = dict(
            PATH=os.environ["PATH"],
            HOME=str(work),
            TMPDIR=str(work),
            GOPROXY="off",
            GOTOOLCHAIN="local",
            GOWORK="off",
            CGO_ENABLED="0",
            GOCACHE=str(work / "cache"),
        )
        ext = Path(case.production).suffix
        if ext == ".py":
            cmd = [
                sys.executable,
                "-I",
                "-S",
                "-B",
                "-c",
                "import sys; sys.path[:0]=['src','.']\n" + case.probe,
            ]
        elif ext == ".js":
            cmd = ["node", "--input-type=module", "-e", case.probe]
        elif ext == ".rb":
            cmd = ["ruby", "--disable-gems", "-e", case.probe]
        elif ext == ".go":
            (path / "probe").mkdir()
            (path / "probe/main.go").write_text(case.probe)
            cmd = ["go", "run", "-mod=readonly", "./probe/main.go"]
        else:
            raise ValueError(ext)
        profile = f'(version 1)(allow default)(deny network*)(deny file-write*)(allow file-write* (subpath "{work}") (literal "/dev/null"))'
        result = subprocess.check_output(
            ["sandbox-exec", "-p", profile, *cmd], cwd=path, env=env, timeout=90
        )
        return result.decode().strip()


def verify(root: Path, case: Case, control: str) -> dict[str, str]:
    """Check all five historical and synthetic states against their expected outputs."""
    states = {
        "before": (case.change + "^", case.expected),
        "change": (case.change, case.broken),
        "before_fix": (case.fix + "^", case.broken),
        "upstream_fix": (case.fix, case.expected),
        "control": (control, case.expected),
    }
    observations = {}
    with TemporaryDirectory() as work:
        for label, (rev, expected) in states.items():
            value = observe(root, case, rev, Path(work).resolve())
            if value != expected:
                raise ValueError(
                    f"{case.name} {label}: expected {expected!r}, got {value!r}"
                )
            observations[label] = value
    return observations


def review(
    binary: Path,
    model: str,
    root: Path,
    entry: Revision | Pair,
    related: bool,
    side: Side | Literal["head"],
    out: Path,
    audit: bool = False,
) -> str:
    """Save a review and return its report stem after checking scope, coverage and status."""
    base = entry["base"]
    head = entry.get(side)
    if not isinstance(head, str):
        raise KeyError(side)
    args = [
        binary,
        "--base",
        base,
        "--head",
        head,
        "--intent",
        entry["intent"],
        "--model",
        model,
        "--json",
    ]
    if related:
        args.append("--related")
    if audit:
        args.append("--verify")
    proc = subprocess.run(
        args,
        cwd=root,
        env=environment(),
        stdout=subprocess.PIPE,
        timeout=640 * (1 + int(audit) + int(audit and related)),
    )
    out.write_bytes(proc.stdout)
    report: Report = json.loads(proc.stdout)
    paths = (
        git(root, "diff", "--name-only", "--no-renames", base, head)
        .decode()
        .splitlines()
    )
    pending = audit and bool(report.get("needs_test"))
    if (
        report["status"] != ("incomplete" if pending else "complete")
        or report["coverage"]["reviewed"] != sorted(paths)
        or report["coverage"]["excluded"]
        or report["errors"]
        or report["base"] != base
        or report["merge_base"] != base
        or report["head"] != head
        or report["since"] is not None
        or proc.returncode != (2 if pending else int(bool(report["findings"])))
        or (not related and report["coverage"].get("context"))
    ):
        raise ValueError(f"Incomplete review {out.stem}. Do not score this run.")
    return out.stem


def fetch(cache: Path, case: Project) -> None:
    """Populate a missing cache entry with a bare clone of the upstream project."""
    repo = cache / case.name
    if not repo.exists():
        cache.mkdir(parents=True, exist_ok=True)
        with TemporaryDirectory(dir=cache) as tmp:
            subprocess.run(
                [
                    "git",
                    "-c",
                    "core.hooksPath=/dev/null",
                    "clone",
                    "-q",
                    "--bare",
                    "--single-branch",
                    "--no-tags",
                    f"https://github.com/{case.project}.git",
                    tmp,
                ],
                check=True,
                env=dict(
                    environment(), GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1"
                ),
            )
            Path(tmp).rename(repo)


def main() -> None:
    """Prepare the selected pairs and optionally verify probes and collect review reports."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cache", type=Path, default=Path("target/oss/repos"))
    parser.add_argument(
        "--fetch", action="store_true", help="Clone missing public repositories."
    )
    parser.add_argument(
        "--verify",
        action="store_true",
        help="Run the pinned upstream code with local probes on macOS.",
    )
    parser.add_argument(
        "--run",
        action="store_true",
        help="After verification, use 24 model calls or 8 with --repeat-change.",
    )
    parser.add_argument("--binary", type=Path, default=Path("target/release/review"))
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--audit-findings",
        action="store_true",
        help="Review the six original changes with --related and --verify, at most 18 calls.",
    )
    mode.add_argument(
        "--repeat-change",
        choices=[case.name for case in CASES],
        help="Measure sampling variation on one original change, four fresh calls per mode.",
    )
    parser.add_argument("--model")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if args.run and not (args.out and args.model and args.verify):
        parser.error("--run requires --verify, --out and --model")
    os.umask(0o077)
    if args.run:
        args.out.mkdir(parents=True, exist_ok=False)
    with TemporaryDirectory() as tmp:
        entries: dict[str, Entry] = {}
        jobs: list[tuple[str, Side, bool]] = []
        for case in CASES:
            if args.repeat_change and args.repeat_change != case.name:
                continue
            if args.fetch:
                fetch(args.cache, case)
            root = Path(tmp) / case.name
            root.mkdir()
            control = fixture(args.cache, root, case)
            entry = Entry(
                project=case.project,
                base=git(root, "rev-parse", case.change + "^").decode().strip(),
                change=case.change,
                fix=case.fix,
                control=control,
                control_tree=git(root, "rev-parse", control + "^{tree}")
                .decode()
                .strip(),
                intent=git(root, "show", "-s", "--format=%s", case.change)
                .decode()
                .strip(),
            )
            if args.verify:
                entry["observations"] = verify(root, case, control)
            entries[case.name] = entry
            print(case.project, entry.get("observations", "prepared"), flush=True)
            sides: list[Side] = (
                ["change"] * 4 if args.repeat_change else ["change", "control"]
            )
            if args.audit_findings:
                jobs.append((case.name, "change", True))
            else:
                jobs.extend(
                    (case.name, side, r) for side in sides for r in [False, True]
                )
        if args.audit_findings:
            print(
                f"{len(jobs)} reviews and at most {2 * len(jobs)} verification calls",
                flush=True,
            )
        else:
            print(f"{len(jobs)} planned calls", flush=True)
        if not args.run:
            return
        binary = args.binary.resolve()
        random.Random(42).shuffle(jobs)
        plan = dict(
            binary=hashlib.sha256(binary.read_bytes()).hexdigest(),
            model=args.model,
            audit_findings=args.audit_findings,
            entries=entries,
            jobs=jobs,
        )
        (args.out / "plan.json").write_text(json.dumps(plan, indent=2))

        with ThreadPoolExecutor(3) as pool:
            calls = [
                pool.submit(
                    review,
                    binary,
                    args.model,
                    Path(tmp) / name,
                    entries[name],
                    related,
                    side,
                    args.out / f"{i}.json",
                    args.audit_findings,
                )
                for i, (name, side, related) in enumerate(jobs)
            ]
            for count, call in enumerate(as_completed(calls), 1):
                print(f"{count}/{len(jobs)} report {call.result()}", flush=True)


if __name__ == "__main__":
    main()
