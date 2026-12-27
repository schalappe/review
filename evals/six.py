"""Replay a frozen reviewer against 30 upstream changes and matched corrections."""

import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
import hashlib
import json
import os
from pathlib import Path
import random
from tempfile import TemporaryDirectory
from typing import TypedDict

from oss import Pair, Project, Side, fetch, review
from replay import git

MANIFEST = Path(__file__).with_suffix(".json")
MODEL = "gpt-6.3-astra"
FROZEN = "635672027420133c19c6d11b2e59ae02ef30ee9700c4b3290218a6145faad1e1"


class Patch(TypedDict):
    """Locate a production repair and specify how much diff context to retain."""

    change: str
    fix: str
    path: str
    lines: int


class Case(Patch, total=False):
    """Allow a repair to exclude a test embedded in the production file."""

    omit_test_hunk: bool


class ManifestCase(Case):
    """Associate a patch with its upstream repository and expected diagnosis."""

    project: str
    target: str


class Entry(Pair):
    """Track both tree IDs so a replay can verify the prepared inputs."""

    tree: str
    corrected: str


def prepare(repo: Path, root: Path, case: Case) -> Entry:
    """Construct two sibling commits differing only by the selected production repair."""
    root.mkdir()
    git(root, "init", "-q")
    objects = git(repo, "rev-parse", "--path-format=absolute", "--git-path", "objects")
    (root / ".git/objects/info/alternates").write_bytes(objects)

    def value(*args: str) -> str:
        """Read a text result from Git in the disposable repository."""
        return git(root, *args).decode().strip()

    change, fix, path = case["change"], case["fix"], case["path"]
    git(root, "merge-base", "--is-ancestor", change, fix)
    base = value("rev-parse", change + "^")
    if repo.name == "vega-lite":
        git(root, "read-tree", base)
        git(root, "restore", "--source=" + change, "--staged", "--", "src", "test")
    else:
        git(root, "read-tree", change)

    def snapshot() -> tuple[str, str]:
        """Commit the current index against the shared base and return both object IDs."""
        tree = value("write-tree")
        return value("commit-tree", tree, "-p", base, "-m", "candidate"), tree

    original, tree = snapshot()
    n = case["lines"]
    patch = git(root, "diff", f"-U{n}", fix + "^", fix, "--", path)
    if case.get("omit_test_hunk"):
        patch, marker, tail = patch.partition(b"@@ -258,4 +326,61 @@ mod tests")
        if not marker or b"#[test]" not in tail:
            raise ValueError(path)
    if not n:
        removed = [
            line[1:]
            for line in patch.splitlines()
            if line.startswith(b"-") and not line.startswith(b"---")
        ]
        if (
            len(removed) != 1
            or value("show", change + ":" + path)
            .splitlines()
            .count(removed[0].decode())
            != 1
        ):
            raise ValueError(path)
    git(root, "apply", "--cached", *([] if n else ["--unidiff-zero"]), "-", data=patch)
    control, corrected = snapshot()
    if value("diff", "--name-only", original, control) != path:
        raise ValueError(path)
    for head in [original, control]:
        if path not in value("diff", "--name-only", base, head).splitlines():
            raise ValueError("Unchanged target " + path)
    return Entry(
        base=base,
        change=original,
        control=control,
        tree=tree,
        corrected=corrected,
        intent=value("show", "-s", "--format=%s", change),
    )


def omit_compiled(root: Path, entry: Entry) -> Entry:
    """Retry a Vega-Lite pair without unchanged renderings, preserving both diffs."""
    reduced = entry.copy()
    for key in ("base", "change", "control"):
        git(root, "read-tree", entry[key])
        git(root, "rm", "-q", "-r", "--cached", "--", "examples/compiled")
        tree = git(root, "write-tree").decode().strip()
        parents = [] if key == "base" else ["-p", reduced["base"]]
        reduced[key] = (
            git(root, "commit-tree", tree, *parents, "-m", "candidate").decode().strip()
        )
        if key != "base":
            old = git(root, "diff", "-U8", entry["base"], entry[key])
            new = git(root, "diff", "-U8", reduced["base"], reduced[key])
            if old != new:
                raise ValueError(f"Reduced tree changed the {key} diff")
            reduced["tree" if key == "change" else "corrected"] = tree
    return reduced


def main() -> None:
    """Prepare the requested pairs and optionally review them with the frozen binary."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cache", type=Path, default=Path("target/six"))
    parser.add_argument("--binary", type=Path, default=Path("target/six/frozen"))
    parser.add_argument("--fetch", action="store_true")
    parser.add_argument("--run", type=Path, metavar="NEW_DIRECTORY")
    parser.add_argument(
        "--pair", type=int, help="One 1-based manifest row for a separate replay."
    )
    parser.add_argument(
        "--omit-compiled",
        action="store_true",
        help="Exclude examples/compiled from all three trees of a single Vega-Lite replay.",
    )
    args = parser.parse_args()
    os.umask(0o077)
    cases: list[ManifestCase] = json.loads(MANIFEST.read_text())
    if args.pair is not None and not 1 <= args.pair <= len(cases):
        parser.error("Unknown pair")
    if args.omit_compiled and (
        not args.pair or cases[args.pair - 1]["project"] != "vega/vega-lite"
    ):
        parser.error("--omit-compiled requires a Vega-Lite --pair")
    with TemporaryDirectory() as tmp:
        entries: dict[int, Entry] = {}
        for i, case in enumerate(cases, 1):
            if args.pair and i != args.pair:
                continue
            project = Project(case["project"])
            if args.fetch:
                fetch(args.cache, project)
            entries[i] = prepare(args.cache / project.name, Path(tmp) / str(i), case)
            if args.omit_compiled:
                entries[i] = omit_compiled(Path(tmp) / str(i), entries[i])
        jobs: list[tuple[int, Side]] = [
            (i, s) for i in entries for s in ("change", "control")
        ]
        random.Random(20261227).shuffle(jobs)
        print(len(jobs), "reviews prepared", flush=True)
        if not args.run:
            return
        binary = args.binary.resolve()
        if hashlib.sha256(binary.read_bytes()).hexdigest() != FROZEN:
            parser.error("Expected the frozen campaign binary")
        args.run.mkdir(parents=True, exist_ok=False)
        plan = dict(
            binary=FROZEN,
            omit_compiled=args.omit_compiled,
            model=MODEL,
            manifest=hashlib.sha256(MANIFEST.read_bytes()).hexdigest(),
            entries=entries,
            jobs=jobs,
        )
        (args.run / "plan.json").write_text(json.dumps(plan, indent=2))
        failures = []
        with ThreadPoolExecutor(5) as pool:
            calls = {
                pool.submit(
                    review,
                    binary,
                    MODEL,
                    Path(tmp) / str(i),
                    entries[i],
                    True,
                    side,
                    args.run / f"{j:02}.json",
                    True,
                ): j
                for j, (i, side) in enumerate(jobs, 1)
            }
            for count, call in enumerate(as_completed(calls), 1):
                try:
                    print(f"{count}/{len(jobs)} report {call.result()}", flush=True)
                except Exception as exc:
                    failures.append(calls[call])
                    print(
                        f"{count}/{len(jobs)} invalid report {calls[call]}: {exc}",
                        flush=True,
                    )
        if failures:
            raise SystemExit(f"Do not score invalid reports {failures}")


if __name__ == "__main__":
    main()
