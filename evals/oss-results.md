# Open-source review results · 2026-12-27

**Keep automatic context optional.** This pilot found no reproducible gain
from adding it. The data also do not establish that it hurts or that the
two modes are equivalent. The first run's only disagreement did not repeat
consistently. No engine settings or instructions were changed.

## Design

See the [corpus, upstream commits and scoring rules](oss.md). We compared
the same release binary and model with and without `--related`. The inputs
were 21 changed files across six original commits, plus six controls that
differ only by the production repair. Each case was checked at five states
by executing its probe. All 30 observations matched. The probes are independent
reproductions, not full project test suites.

The initial campaign returned 24 complete reviews with no exclusions. We
read the numbered findings separately from the arm mapping. A hit requires
the selected scenario, counted once even if multiple findings describe it.
A control is checked for recurrence of that specific failure. Other alerts
are evaluated separately. The table gives the initial results and local
report numbers in the order original / control.

| Project | Diff only | With related files | Extra files on original | Target on either control |
| --- | --- | --- | ---: | --- |
| [NetworkX](https://github.com/networkx/networkx/commit/772c8dcf1f615e239511277ee90241f3396c7648) | Hit 21 / 15 | Hit 10 / 22 | 0 | No |
| [Click](https://github.com/pallets/click/commit/93c6966eb3a575c2b600434d1cc9f4b3aee505ac) | Hit 17 / 13 | Hit 1 / 19 | 6 | No |
| [D3 Array](https://github.com/d3/d3-array/commit/57225fc08cdcc6c53b0eca5a37774d95241b326f) | Hit 20 / 5 | Hit 14 / 7 | 4 | No |
| [Ruby CSV](https://github.com/ruby/csv/commit/8b94ac0f5fa859003c0f0113a20fa5accd09f974) | Hit 11 / 8 | Hit 4 / 0 | 6 | No |
| [Humanize](https://github.com/python-humanize/humanize/commit/11e62eeedb8990298c3612af82376dc2344d24f8) | Hit 9 / 2 | Hit 6 / 18 | 6 | No |
| [Decimal](https://github.com/shopspring/decimal/commit/3090cc487febd78d6016c2859c66308328a40e99) | Hit 23 / 16 | Miss 12 / 3 | 2 | No |

The original run yielded 6/6 and 5/6 hits. Excluding the lower-impact
formatting case gives 5/5 and 4/5. These are counts on selected incidents,
not estimates of general recall. NetworkX received the same input in both
modes. Ruby CSV report 4 describes a lost-buffer variant and also identifies
the replay of consumed records after switching from shift to iteration.
Both stem from using two scanners. A file-based check separately confirmed
that iteration lost the remaining rows before the repair.

## Repeating the disagreement

We selected Decimal after seeing the results, so these eight additional
reviews are exploratory. Each mode ran four more times. The expected digit
counts for 999999999999999 and 1000000000000000 are 15 and 16. The original
change returned 15 for both. The parent and repaired control returned 15 and
16. The initial diff-only report gave the exact second input and wrong
result. The initial contextual report claimed 16 for the first input, which
did not reproduce on this Go build.

One of four fresh samples in each mode identified the pair whose counts
collide. These reports located the failure without specifying which count
was wrong. The other three in each mode claimed that the smaller input
alone gained a digit. None of the eight explicitly reproduced the first
run's precise explanation of undercounting. Five samples per mode on one
incident are not five independent projects. The paired examples are recorded
separately from the initial score.

## Why the other alerts matter

Each mode returned 16 findings on the originals and 14 on the controls.
The totals include recurring observations across the two modes. They do
not establish precision. Ruby CSV alone accounts for 19 of the 28 control
findings. Independent checks of a few non-target claims found real issues.

- D3 still threw on the inclusive maximum of [0, 10] with ten thresholds
  and a single observation of 10. The upstream project shipped a [separate
  repair](https://github.com/d3/d3-array/commit/68fb5886222681ddcb4723a677524ad4474eb57a).
  The fractional-boundary target was independently confirmed at 0.3, which
  moved from the interval starting at 0.3 to the one starting at 0.2.
- Ruby CSV still parsed two pipe-separated records as one row. The scanner
  fix for mixed iteration does not repair custom separators.
- Humanize still rendered 1.0 as `1.0 Byte` after the fractional-byte fix.
  This singular branch differs from the selected plural and GNU cases.

The remaining diagnoses have not all been adjudicated. Do not treat residual
alerts as automatic false positives or a clean target as permission to merge.

## What to test next

Inspect evidence quality before increasing the retrieval budget. Humanize
received six translation catalogs. Click received six documentation files.
Decimal received a different internal decimal type and a float constructor
test. These selections did not directly exercise the affected operations.
D3 did retrieve the tick generator. Prefer a new set of projects with
independently verified cross-file dependencies and known-safe changes to test
whether ranking by actual use and removing near duplicates helps.

## Reproduction details

- Model `gpt-6.3-astra`, macOS arm64, Python 3.13.18, Node.js 26.13.1,
  Ruby 2.6.10 and Go 1.21.6. No historical project review labels were used.
- Binary SHA-256 `f70f73904efdc28ce9c001b7e9d5cb44767456fac53c4c0fb99faaa3b4354015`.
- The local, Git-ignored output directories are `evals/private/oss-01` and
  `evals/private/oss-repeat-01`. Each has a plan, raw reports and a manual
  mapping from zero-based report number to one-based matching finding number.
  In the repeat mapping, entries 5 and 6 denote the two collision examples.
- Public histories may have been seen during model training. Selected
  regressions from six small changes cannot certify domain independence.
