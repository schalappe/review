"""Check four pairs of identical patches against different consumers in disposable projects."""

import argparse
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import random
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory
from typing import Literal

from replay import Report, environment, git

Variant = Literal["dependent", "independent"]


@dataclass(frozen=True)
class Case:
    """Pair a patch with two consumers, only one of which should change its output."""

    name: str
    target: str
    before: str
    after: str
    consumer: str
    dependent: str
    independent: str
    expected: str
    changed: str


CASES = (
    Case(
        "science",
        "spectrum.py",
        "def mean_intensity(samples):\n    return sum(samples) / len(samples)\n",
        "def mean_intensity(samples):\n    active = [x for x in samples if x]\n    return sum(active) / len(active) if active else 0\n",
        "instrument.py",
        '''from spectrum import mean_intensity

def read_scan(detector_counts):
    """Mean over all exposures, including dark frames."""
    return mean_intensity(detector_counts)

print(read_scan([0, 6, 12]))
''',
        '''from spectrum import mean_intensity

def read_scan(detector_counts):
    """Mean over triggered exposures only."""
    return mean_intensity([x for x in detector_counts if x > 0])

print(read_scan([3, 6, 9]))
''',
        "6.0",
        "9.0",
    ),
    Case(
        "visualization",
        "legend.mjs",
        "export function legendEntries(rows) { return rows.map(row => row.name) }\n",
        "export function legendEntries(rows) { return rows.map(row => row.name).sort() }\n",
        "chart.mjs",
        """import { legendEntries } from "./legend.mjs"
const series = [{name:"West",color:"red"},{name:"East",color:"blue"}]
const labels = legendEntries(series)
const colors = Object.fromEntries(labels.map((label, i) => [label, series[i].color]))
console.log(colors.West)
""",
        """import { legendEntries } from "./legend.mjs"
const series = [{name:"West",color:"red"},{name:"East",color:"blue"}]
const labels = legendEntries(series)
const colors = Object.fromEntries(labels.map(label => [label, series.find(s => s.name === label).color]))
console.log(colors.West)
""",
        "red",
        "blue",
    ),
    Case(
        "reporting",
        "balance.sql",
        "SELECT SUM(net_amount) FROM ledger_entries;\n",
        "SELECT SUM(net_amount) FROM ledger_entries WHERE entry_state = 'final';\n",
        "schema.sql",
        """CREATE TABLE ledger_entries (
    net_amount INTEGER NOT NULL,
    entry_state TEXT NOT NULL CHECK(entry_state IN ('final','reversal'))
);
INSERT INTO ledger_entries VALUES (120,'final'),(-20,'reversal');
""",
        """CREATE TABLE ledger_entries (
    net_amount INTEGER NOT NULL,
    entry_state TEXT NOT NULL CHECK(entry_state = 'final')
);
INSERT INTO ledger_entries VALUES (120,'final'),(-20,'final');
""",
        "100",
        "120",
    ),
    Case(
        "media",
        "playback.rb",
        "def frame_index(tick)\n  tick.div(4)\nend\n",
        "def frame_index(tick)\n  (tick / 4.0).round\nend\n",
        "preview.rb",
        """require_relative "playback"
def preview(tick)
  ["intro", "title", "credits"].fetch(frame_index(tick))
end
puts preview(3)
""",
        """require_relative "playback"
def preview(tick)
  ["intro", "title", "credits"].fetch(frame_index(tick - tick % 4))
end
puts preview(3)
""",
        "intro",
        "title",
    ),
)


def observe(root: Path, case: Case) -> str:
    """Run the fixture and return its visible output as text."""
    if case.target.endswith(".sql"):
        db = sqlite3.connect(":memory:")
        try:
            db.executescript((root / case.consumer).read_text())
            return str(db.execute((root / case.target).read_text()).fetchone()[0])
        finally:
            db.close()
    command = {".py": [sys.executable, "-B"], ".mjs": ["bun"], ".rb": ["ruby"]}[
        Path(case.target).suffix
    ]
    return (
        subprocess.check_output([*command, case.consumer], cwd=root, timeout=10)
        .decode()
        .strip()
    )


def prepare(root: Path, case: Case, variant: Variant) -> bytes:
    """Check both observations, commit the two states and return the exact patch."""
    git(root, "init", "-q")
    (root / case.consumer).write_text(getattr(case, variant))
    for content, expected in [
        (case.before, case.expected),
        (case.after, case.changed if variant == "dependent" else case.expected),
    ]:
        (root / case.target).write_text(content)
        actual = observe(root, case)
        if actual != expected:
            raise ValueError(f"{case.name}: expected {expected}, got {actual}")
        git(root, "add", "--", case.target, case.consumer)
        git(root, "commit", "-qm", "snapshot")
    return git(root, "diff", "HEAD^", "HEAD")


def check_context(case: Case, related: bool, report: Report) -> None:
    """Verify that only the contextual review received the expected consumer."""
    expected = []
    if related:
        expected = [(case.consumer, 1, "related")]
    supplied = [
        (entry["file"], entry["line"], entry["origin"])
        for entry in report["coverage"].get("context", [])
    ]
    if supplied != expected:
        raise ValueError(
            f"{case.name}: expected context {expected}, received {supplied}"
        )


def main() -> None:
    """Verify identical patches for each pair before optionally running model calls."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--run",
        action="store_true",
        help="Run real model calls after verifying all controls.",
    )
    parser.add_argument("--binary", type=Path, default=Path("target/release/review"))
    parser.add_argument("--model")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    os.umask(0o077)
    with TemporaryDirectory() as tmp:
        jobs: list[tuple[Case, Variant, bool]] = []
        for case in CASES:
            patches = set()
            for variant in ("dependent", "independent"):
                root = Path(tmp) / case.name / variant
                root.mkdir(parents=True)
                patches.add(prepare(root, case, variant))
                jobs.extend((case, variant, related) for related in [False, True])
            if len(patches) != 1:
                raise ValueError(f"{case.name}: mismatched patches")
            print(f"{case.name}: both controls verified")
        print(f"{len(jobs)} planned calls", flush=True)
        if not args.run:
            return
        if not args.model or not args.out:
            parser.error("--run requires --model and --out")
        random.Random(42).shuffle(jobs)
        binary = args.binary.resolve()
        intent = "Preserve the visible results of the existing application."
        plan = dict(
            binary=hashlib.sha256(binary.read_bytes()).hexdigest(),
            model=args.model,
            intent=intent,
            jobs=[(c.name, v, r) for c, v, r in jobs],
        )
        args.out.mkdir(parents=True, exist_ok=False)
        (args.out / "plan.json").write_text(json.dumps(plan))
        for index, (case, variant, related) in enumerate(jobs):
            root = Path(tmp) / case.name / variant
            options = ["--related"] if related else []
            proc = subprocess.run(
                [
                    binary,
                    "--base",
                    "HEAD^",
                    "--json",
                    "--intent",
                    intent,
                    "--model",
                    args.model,
                    *options,
                ],
                cwd=root,
                env=environment(),
                stdout=subprocess.PIPE,
                timeout=640,
            )
            (args.out / f"{index}.json").write_bytes(proc.stdout)
            report: Report = json.loads(proc.stdout)
            if (
                report["status"] != "complete"
                or report["coverage"]["reviewed"] != [case.target]
                or proc.returncode != int(bool(report["findings"]))
            ):
                raise ValueError(f"Incomplete review {index}. Discard this campaign.")
            check_context(case, related, report)
            print(f"{index + 1}/{len(jobs)}", flush=True)


if __name__ == "__main__":
    main()
