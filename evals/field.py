"""Reconstruct the six held-out introductions, matched controls and upstream repairs."""

import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
from hashlib import sha256
import json
import os
from pathlib import Path
import random
from shlex import quote
import shutil
from tempfile import TemporaryDirectory
from typing import Literal

from oss import Revision, review
from replay import git
from six import MODEL
from unseen import History, prepare

MANIFEST = Path(__file__).with_suffix(".json")
Side = Literal["change", "control", "fix"]


class Target(History):
    """Select the production file in which to construct the control."""

    project: str
    path: str


class FieldCase(Target, total=False):
    """Use either a delimited region or a literal replacement, optionally limiting fix paths."""

    copy: list[str]
    before: str
    after: str
    fix_paths: list[str]


class ManifestCase(FieldCase):
    """Record the behavior to diagnose alongside the revisions used for review."""

    target: str


def correction(repo: Path, case: FieldCase) -> bytes:
    """Replace exactly one region of the original file with the selected correction."""
    path = case["path"]
    original = git(repo, "show", f"{case['change']}:{path}")
    if "copy" in case:
        start, stop = (x.encode() for x in case["copy"])

        def region(source: bytes) -> bytes:
            """Include both boundary markers in the selected bytes."""
            a = source.index(start)
            b = source.index(stop, a)
            return source[a : b + len(stop)]

        before = region(original)
        after = region(git(repo, "show", f"{case['fix']}:{path}"))
    elif "before" in case and "after" in case:
        before, after = case["before"].encode(), case["after"].encode()
    else:
        raise ValueError(f"Missing correction for {path}")
    if original.count(before) != 1 or before == after:
        raise ValueError(f"Unmatched control for {path}")
    return original.replace(before, after)


def fixture(cache: Path, root: Path, case: FieldCase, side: Side) -> Revision:
    """Build the introduction, its matched control or the requested upstream repair."""
    repo = cache / case["project"].split("/")[1]
    git(repo, "merge-base", "--is-ancestor", case["change"], case["fix"])
    entry = prepare(repo, root, case, "fix" if side == "fix" else "change")
    original = entry["head"]
    if side == "control":
        git(root, "read-tree", original)
        oid = git(root, "hash-object", "-w", "--stdin", data=correction(repo, case))
        git(
            root,
            "update-index",
            "--cacheinfo",
            "100644",
            oid.decode().strip(),
            case["path"],
        )
    elif side == "fix" and "fix_paths" in case:
        git(root, "read-tree", entry["base"])
        git(
            root,
            "restore",
            "--source=" + entry["head"],
            "--staged",
            "--",
            *case["fix_paths"],
        )
    else:
        return entry
    tree = git(root, "write-tree").decode().strip()
    entry["head"] = (
        git(root, "commit-tree", tree, "-p", entry["base"], "-m", "candidate")
        .decode()
        .strip()
    )
    if side == "control":
        changed = git(root, "diff", "--name-only", original, entry["head"])
        if changed.decode().splitlines() != [case["path"]]:
            raise ValueError(f"Unexpected control diff for {case['project']}")
    return entry


def capture(root: Path, binary: Path, out: Path, replay: bool = False) -> Path:
    """Record each stage or reproduce a final request with just the evidence removed."""
    codex = shutil.which("codex")
    if not codex:
        raise RuntimeError("Missing Codex CLI")
    wrapper = root / "review"
    wrapper.write_text(
        f'#!/bin/sh\nexport PATH={quote(str(root))}:"$PATH"\nexec {quote(str(binary))} "$@"\n'
    )
    proxy = root / "codex"
    header = f"#!/bin/sh\nset -eu\nd={quote(str(out))}\nreal={quote(codex)}\n"
    if replay:
        instructions, raw = (out / "final.input").read_bytes().rsplit(b"\n", 1)
        data = json.loads(raw)
        del data["evidence"]
        body = json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode()
        (out / "without.input").write_bytes(instructions + b"\n" + body)
        script = """
cat > replay.input
for stage in first audit final; do
    if cmp -s replay.input "$d/$stage.input" && cmp -s schema.json "$d/$stage.schema"; then
        if test "$stage" = final; then
            "$real" "$@" < "$d/without.input"
            cp answer "$d/without.json"
        else
            cp "$d/$stage.json" answer
        fi
        exit 0
    fi
done
echo "Replay did not match the recorded input" >&2
exit 1
"""
    else:
        script = """
stage=first
if test -f "$d/first.input"; then stage=audit; fi
if test -f "$d/audit.input"; then stage=final; fi
cat > "$d/$stage.input"
cp schema.json "$d/$stage.schema"
"$real" "$@" < "$d/$stage.input"
cp answer "$d/$stage.json"
"""
    proxy.write_text(header + script)
    for path in (wrapper, proxy):
        path.chmod(0o700)
    return wrapper


def main() -> None:
    """Prepare shuffled comparisons and optionally replay final requests without evidence."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", type=Path, default=MANIFEST)
    parser.add_argument("--cache", type=Path, default=Path("target/field"))
    parser.add_argument("--binary", type=Path, default=Path("target/field/frozen"))
    parser.add_argument(
        "--run", type=Path, help="New private output directory. Up to 72 model calls."
    )
    args = parser.parse_args()
    os.umask(0o077)
    cases: list[ManifestCase] = json.loads(args.manifest.read_bytes())
    jobs: list[tuple[int, Side]] = [
        (i, s) for i in range(len(cases)) for s in ("change", "control", "fix")
    ]
    random.Random(2707).shuffle(jobs)
    binary = args.binary.resolve()
    if args.run:
        args.run.mkdir(parents=True)
        plan = dict(
            cases=cases,
            jobs=jobs,
            binary=sha256(binary.read_bytes()).hexdigest(),
            model=MODEL,
        )
        (args.run / "plan.json").write_text(json.dumps(plan, indent=2))

    def run(j: int) -> str:
        """Prepare one tree and pair any final lookup with a replay omitting its evidence."""
        i, side = jobs[j]
        case = cases[i]
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            entry = fixture(args.cache, root, case, side)
            tree = git(root, "rev-parse", entry["head"] + "^{tree}").decode().strip()
            if args.run:
                out = args.run.resolve() / f"{j:02}"
                out.mkdir()
                (out / "entry.json").write_text(json.dumps(dict(entry, tree=tree)))
                review(
                    capture(root, binary, out),
                    MODEL,
                    root,
                    entry,
                    True,
                    "head",
                    out / "report.json",
                    audit=True,
                )
                if (out / "final.json").exists():
                    review(
                        capture(root, binary, out, replay=True),
                        MODEL,
                        root,
                        entry,
                        True,
                        "head",
                        out / "without-report.json",
                        audit=True,
                    )
                    if not (out / "without.json").exists():
                        raise ValueError("Missing paired final call")
            return f"{j:02} {case['project']} {side} {tree}"

    with ThreadPoolExecutor(4) as pool:
        calls = [pool.submit(run, j) for j in range(len(jobs))]
        for call in as_completed(calls):
            print(call.result(), flush=True)


if __name__ == "__main__":
    main()
