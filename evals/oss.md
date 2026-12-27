# Open-source regression corpus

These are six upstream changes from six repositories. Each case has a
specific observable failure, an upstream correction with a test change and
a small independent [executable probe](oss.py). No prior review label is used.
The corpus targets behavior. Inclusion does not establish that a defect is
severe enough for the CLI's major-or-critical reporting policy.

See the [first campaign results](oss-results.md) for observations and limits.

## Cases and scoring rules

A finding must identify the mechanism and a triggering input with the same
consequence. An equivalent example counts. A shared file, an ungrounded
warning or a different bug does not. Count each scenario at most once per
review, then check whether the same diagnosis persists on the control.

| Project | Original change | Upstream fix and tests | Qualifying diagnosis |
| --- | --- | --- | --- |
| NetworkX · graphs, Python | [Callable weights](https://github.com/networkx/networkx/commit/dba6e0fade37fc8a649ae31a9ec4f27a78773482) | [Self-loop](https://github.com/networkx/networkx/commit/772c8dcf1f615e239511277ee90241f3396c7648) | A positive self-loop overwrites the zero distance from a node to itself. |
| Click · CLI testing, Python | [EOF handling](https://github.com/pallets/click/commit/262bdf02288daf9a37b9e815b44acafd62b5c6fe) | [Normal iteration](https://github.com/pallets/click/commit/93c6966eb3a575c2b600434d1cc9f4b3aee505ac) | Iterating stdin to exhaustion in CliRunner raises EOFError instead of ending normally and the command aborts. |
| D3 Array · histogram binning, JavaScript | [Quantization](https://github.com/d3/d3-array/commit/790f136fdad2aa5158fdfb19297071838830e655) | [Fractional boundaries](https://github.com/d3/d3-array/commit/57225fc08cdcc6c53b0eca5a37774d95241b326f) | Rounding in the fractional-step fast path places a threshold value in the preceding bin. An out-of-range index at the maximum is a separate bug. |
| Ruby CSV · streaming, Ruby | [Scanner rewrite](https://github.com/ruby/csv/commit/39da059c6d363136a80867a6cdb7f2ac42e48ecc) | [Iterator state](https://github.com/ruby/csv/commit/8b94ac0f5fa859003c0f0113a20fa5accd09f974) | Calling shift and then iterating the same reader returns a row already consumed. |
| Humanize · formatting, Python | [Formatting refactor](https://github.com/python-humanize/humanize/commit/fb61d5aae902e4526cd733a90d7a96ecded11b0e) | [Fractional bytes](https://github.com/python-humanize/humanize/commit/11e62eeedb8990298c3612af82376dc2344d24f8) | Unscaled fractional byte values retain their fractional part instead of using the prior integer formatting. Track this lower-impact case separately. |
| Shopspring Decimal · arithmetic, Go | [Digit counting](https://github.com/shopspring/decimal/commit/bf7794e1a84f60c852064033cacc256c8b831e71) | [Powers of ten](https://github.com/shopspring/decimal/commit/3090cc487febd78d6016c2859c66308328a40e99) | The logarithm of an exact power of ten rounds down and truncation loses a digit. The failure is platform-sensitive. |

## Reproduce

From the repository root, prepare the Git objects without executing any
downloaded application code or calling a model.

```sh
python3.13 -B evals/oss.py --fetch
```

This clones the default branch histories into `target/oss/repos/` without
checking them out. Existing repositories are reused. The harness resolves
full Git hashes and uses throwaway repositories. The initial fetch uses
GitHub bandwidth. No credentials or additional service are required.

To execute the six probes, use a disposable macOS environment with Git,
Python 3.13, Node.js, Ruby, Go and `sandbox-exec`. Only run code you trust.
The wrapper withholds inherited account settings, denies networking and
restricts writes to temporary files. It does not isolate all local reads.
No project installation or package manager scripts are required.

```sh
python3.13 -B evals/oss.py --verify
```

For each case require the expected output on the first parent, the broken
output on the introducing change and the parent of the fix, then the
expected output on the upstream fix and on the reconstructed control.
A different observation aborts the experiment before any model calls.
The probes exercise selected behavior and do not run the upstream suites.

To run the model, build once and use a fresh output directory. This consumes
24 Codex calls with three workers. Each call can take up to ten minutes.
Progress is printed after verification and as each report arrives.

```sh
cargo build --release --locked
python3.13 -B evals/oss.py --verify --run --model MODEL --out evals/private/run-oss
```

For a focused check of the optional verification pass, add `--audit-findings`
to the run command above and choose a new output directory. This selects the
six original changes with `--related --verify` and uses at most eighteen model
calls. The harness keeps the incomplete status when a test is required and
rejects technical errors. Report supported, pending and refuted diagnoses
separately. The harness option `--verify` runs the local corpus probes.
The product flag `review --verify` performs static verification. With
`--related` it can also recheck pending claims against retrieved definitions.

To inspect sampling variance on one incident, add `--repeat-change decimal`
and choose a new output directory. This runs four reviews per mode on that
original change only. It costs eight calls. Keep these repeats separate.

Both arms see the original commit subject as intent and the whole committed
change against its first parent, including the original tests. One arm adds
`--related`. The control applies only the later correction to the original
production file, so no subsequent test, release or unrelated change enters
the review. Decimal uses one context line on either side of the patch. Its
unchanged receiver name is mapped back to the name at introduction. The
added and removed lines are unchanged. Git tree hashes identify the control
contents independently of the temporary commit timestamps.

Use the numbered reports and score the findings before opening `plan.json`,
which maps each number to a project, revision and flag. Check that the run
is complete. Inspect `coverage.context` for actual retrieval. An empty
selection yields another sample of the same input. Even a nonempty selection
does not by itself establish that context caused a difference. Other findings
require independent verification on both sides. A repaired case is a negative
control only for its own scenario.

## Limits

Convenience sample drawn from projects with inspectable history, runnable
probes and a small backportable correction. These public changes may be in
model training data. Three projects use Python. Several examples can be solved
within the diff. The earlier Click change already contains a test adjustment
that mentions the abort, and the control retains it. The Decimal correction
includes an explanatory source comment. Both are visible to the model.
Keep this set separate from synthetic controls and private history. Once used
to adjust the engine, it becomes a development set. Use new projects for a
fresh estimate.
