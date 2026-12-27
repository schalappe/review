# First-pass detection · 2026-12-27

The candidate found the JTS end-segment regression twice in two attempts.
The previous reviewer found it once in two attempts. Both versions found the
same four distinct targets out of seven. The extra JTS hit is encouraging,
but this experiment cannot establish a general improvement in recall.

## What changed

The [first pass](../src/prompt.md) now checks each preserved promise for a
counterexample, including cases outside the stated feature. It considers
both ends of a range, successive operations on reused state, default inputs
removed from tests, and whether consumers can represent new values. The
instructions ask for an independent check of each promise even after another
defect is found. They still require a concrete trigger, causation and impact.

Only the review instructions changed. They grew by 318 bytes within the
existing request limit. Retrieval, severity rules, the public report and
the optional verifier stayed the same. No extra inference call was added.

## Paired observations

We selected the four previously missed targets and one previously detected
target from each remaining project. We planned a repeat on JTS because it
had varied in the [citation replay](bounds.md). Both versions reviewed the
change and matched control independently. A hit requires the targeted
mechanism and consequence on a compatible input. A related symptom alone
does not qualify.

| Manifest row and target | Previous | Candidate |
| --- | ---: | ---: |
| xarray 3 · Stale data on a fresh open after replacement | 0/1 | 0/1 |
| xarray 4 · Whole days in nanoseconds exceed netCDF3 storage | 0/1 | 0/1 |
| Vega-Lite 9 · Missing invalid-value fallback | 0/1 | 0/1 |
| Rodio 11 · Stereo source queued mid-frame never starts | 1/1 | 1/1 |
| JTS 17 · Final segment removed from an open line | 1/2 | 2/2 |
| jq 21 · Joining an empty array returns null | 1/1 | 1/1 |
| OpenTelemetry Go 27 · Integer sum loses precision above 2^53 | 1/1 | 1/1 |

The previous version emitted 12 findings on changes and 14 on controls.
The candidate emitted 16 on each side. Each count includes the repeat.
On Vega-Lite 9 both versions objected to the repaired guard. An existing
test does break, but the assertion that the fallback is unwanted conflicts
with the documented policy. The declaration in `src/mark.ts` was absent
from both inputs. The [original investigation](six.md) found that attaching
it alone did not reliably resolve the conflict.

## Checking additional claims

We ran focused local probes after scoring. The model never received probe
results. A matched control fixes a particular input and may have other issues.

- **JTS 17.** Both new examples simplified four vertices to three only on
  the change. Starting with (0,0) and (10,0), the remaining points were
  (20,−0.01) and (20,0) at tolerance 0.1, or (20,−0.1) and (30,0) at
  tolerance 1. The previous reviewer's example also reproduced. On a
  control the candidate raised a separate concern about reusing a simplifier
  after mutating a ring into an open line. The first segment disappeared on
  both the change and control, while the parent retained it. Whether callers
  may mutate that input remains unresolved.
- **xarray 4.** The candidate reported that even [0,1] seconds failed to
  serialize with the SciPy netCDF3 backend. The change failed converting
  the fill attribute. The original one-day case failed converting the data.
  Both inputs succeeded on the parent and control. We kept the original
  target as a miss.
- **xarray 3.** A separate candidate finding on the control involved
  reacquiring through a closed file manager. With two managers, closing
  one, replacing the path and reusing that manager returned old bytes on
  the change and control. A fresh manager returned new bytes on the
  control. We used the file manager with a binary file opener. The change
  notes explicitly describe delayed visibility, so expected behavior also
  needs clarification.
- **OpenTelemetry Go 27.** The candidate reported a zero sum during first
  insertion on the control. We recorded only 42 once per series on 80,000
  fresh series while collecting cumulative sums. Zero appeared in one of
  three runs on the change and none of three on the parent. After three
  control runs without a zero, four of 50 further control runs exposed it.
  Scheduling affects the result. This issue is distinct from integer
  precision loss.

Other findings were not exhaustively adjudicated. The volume increase
cannot be interpreted as either a precision gain or a false alarm rate.

## Controlled callers

The candidate found the expected consequence in all four dependent
[fixtures](domains.py). It made no matching claim about the specified output
on any independent fixture. One independent fixture received a different
warning. An all-zero scan becomes an empty list after filtering. We reproduced
the change from a division error to zero. The fixture establishes no product
requirement for that input. These controls are candidate-only checks.

## Reproduction

We used 40 live calls with `gpt-6.3-astra`, `--related --json` and no
`--verify`. The two builds used the same compiler and dependencies.

| Build | Release SHA-256 |
| --- | --- |
| Previous | `7dc1beedd9d36af2ee4f18c9f68d0c4e52b0ca75299f3662e4050e95245f8cdf` |
| Candidate | `74cc565e509436d4e90e9932689dafb191cfba78843c54d9647ffdf1652a54c2` |

For each selected [manifest](six.json) row, use [prepare](six.py) on the
cached repository and pass each side to [review](oss.py) with related
context enabled and audit disabled. Use the original commit subject as
intent. We checked base and tree identities against the original plan,
matched coverage across builds and observed no technical errors or search
limits. For the other eight calls use [the controlled fixtures](domains.py)
with their standard intent and related context enabled. The original
campaign runner remains pinned to its own binary.

The sample is small, selected after inspecting known misses and scored
manually with build identities available. Repeating one case does not add
an independent project. The next comparison needs previously unseen changes,
including clean changes, before drawing conclusions about generalization.
