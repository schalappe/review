# Six-project campaign · 2026-12-27

## Results

The reviewer surfaced the targeted failure in **23 of 26 scorable pairs**.
Fifteen diagnoses were supported by the static verifier. Eight required a
test and three targets went undetected. The matched controls produced no
supported claim that the specific repaired failure persisted. One unresolved
claim disputed the correct behavior on Vega-Lite row 9. Thirteen controls
still had at least one supported or pending finding of some kind. Treating
all thirteen as false alarms would confound other defects with the target.

| Project | Supported | Needs a test | Missed | Technical failure | Excluded |
| --- | ---: | ---: | ---: | ---: | ---: |
| xarray | 3 | 0 | 2 | 0 | 0 |
| Vega-Lite | 1 | 1 | 1 | 2 | 0 |
| Rodio | 2 | 3 | 0 | 0 | 0 |
| JTS | 2 | 1 | 0 | 1 | 1 |
| jq | 3 | 2 | 0 | 0 | 0 |
| OpenTelemetry Go | 4 | 1 | 0 | 0 | 0 |
| **Total** | **15** | **8** | **3** | **3** | **1** |

See the [case-level scores and upstream commits](six-results.csv).
A report's overall status can be incomplete because of a different finding.
The denominator requires an observable target and technically usable reports
on both sides. Row 19 lacked an observable failure. Rows 6, 8 and 17 failed
technically. The other 26 include incomplete repairs and defects in new
features. This fraction measures discovery of known scenarios on this set.
It is not a general recall estimate for regressions in deployed software.

### Technical failures and separate replays

- **Vega-Lite 6 and 8.** Git searches of the full trees reached the manual
  time budget before model invocation. Stopping Git can yield an invalid
  record diagnostic. Excluding the unchanged compiled examples from all
  trees preserved the reviewed patches. Both replays surfaced the target
  as pending, and neither control repeated it. In row 8 a full local
  compilation produced an extent transform with an array as the field
  instead of a regression transform. The repaired tree restored regression.
  Investigate filtering oversized generated blobs before the text search.
  Filtering candidate excerpts after Git returns cannot bound this cost.
- **JTS 17.** Both first passes and both repeats reached verification. All
  four second passes failed the exact citation check on a line containing
  spaces and tabs. The original reviewer did report the end-segment failure
  on the first attempt. The invalid responses were not preserved, so the
  whitespace explanation remains a hypothesis. Test exact-line copying with
  mixed indentation before changing validation.

The original 60 jobs produced 54 technically usable reports, two citation
failures and four interrupted searches. The runner correctly returned a
nonzero exit code. The run used 97 model calls plus 18 across five additional
paired checks, 115 in total. The replays are kept out of the primary scores.

## Design

The [manifest](six.json) pins five upstream changes and five production fixes
per project, selected before the first review. The previous campaign used
different repositories. No reviewer code, prompt or model setting was tuned
during the run. This is a convenience sample of public history. Small
backportable fixes, recognizable symptoms and projects with available
toolchains are overrepresented. Prior model exposure is possible.

The frozen executable was the release build from the previous experiment,
SHA-256 `635672027420133c19c6d11b2e59ae02ef30ee9700c4b3290218a6145faad1e1`.
The manifest SHA-256 was
`235d86ae1b15a423bf688a779b0a60b9aba27a8738f77d257898054906618128`.
All jobs used `gpt-6.3-astra`, `--related --verify --json`, and the subject
of the original change as intent. The model received neither the target
description nor the results of the probes. Scheduling used a seeded shuffle.
Manual scoring was unblinded. The initial reviewer and verifier are separate
sessions of the same model.

Each pair compares two candidate trees against the first parent. One contains
the historical change. The other adds only the production fix, using the
context width in the manifest. No future regression test was imported.
Rodio's inline dithering test was omitted from the backport. The jq suffix
repair uses one unique removed line without context. In Vega-Lite both trees
take only `src/` and `test/` changes from the original commit. One full diff
including compiled examples exceeded 66 MB. Unchanged files were still
searchable in the first run.

The [runner](six.py) checks ancestry, paths, binary identity, coverage, report
status and exit codes. It does not execute upstream applications. Runtime
observations below came from separate local probes of archived revisions on
macOS with network disabled and writes restricted to disposable directories.
We inspected the changes before execution. These were targeted checks, not
upstream test suites. We recorded behavior even when it contradicted our
choice of history. An upstream fix alone cannot establish when a defect began.

## Reproduction

From the repository root, `python3.13 -B evals/six.py --fetch` prepares all
pairs without model calls. The six bare clones are cached in `target/six`.
Without `--fetch` preparation works offline with the populated cache.
Use the archived executable at `target/six/frozen` or specify an identical
copy via `--binary`. Rebuilding with another toolchain may change the hash.

```sh
python3.13 -B evals/six.py --run evals/private/new-six
python3.13 -B evals/six.py --pair 6 --omit-compiled --run evals/private/new-six-tooltip
```

The first command launches 60 reviews with five workers, up to 120 model
calls. The second runs a separate two-review sensitivity check at a cost of
up to four calls. Each directory must be new. A model call can last ten
minutes. This campaign used a 1,280-second timeout. The shared harness now
allows 1,920 seconds for each invocation with both flags. The frozen
binary has no dedicated Git search deadline. For stalled searches we applied
a ten-minute manual cutoff during this campaign. The second command removes
`examples/compiled` from all three trees and verifies both eight-line-context
diffs byte for byte. Commit IDs of reconstructed trees vary. Compare tree
IDs, inputs and model settings in the resulting plan.

## Scoring

A hit requires the target mechanism and a compatible input and consequence.
Related concerns, shared filenames and different failure modes do not count.
The tables distinguish a supported diagnosis, an unresolved diagnosis
(`needs_test`), a miss, and an unusable report. An outstanding test is
evidence of discovery and cannot be treated as a confirmed finding.
A technically failed verifier retains initial findings. Those reports are
excluded from the verified denominator. A corrected control is negative only
for its own target. A later fix can introduce other problems or invalidate an
old test. We did not measure the precision of every extra finding.

## Independent observations

The numbers are one-based manifest rows. The last column gives the observed
outcome on the candidate and the matched control. Inputs are small equivalent
examples unless noted. Cases involving new behavior or an already faulty
parent are identified explicitly.

| Row | Input | Historical outcome → corrected outcome |
| ---: | --- | --- |
| 1 | xarray descending sort on [1,2,3] then [3,NaN,1] | Primary order [3,1,2] → [3,2,1] |
| 2 | Lazy length-three array indexed by [-4::-1] | [2,1,0] → empty. Parent raised IndexError, so this is a switch to silent corruption. |
| 3 | Replace an open HDF5 file containing 1 with another containing 2 | Old and new readers see (1,1) → (1,2) |
| 4 | Write one day in nanoseconds using the SciPy netCDF3 classic engine | 32-bit conversion refused → round trip succeeds |
| 5 | Subtract matching grouped means with a scalar coordinate | Right operand's scalar becomes a vector → stays scalar |
| 6 | Vega-Lite reactive tooltip with nominal color field cat | Expression reads datum.cat → datum.datum.cat |
| 7 | Normalized guide with explicit .3f and configured .0% | .0% → .3f |
| 8 | Regression transform with extent [0,1] | Newly added extent predicate accepts it → rejects it. The compiler tests extent before regression. |
| 9 | Non-path point with invalid set to null, continuous axis without zero | Bare field reference → guarded fallback to zero |
| 10 | Nominal legend with custom numeric formatting enabled | New numeric formatter applied to categories → no numeric formatter |
| 11 | Rodio stereo mixer, add second source after one sample | Next samples [0,0,0] → [0,1,1] |
| 12 | 8 kHz stereo WAV containing 8,000 frames | Two seconds → one second |
| 13 | Filtered stereo iterator converted to four channels, size hint after one sample | Debug subtraction panic → lower bound zero. Parent also gave a loose bound. |
| 14 | New high-pass dither API on 100,000 interleaved silent samples | Left/right cross-product divided by left energy about −0.50 → −0.005 in one random draw |
| 15 | New position API, three samples at 3 Hz then switch to 6 Hz | At transition 0.5 s → 1 s. A separate 4-to-8 Hz probe still gave 1 s instead of 1.125 s after five samples on the control. |
| 16 | JTS default reader, POINT M (1 2 3) | Measure NaN → 3 |
| 17 | Simplify open line (56 −70, 97 −19, 127 −49, 127 −50) at tolerance −1 | Three vertices → four |
| 18 | Compare segments (0 0,10 10) and (1 3,4 7), then translate both up 100 | Comparison signs (+,−) → (+,+) |
| 19 | Relate line (1 1,2 2) to an empty polygon | FF1FF0FF2 in all three trees. Excluded because the targeted failure was absent. |
| 20 | Simplify lines (9 1,10 −1,11 1) and (0 0,10 2,20 0) at tolerance 2 | Both flatten in 200/200 trials → 0/200. Parent also flattened both. The new jump check left the stated repair incomplete. Input came from the report. |
| 21 | jq join on [] | null → empty string. Executed each historical filter definition in jq 1.8.2, not the historical C compiler. |
| 22 | Multiply abc by 0.5 | null → abc |
| 23 | Trim an empty suffix from abc | Empty → abc |
| 24 | Convert the empty string to a number without decNumber | 0 → rejected |
| 25 | Negate literal decimal zero with decNumber | 0 → −0 |
| 26 | OpenTelemetry error whose Error method adds an event on its span | RecordError blocked past one second → returns |
| 27 | Collect a cumulative integer sum of 9007199254740993 | 9007199254740992 → 9007199254740993 |
| 28 | Fail an export with duration enabled and exported count disabled | Missing error.type → upstream attribute check passes |
| 29 | Record only 42 across 30,000 new series while collecting cumulatively | Observed 0 → only 42 in the run. This race is timing-dependent. Delta collection did not reproduce it. |
| 30 | Compare the initial gzip body and the new GetBody replay of the same request | Raw replay → identical gzip bytes. The parent lacked GetBody. No live redirect was needed. |

The tests exercise different layers. The Vega-Lite probes call compiler helpers,
not a browser renderer. JTS ran with Java 25. The xarray probes used Python 3.12
with NumPy 2.2.6 and pandas 2.3.3 except for the older groupby snapshot, which
needed Python 3.11, NumPy 1.26.4 and pandas 1.5.3. Rodio ran without audio
hardware. jq rows 22–25 were built locally with Clang. OpenTelemetry used Go
1.26.10, including the later duration assertion for row 28, outside the review.

## What the controls exposed

A green control for the target input is a narrow result. We kept both the
change's own tests and the warnings on the control. Three examples illustrate
why a raw count of warnings would be misleading.

- **Vega-Lite 9.** The product contract says that an invalid value with
  `invalid: null` should be interpreted as zero. The first patch instead
  added a test expecting no fallback, passing null for the channel and field.
  Applying the production repair alone makes that old test throw. We
  reproduced both the repaired behavior on a valid input and the actual
  test failure. The control warning about a failing test is valid. Its claim
  that the fallback is unwanted conflicts with the documented behavior.
- **Rodio 15.** The control fixed one rate transition and still miscounted
  another. The warning on the control described a different boundary. A
  similar headline does not establish a false positive.
- **JTS 20.** The change introduced a check intended to prevent components
  from jumping across one another. It sampled a vertex no longer present
  after simplification. The example supplied by the review reproduced this
  omission. Counting this as a newly introduced regression would be wrong.

## Evidence selected after seeing the misses

We tried two original pairs again with a single additional `--context` path
on both sides. These are exploratory runs chosen with knowledge of the
answers. They do not replace any primary result.

- **xarray 4.** Automatic retrieval returned six excerpts, none from
  `xarray/backends/netcdf3.py`. Attaching that file surfaced a supported
  failure in the same serialization path. Its trigger was different.
  Serializing [0,1,2] seconds failed on conversion of the fill attribute.
  The original whole-day input failed on conversion of the data itself.
  We ran both inputs and checked the different failing call sites. Both
  worked in the parent and control.
- **Vega-Lite 9.** Adding `src/mark.ts` supplied the documented invalid-value
  policy. The original candidate still received no findings. The control
  still attracted an unresolved warning about the inversion. Supplying
  additional evidence alone did not settle the disagreement.

The samples are too small for project rankings. These results do not isolate
the causal effect of related context or verification. Model sampling can
change the result even with identical inputs.
