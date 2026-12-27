# Context retrieval and finding verification

We evaluated two questions separately. Does the review receive useful evidence
outside the diff? Can a second, read-only review distinguish an actual change
in behavior from a plausible diagnosis contradicted by that evidence?

## Evidence sent to the reviewer

We captured the input of the previous and current release builds with
`--related` on the same six [open-source changes](oss.md). We compared
the excerpts directly, without sampling a model to judge their relevance.

- Humanize went from six translation catalogs to three excerpts, starting
  with the size formatting tests in `tests/test_filesize.py`.
- Decimal now starts with the test calling `d.NumDigits()` in
  `decimal_test.go`. Neither previous excerpt covered that call.
- Click now includes terminal prompt code and tests. D3 Array still includes
  the tick generator.
- NetworkX went from no excerpts to six, including unrelated graph algorithms.
  Ruby CSV also retains some tangential matches. More excerpts alone do not
  establish better retrieval.

Ranking uses names and local co-occurrence as clues to dependencies. It cannot
establish a call graph. These observations measure changes in the evidence,
not a causal improvement in review accuracy.

## Verification in isolation

For each of the four [controlled pairs](README.md#cross-project-controls), we
replayed a fixed first-pass finding on both projects. The patch and finding
were identical within each pair. The unchanged caller or schema determined
whether the failure was reachable. We ran the fixtures separately to establish
expected behavior. The eight second passes used a live model.

| Caller or schema | Supported | Needs a test | Refuted |
| --- | ---: | ---: | ---: |
| Allows the regression | 4 | 0 | 0 |
| Prevents the regression | 0 | 0 | 4 |

This tests the second pass with a supplied diagnosis. It does not measure
whether the first pass would discover it.

## End-to-end reviews of upstream changes

We used `gpt-6.3-astra`, the original commit subject and `--related --verify`.
The first pass surfaced all six targeted mechanisms. The table scores one
target per project, excluding any other findings. The last two columns come
from independent local execution after review. The reviewer never ran the
code. Each reconstructed control applies the upstream production correction
to the introducing revision.

| Target and probe | Static verdict | Parent and corrected control | Introducing change |
| --- | --- | --- | --- |
| NetworkX, shortest distance to self with a weight-5 loop | Supported | `0` | `5` |
| Ruby CSV, `shift` then `each.to_a` on rows a and b | Supported | `[["b"]]` | `[["a"], ["b"]]` |
| Click, iterate `sys.stdin` on two lines, then print done | Needs a test | `0 first second done` | `1 first second Aborted!` |
| D3 Array, bin containing 0.3 with domain [0.1, 1.1] and 10 thresholds | Needs a test | `[0.3, 0.4)` | `[0.2, 0.3)` |
| Humanize, `naturalsize("42")` and `naturalsize(42.75, gnu=True)` | Needs a test | `42 Bytes 42B` | `42.0 Bytes 42.75B` |
| Decimal, digit counts for 999999999999999 and 1000000000000000 | Needs a test | `15 16` | `15 15` |

For Decimal the collision reproduced, but the direction of rounding matters.
The smaller integer did not acquire a sixteenth digit on this machine.
Humanize is a lower-impact formatting case. Reproducing a behavior change
does not by itself establish severity.

The [reproduction instructions](oss.md#reproduce) describe the
`--audit-findings` run. The standard probes cover the same mechanisms with
different inputs. The examples above were additional checks of the reports.
We used 24 model calls in total, including the eight isolated checks and
four calls to repeat Click and CSV after their retrieved excerpts changed.
The other four review inputs were unchanged. In the first run Click was
supported and CSV needed a test. Both the input and model sampling can affect
the outcome. The table uses the last run for each project.

Five of the six final reports exited with code 2 because at least one finding
needed a test, including an unrelated finding in CSV. No report had a technical
error. A caller that reads only `findings` would miss real regressions.
Keep `needs_test` visible and resolve it with targeted execution when possible.

These are small, known development sets. No new upstream negative controls
were reviewed in this campaign. The results cannot estimate precision,
generalization to unseen domains or the benefit of enabling either flag by
default.
