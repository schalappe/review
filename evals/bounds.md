# Context and citation replay · 2026-12-27

All six previously blocked reviews returned usable reports on the original
trees. Three still required a test. Keep this targeted replay separate from
the [frozen campaign](six.md). We selected the cases after seeing failures,
and the model can return different findings between runs.

## Local preparation

We rebuilt both sides of each [manifest](six.json) row with
[`prepare`](six.py), without removing compiled examples. We checked the base,
both tree IDs and intent against the original plan. We ran the release CLI
with `--related --verify --json` and three concurrent workers. A local Codex
stand-in captured the input and returned an empty list. Timing covers CLI
startup, Git operations, selection, the stand-in and report generation.
It excludes fixture setup and model time.

All 60 inputs were prepared without errors or search limits. Median elapsed
time was 366 ms and the slowest invocation took 572 ms on this machine.
The four previously interrupted Vega-Lite inputs took 389–413 ms. Each
included six excerpts and none came from `examples/compiled/`. The frozen
binary exceeded a three-second local cutoff on all four in a separate
reproduction. This is a lower bound on that run, not a speedup estimate.

Additional synthetic Git trees exercised a 4,100-file input and a
110,000-file generated directory. The former stopped at 4,096 files.
The latter reached the tree listing limit without any blob reads for related
context. Both retained the changed patch. The Rust suite covers byte limits,
a stalled Git process, generated paths, explicit attachments and citations.

## Citation isolation

We replayed the two original JTS candidate lists with a live verifier.
The JSON evidence and candidates were identical across binaries on each
side. The old verifier succeeded on the change but omitted one space before
two tabs on the control at line 213. The old CLI rejected that response.
This confirms a failure mechanism on replay. The original campaign did
not retain the raw verifier answers.

The new verifier returned the expected paths and signed line markers for
all three candidates. The CLI reproduced the exact numbered lines, including
the mixed indentation. All three checks were supported, including the claim
that an open line could lose its last segment.

## Fresh reviews

We ran both passes when applicable with `gpt-6.3-astra` on the same six
inputs, without original findings. We compared each reported citation with
the numbered patch for its file and side. All seven matched. No files were
excluded and no report had an error. Three reports were incomplete solely
because at least one claim needed a test.

| Pair | Change | Matched control |
| --- | --- | --- |
| Vega-Lite 6 | Wrapper lookup surfaced, pending a test | Two other pending claims about field names |
| Vega-Lite 8 | Regression transform misclassification surfaced, pending a test | No findings |
| JTS 17 | Last-segment regression missed. A different sampling issue was supported | Sampling issue also supported |

The JTS result separates detection from verification. A correct citation
does not establish that the reviewer found every relevant defect. The matched
controls repair one target each. Other claims remain unadjudicated.

The replay used 15 model calls including the four isolated verification calls.
The release binary SHA-256 was
`7dc1beedd9d36af2ee4f18c9f68d0c4e52b0ca75299f3662e4050e95245f8cdf`.
The original binary, manifest and scores were left unchanged.
