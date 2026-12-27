# Value flow and evidence selection · 2026-12-27

On the six [previously reproduced failures](horizon.md), the first review
found all six targets, up from four. Verification supported five, up from
two. GJSON still needs a test. None of the six matched controls repeated
its target. These cases informed the implementation, so this measures
recovery on known failures. It does not estimate accuracy on new projects.

## Scoring

We reused the [pinned revisions, intent and control edits](horizon.json).
Each project earns at most one hit for the original mechanism and observable
failure. The verdict applies to that finding alone. Other pending findings
can make a report incomplete. The previous campaign exercised the triggers
directly. This replay reused that ground truth and did not rerun upstream
code.

| Target | Previous first review | Current first review | Previous verdict | Current verdict |
| --- | --- | --- | --- | --- |
| GJSON loses a nested key in a four-path batch | Miss | Hit | No candidate | Needs test |
| REXML dereferences a nil wildcard prefix on an element | Miss | Hit | No candidate | Supported |
| Chart.js drops a numeric zero label | Hit | Hit | Needs test | Supported |
| gpxpy discards bounds touching the equator | Hit | Hit | Supported | Supported |
| gl-matrix mishandles unequal positive scales | Hit | Hit | Supported | Supported |
| stats overflows between finite values of opposite signs | Hit | Hit | Needs test | Supported |

A separate first review repeated the GJSON, REXML and Chart.js hits.
The gpxpy pair retains the earlier reduced diff. Both trees keep
`test.py` at its parent version to fit the patch limit.

There were 15 other first-pass findings on controls, 11 on gpxpy alone.
The controls remove one failure each. For example, the stats control still
accepts infinite inputs and the gl-matrix control still permits zero scale.
We did not adjudicate every other finding or infer a false-positive rate.

## Evidence behind the results

- **GJSON.** The first input now includes the dispatch threshold and
  recursive prefix offset in `gjson.go`. Both reviews identified the
  incorrect length comparison. The verifier could not see enough of the
  no-match path to rule out a successful fallback. The earlier direct
  reproduction remains independent of that judgment.
- **REXML.** The first input includes the token producer in
  `lib/rexml/parsers/xpathparser.rb` at line 282. It shows how a missing
  prefix reaches the consumer. Both reviews also caught the attribute case.
- **Chart.js.** The six excerpts include the item builder at
  `src/plugins/plugin.tooltip.js:118`, the assertion around
  `test/specs/plugin.tooltip.tests.js:876` and another controller.
  Both passes recovered a second issue involving numeric `formattedValue`.
  It remains on the zero-label control, as observed in the earlier probe.
  On the introduction the verifier requested a test for this second issue
  because the assertion might apply to a different chart type.
- **stats.** The first request stayed identical. Lookup supplied `mean.go`
  despite competing signatures in documentation. The model can also vary
  between runs, so these comparisons do not isolate causality.

## Checks and limits

We compared 96 first requests offline against the previous engine.
Ten of 18 [horizon](horizon.md) requests changed. The new gpxpy excerpts
describe real XML recursion unrelated to the bounds target, illustrating
the cost of selecting context for a large patch. One of 18 [field](field.md)
requests changed, the itertools repair, where an implementation displaced
a second state-sharing method. All 60 [earlier paired requests](six.md)
were identical. No existing first excerpt or selected documented contract
was lost. No request exceeded six excerpts, 18 lines or 3,200 bytes per
excerpt, or 256,000 bytes overall. These checks cover inputs only. We did
not rescore earlier projects or upstream repairs with a live model.

The 12 live reviews used Codex CLI 0.180.0, `gpt-6.3-astra` and
`--related --verify --json`. They used 12 first calls, ten audits and
seven follow-ups. Three first-pass repeats brought the total to 32 calls.
No stage or call allowance was added to the CLI.

The live build had SHA-256
`f55aadcdebb08c2395f22d67ee351c9103a605c2c12a723582a8fac0472fb7ff`.
After filtering spurious recursion and comment matches from earlier
projects, the final release had SHA-256
`509ec29f0a1ed96a32f4b7ed760a3fb7771fa4ee65c6b8b1926f40300d26f7a8`.
Offline replay with recorded responses matched all 29 primary prompts and
schemas byte for byte and reproduced every report apart from synthetic
head commit IDs. The three repeat inputs also matched the final build.
