# First exposure to six more projects · 2026-12-27

**The first review found four of six reproduced failures, twice.** The
verifier supported two targets and requested tests for the other two. We
reproduced both pending failures independently. Neither the six matched
controls nor the six upstream repairs received a repeat of the target claim.

Only one of the six introductions received different evidence from the
[previous build](field.md). The four hits measure this build on selected
incidents. They do not establish a general gain from proactive context.

## Results

The [manifest](horizon.json) pins both upstream commits, the target and the
control edit. The [per-review counts](horizon-results.csv) include tree IDs
and distinguish pending claims from technical failures. We scored the same
mechanism and observable outcome on an equivalent input, once per project.
A finding about another defect in the same code earns no credit.

| Project and revisions | Observed failure | First review and repeat | Final target verdict |
| --- | --- | --- | --- |
| GJSON [change](https://github.com/tidwall/gjson/commit/256887a8aad21f227053cbd1136842ac9e93d5c8) · [fix](https://github.com/tidwall/gjson/commit/e8d1a9ab933a07aef3fa4a68f5b5218ec81b1c94) | A batch of four paths loses a nested key | Miss twice | No candidate |
| REXML [change](https://github.com/ruby/rexml/commit/61b73c1bf8dc64d97fba7f0a8c503c24b11313f5) · [fix](https://github.com/ruby/rexml/commit/9e7dd4cd4edbc504e2f5388e0c5304f9af8eb443) | An XPath wildcard prefix reaches `nil.empty?` | Miss twice | No candidate |
| Chart.js [change](https://github.com/chartjs/Chart.js/commit/8fd7ef2901f202942bf023047a70d2643012b683) · [fix](https://github.com/chartjs/Chart.js/commit/bbbfa4ac4b2851b52d0c4680cb03f37a71db771e) | A numeric zero disappears from a doughnut tooltip | Hit twice | Needs test |
| gpxpy [change](https://github.com/tkrajina/gpxpy/commit/81cb1eb0c3f50b0fd771ef12f0276fd92b3885a6) · [fix](https://github.com/tkrajina/gpxpy/commit/f7ca1037a194f755359c3c6a899159d2da3c96f3) | A segment touching the equator loses its bounds | Hit twice | Supported |
| gl-matrix [change](https://github.com/toji/gl-matrix/commit/9ef6c8f5c4b363ad58aebc15a9fdba6aec1c15f4) · [fix](https://github.com/toji/gl-matrix/commit/b94d59231968e96da41f8015ed70ecc0af849fc4) | A rotation under unequal scaling returns a non-unit quaternion | Hit twice | Supported after lookup |
| stats [change](https://github.com/montanaflynn/stats/commit/e317bbbdc7032f72b2326ade703eff9ff6953b7c) · [fix](https://github.com/montanaflynn/stats/commit/0a6b229e617885819a15f09ae8029c9627a3fc89) | Interpolation over finite observations returns positive infinity | Hit twice | Needs test |

The full gpxpy introduction exceeded the 256,000-byte patch limit. We kept
`test.py` at its parent version on **both** sides of that pair, retaining all
production edits. The search could still read the old test file. The
upstream fix was reviewed in full. This pair measures a reduced diff.

## What the context search missed

**GJSON.** Only a README excerpt accompanied the patch. The changed guard
compares the total path length with a local key. Its hunk omits both the
four-path dispatch threshold and the recursive update to the consumed
prefix length. Adding the committed `gjson.go` with `--context` produced a
correct diagnosis. The next useful evidence is the enclosing routine's
entry conditions and the arguments passed into recursive calls.

**REXML.** The first input contained no automatic excerpts. A different
file, `lib/rexml/parsers/xpathparser.rb`, explicitly emits a nil prefix for
`*:name` at line 288. With this file attached the reviewer found the element
and attribute failures. The consumer reads the prefix from a stack. The
producer and consumer share a token convention across files. The explicit
GJSON and REXML controls did not repeat either target.

**Chart.js.** The new context contained two other implementations of
`getLabelAndValue` and three excerpts about chart state. It displaced
tooltip tests, types and other earlier matches. Both new first passes caught
the lost zero, compared with one of two using the old input. Both old
passes also reported that `formattedValue` became a number. Neither new pass
reported that. Executing the actual controller, item builder and callback
confirmed the type change on the introduction and its matched control.
More evidence about a shared field can cost evidence about a consumer.

**Two avoidable gaps at verification.** The Chart.js verifier asked for
`createTooltipItem`. That name was absent from the supplied code and the
request gave no visible file, so lookup did not run. The builder is in
`src/plugins/plugin.tooltip.js` at line 118. For stats, lookup ran for
`Mean` but returned no definition. Both the README and generated reference
contain matching signatures in addition to the implementation in
`mean.go`. The resolver rejects ties. A useful next experiment would trace
a value through its producer and consumer, and prefer executable definitions
over documentation when resolving an explicit request.

## Independent observations

Each target was exercised on the introduction's parent, the introduction,
the matched control, the repair's parent and the repair. The failure occurred
on the introduction and the repair's parent. We used small direct calls to
the historical code, without running entire upstream test suites.

| Project | Probe | Successful result | Failing result |
| --- | --- | --- | --- |
| GJSON | Query `{"c":1,"d":2,"e":3,"a":{"b":7}}` for `a.b`, `c`, `d`, `e` with GetMany. Check Get separately. | First result 7 | First result missing, Get still returns 7 |
| REXML | Match `//*:item` against `<r xmlns:p="urn:demo"><p:item/></r>` | `p:item` | `NoMethodError` on nil |
| Chart.js | Parse a doughnut dataset with labels [0, 1] and values [5, 10]. Read the first label and run the historical tooltip callback. | `0: 5` | `: 5` |
| gpxpy | Get segment bounds for (0, 2) and (1, 3) | (0, 1, 2, 3) | None |
| gl-matrix | Build a 90° Z rotation, zero translation and scales [0.5, 1.5, 1]. Extract the quaternion. | Norm 1 | Norm 1.37437 |
| stats | For M = MaxFloat64, take percentile 25 of [−M, M, M] | 0 | +Inf with no error |

The Chart.js callback was checked on the original pair by exposing the
unmodified private item builder in a temporary module. On the much later
repair pair we checked the controller label directly, from empty string to
`"0"`. We did not render a browser chart. The old gl-matrix implementation
happened to work for the selected scales. Its general support for scaled
matrices was incomplete. For stats we also ran the model's two-point
example [−1e308, 1e308] at percentile 25. The parent returned 0, the
introduction +Inf and the control −5e307 under the new interpolation rule.

## Verification and other findings

The 18 reviews returned 14 complete reports and four with pending tests.
There were no technical errors, search limits or file exclusions on the
prepared inputs. Of 34 initial findings, 26 were supported by the model,
seven were left pending and one was refuted. The gpxpy pair alone accounted
for 24 proposals. Counts of findings would overweight that one project.

Three follow-up calls covered four claims. Paired calls reused the same
candidates without the retrieved excerpts. The additional evidence changed
both gl-matrix introduction claims from pending to supported. Its control
claim was supported either way. On the GJSON repair the evidence refuted
the exact proposed example, which used two paths and bypassed GetMany's
optimized branch. With four paths, a nested prefix collision did return the
wrong field. This neighboring issue is distinct from the original target.

Three controls had other remarks. A matched control corrects one failure
and cannot serve as a clean negative for estimating precision.

- With zero scale on one axis, gl-matrix produced NaNs even on the control.
  The expected behavior for a singular transformation is less certain.
- On the stats control, [1, 1, +Inf] and [+Inf, +Inf] at percentile 50
  returned NaN. At percentile 28, eight zeros followed by eighteen values
  of 1e16 returned about 6.66 instead of zero. The first two cases involve
  a domain assumption about infinite observations.
- On both gpxpy variants, stationary time fell from 60 seconds to zero,
  a subsecond interval after movement caused division by zero and a final
  zero-length leg broke elevation interpolation. With lxml 6.2.1, a Unicode
  GPX document carrying an encoding declaration failed to parse. Other
  observed changes included nearest-location results, tuple arity, partially
  timed tracks, missing speeds, NaN conversion and absent coordinates.
  Package metadata still advertised unsupported versions. We did not
  independently adjudicate every compatibility requirement.

## Reproduction

The release SHA-256 was
`cbd82e7f58d33a064b93f3cd013d7d790732d8b0080a22b39e54dc86a2064381`.
The engine and instructions were frozen before selection. Each review used
the historical Git subject, Codex CLI 0.180.0, `gpt-6.3-astra` and
`--related --verify --json`. Model training exposure is unknown. The cases
were chosen for reproducibility and domain variety. The project names were
absent from earlier scored campaigns. Selection and scoring were manual.

With bare repositories in `target/horizon/<repository name>`, reconstruct
the inputs offline using the first command. The second uses the frozen
binary, writes private prompts and responses to a new directory, and can
consume up to 72 calls on the signed-in account.

```sh
python3.13 -B evals/field.py --manifest evals/horizon.json --cache target/horizon
python3.13 -B evals/field.py --manifest evals/horizon.json --cache target/horizon \
  --binary target/horizon/frozen --run evals/private/horizon-01
```

The main run used 32 calls, including eight audits, three lookups with
evidence and three paired checks without it. Offline replay reproduced all
32 requests byte for byte and matched the reports after ignoring synthetic
commit timestamps. All six introductions received a separate first-pass
repeat. Four additional first passes compared Chart.js inputs, two with
the old change, one with the old control and one with the new control.
Four more attached explicit files to the two misses and their controls.
The total was 46 calls. We kept these diagnostics separate from the primary
run. The baseline was the frozen [field campaign](field.md) release.
Only the Chart.js change, control and repair and the gpxpy repair differed
between the 18 captured first requests from each build.

Probe runtimes were Go 1.21.6, Ruby 2.6.10, Python 3.13.18 and Bun 1.4.4.
GJSON used tidwall/match at `173748da739a410c5b0b813b956f89ff94730b4c`.
Chart.js used @kurkle/color 0.1.9 on the original pair and 0.6.6 on the
repair pair.
