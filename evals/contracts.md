# Contract retrieval in unchanged files · 2026-12-27

Both targeted historical changes now receive relevant contract evidence.
Neither historical target was detected in the fresh reviews. On two
controlled pairs the final reviewer correctly distinguished the documented
requirements. These small, deliberately selected examples measure specific
behaviors and cannot establish general recall or precision.

## Evidence delivered

We prepared both sides of all 30 [frozen pairs](six.json) using
[`prepare`](six.py), preserving the original base, trees and intent. We
captured both release builds' requests with a local Codex stand-in and
compared the payloads. Patches, review instructions and non-context evidence
stayed the same. All 60 inputs completed without a search limit. All retained
their first ordinary match. On 56 inputs the full excerpt list stayed the
same. The following differences occurred on both sides of each pair.

| Pair | New passages | What they establish |
| --- | --- | --- |
| xarray 4 | `xarray/backends/netcdf3.py` lines 45–59 and `doc/user-guide/io.rst` lines 537–553 | The backend explains the storage limit for nanosecond counts. The guide describes the default choice of units. |
| Vega-Lite 9 | `src/mark.ts` lines 108–113 and 477–485 | The field documentation says invalid values are interpreted as zero when filtering is disabled. The second passage links the input type to its parent. |

The two slots came at a cost. On xarray the new excerpts displaced the
netCDF4 backend and an internal guide. On Vega-Lite they displaced color
encoding and either offset or nonposition encoding. No excerpts changed on
xarray 3. We found no independent rule resolving freshness after replacement.
All eight existing [controlled callers](domains.py) retained their expected
context in both builds.

With three workers, median local preparation took 367 ms before and 370 ms
after, including CLI startup and the stand-in. The slowest final invocation
took 564 ms. These are observations from one machine.

## Controlled contracts

Each pair used identical patches, filenames and intent. Only the documentation
on an unchanged field differed. The intent was “Honor the documented behavior
of the input.” Both changes returned 0 before the patch and 1 after the patch
for an input of zero. We checked these values with Rust and Bun. The comments
determine which behavior the project promises.

| Change and field | Meaning of zero | Previous review | Final review |
| --- | --- | --- | --- |
| Rust, replace `p.rate` with `p.rate.max(1)` | Disable sampling | Silent | Flagged |
| Same Rust patch | Use the minimum rate of one | Silent | Silent |
| TypeScript, replace `layer.opacity` with `layer.opacity \|\| 1` | Fully transparent | Flagged | Flagged |
| Same TypeScript patch | Use full opacity | Flagged | Silent |

The previous build supplied neither declaration. For Rust the new build
included the documented field on `Probe`. For TypeScript the first attempt
included the field on `Style` and omitted the nearby `Layer extends Style`
declaration. Both reviews were silent. We then included that declaration
and replayed both inputs. With the full passage the reviewer mentioned
the field documentation on the affected side. Sampling also varies.

## Historical reviews and limits

- On xarray 4 both builds raised a related fill-attribute failure. Neither
  identified the original overflow when encoding whole days in nanoseconds.
  The candidate also cited a netCDF4 implementation detail in a file absent
  from its evidence. That claim remains unverified.
- On Vega-Lite 9 both builds were silent on the change. The final reviewer
  still objected to the repaired guard on the control. The original tests
  and public field documentation disagree, as described in the
  [campaign analysis](six.md). Retrieving both sources did not resolve it.

We used [the existing review runner](oss.py) with `--related --json`,
`gpt-6.3-astra` and no verification pass. There were 20 live calls, eight
per build and four additional calls after adding the inheritance excerpt.
Only the TypeScript pair and Vega-Lite pair changed in the last iteration.
We checked identical requests for the remaining cases. The earlier calls
for those cases are reused. The reviewer received no labels or future fixes.
Scoring was manual and unblinded. We did not adjudicate every other finding.

| Release build | SHA-256 |
| --- | --- |
| Previous | `74cc565e509436d4e90e9932689dafb191cfba78843c54d9647ffdf1652a54c2` |
| Final | `c975c1e1e7764b777542f1c137453dfa3999f8babb2d05989af880bdffaa465b` |
