# Checking code against project contracts

The updated first pass found both targeted failures twice in two attempts.
The previous build missed both in both attempts. These were known development
cases selected after earlier misses. They measure progress on these examples.
Two repeats per case cannot establish general recall.

## What we compared

We kept the same [historical trees and intent](six.md) and the same model
(`gpt-6.3-astra`). The candidate labels retrieved contract evidence and
asks for a comparison of the expected outcome, old behavior, new behavior
and what the test actually checks. The optional verifier checks the claim
against the applicable rule independently. These changes were evaluated
together. The experiment cannot isolate the effect of the labels alone.

A local stand-in captured all 60 historical requests. After removing the
new `contract_hint` field, all JSON payloads matched the previous build.
Only rows 4 and 9 on each side had hints. We saw no search limits or errors.
The full 60 were prepared locally, with live reviews limited to the cases below.

## Historical changes

We ran each selected change and its matched control twice per build using
[`prepare`](six.py) and [the review runner](oss.py) with `--related --json`.
Scoring required the targeted mechanism and observable consequence.
The first pass ran on its own. We executed the probes separately.

| Manifest row and target | Previous | Candidate |
| --- | ---: | ---: |
| xarray 4, data overflows netCDF3 after a default unit change | 0/2 | 2/2 |
| Vega-Lite 9, missing fallback for invalid positions on a scale with zero disabled | 0/2 | 2/2 |

**xarray.** Both candidate reviews proposed zero and three seconds in a
nanosecond array without explicit encoding. A new round-trip test supplied
units, bypassing the changed default. The parent and corrected tree wrote
and reopened the array with the SciPy netCDF3 backend. The change tried to
store 3,000,000,000 as a signed 32-bit value and failed converting the data.
The original whole-day input also reproduced. We did not credit findings
about fill attributes, which fail in a different conversion.

**Vega-Lite.** The new test passes a constant reference and null arguments
to a helper. It never supplies an invalid field value to the scale. We
compiled a point with `invalid: null`, x equal to NaN and a linear domain
[0, 10] with `zero: false`. In a Vega 5.33.1 scene graph without a renderer,
the x coordinate was 0 on the parent, undefined on the change and 0 after
the repair. This establishes the coordinate difference. We did not test
browser rendering.

**Controls.** The candidate did not repeat either target on its repair.
It emitted 18 findings across four control reports, including repeated
claims. The previous build emitted 19. These counts are not false positive
counts. Both candidate reviews of the Vega-Lite control identified another
case. With `zero: true`, a domain of [−1, 1] and a width of 200, numeric
zero maps to x = 100. A null datum yielded an undefined coordinate on the
parent and change, then x = 0 on the control. The discrepancy is real,
but the parent already failed to yield the expected center coordinate.
We did not establish a newly introduced regression for this case or
adjudicate all other findings.

## Passing tests and conflicting requirements

Both versions flagged the conflict and stayed silent on the paired
alternative in each fixture. For each pair we checked byte-identical diffs,
ran the tests on both revisions and compared the supplied evidence between
builds. All new assertions passed on the proposed implementations.

- TypeScript changed `layer.opacity` to `layer.opacity || 1` and asserted
  that zero returns one. Only the inherited field documentation changed
  between fixtures. In one project zero hides the layer. In the other
  it requests full opacity.
- Python changed `p.period` to `max(1, p.period)` and asserted that zero
  returns one. The field comment says zero disables sampling. In one
  fixture the intent requested interval normalization. In the other a
  versioned requirement explicitly replaced the previous zero rule.

We also replayed one fixed finding per fixture pair with the candidate's
live verifier. It rejected both claims on the alternative requirements,
supported the opacity failure and requested a test for the sampling failure.
The helper returns one, but the supplied caller evidence cannot establish
whether sampling actually starts.

## Run scope

The experiment used 28 live calls. Sixteen covered historical first passes,
eight covered fixture first passes and four isolated the new verifier.
The historical scoring was manual and unblinded. We did not run a full
verified campaign or compare the previous verifier.

| Release build | SHA-256 |
| --- | --- |
| Previous | `c975c1e1e7764b777542f1c137453dfa3999f8babb2d05989af880bdffaa465b` |
| Candidate | `b9795495c8dafe2820e9eb95ed1fef477247699a11b396b93a2f71aec4fa6417` |
