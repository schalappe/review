# Evaluating review quality

## Entry guards, producers and complementary evidence

The [value-flow replay](flow.md) revisits six known failures and their
matched controls. It checks which claims survive verification and compares
96 first requests offline across three campaigns.

## Proactive context on six new projects

The [six-project campaign](horizon.md) exercises the frozen engine on new
historical failures, matched controls and upstream repairs. It separates
first-pass detection, verifier decisions and independent reproductions.
See the [per-review counts](horizon-results.csv).

## Proactive context before the first review

The [first-review replay](peers.md) checks other implementations, alternate
initializers and shared state. It compares 78 captured inputs and repeats
three previously missed regressions and their matched controls with Codex.

## Targeted lookup on six new projects

The [six-language evaluation](field.md) checks introductions, matched controls
and upstream repairs. It pairs each targeted follow-up with the same request
without the extra evidence. Separate diagnostics examine first-pass misses.

## Targeted lookup during verification

The [verification replay](lookup.md) follows 13 existing claims through the
initial check and a conditional lookup. A separate live run starts from the
original changes with no saved proposals.

## First exposure to six projects

The [unseen-project campaign](unseen.md) compares two builds on six
reproduced regressions, their upstream repairs and six independent changes.
It separates a correct diagnosis from a failing example and a technical error.

## Checking code against contracts

The [contract comparison](conflicts.md) holds retrieved text fixed and
checks whether the reviewer distinguishes a mistaken new assertion from
an explicit change to the expected outcome.

## Contracts in unchanged files

The [contract retrieval experiment](contracts.md) compares the actual
excerpts for 60 historical inputs. It also checks whether reviews follow
opposite documented requirements for byte-identical changes.

## First-pass detection

The [first-pass comparison](first-pass.md) isolates the review instructions
on seven historical pairs and tests the candidate on four controlled pairs.
It includes executable checks of findings outside the original targets.

## Six-project campaign

The [frozen campaign](six.md) pairs 30 historical changes from six additional
projects with matched controls. The [manifest](six.json) pins the inputs.
The [context and citation replay](bounds.md) revisits the technical failures
on the complete trees and records the local preparation cost for all 60 inputs.

## Real open-source changes

The [open-source corpus](oss.md) covers six pinned regressions and their
corrected controls. It uses full changes and executable observations.
See the [initial results](oss-results.md) and the separate follow-up on
[context retrieval and finding verification](quality-results.md).

## Cross-project controls

[domains.py](domains.py) creates eight tiny Git repositories from local
fixtures. Each pair gets the **same byte-for-byte patch**, intent and file
names. Only an unchanged caller or schema differs. The program runs each
fixture before and after the edit, checking that the observable result changes
in exactly one project per pair. No historical review or application code is
executed by this experiment. It runs only its own examples, using Python 3.10+,
SQLite via Python, Bun, Ruby and Git.

```sh
python3 -B evals/domains.py
```

The default checks the controls locally. To compare the same frozen CLI
with and without automatic retrieval, add `--run --model MODEL --out
evals/private/new-run`. This uses 16 sequential Codex calls, up to ten
minutes each, billed to the signed-in account's quota. Use `--binary PATH`
to select a build. The output directory must be new.

| Project | Changed behavior to identify | Why the paired control is safe |
| --- | --- | --- |
| Python instrument | Dropping zero readings raises the mean from 6 to 9 | The caller passes only positive readings |
| JavaScript chart | Sorting labels assigns blue to the red series | Colors are looked up by label |
| SQL report | Filtering out reversals changes 100 to 120 | The schema permits only final entries |
| Ruby playback | Rounding selects the title at tick 3 instead of the intro | The caller aligns ticks to frame starts |

Compare each pair separately. Verify that only the contextual arm received
the expected supporting file. Inspect each diagnosis for the actual cause and
consequence. A warning about a hypothetical caller does not establish a hit.
Record false alarms for the specified output of each control. Do not mix
these results with historical replay. These fixtures were written alongside
the feature. They isolate one mechanism and cannot estimate quality on new
projects. Before changing defaults, use independently selected full changes,
including clean changes, across multiple repositories and report results per
project. Keep each project's variants in one partition.

## Historical evaluation

Use historical reviews to discover scenarios. A comment, a merged fix or an
old severity label alone does not establish a regression. The unit of analysis
is one behavior with an observable consequence. Several tests or comments
about that behavior still count once.

## Prepare a private manifest

Keep the manifest and reports under `evals/private/`, which Git ignores.
Use one JSON object per line. All rows refer to one local Git repository.
The replay uses Python 3.10+ and Git. It never runs project code or tests.

| Field | Meaning |
| --- | --- |
| `family` | Unique 64-character lowercase hex identifier for the scenario |
| `branch`, `split` | Original branch and partition, either `train` or `holdout` |
| `base`, `old`, `fix` | Full SHA-1 commit IDs for the branch point, proposed change and subsequent correction |
| `path` | Production file changed in both comparisons with the base |
| `test`, `blob`, `names` | Test path at the fix, SHA-256 digest of its bytes and a list of test names |
| `red`, `green` | Recorded failures on the old revision and passes on the correction, at least two of each |

Validate the provenance of those counts separately. The script checks
ancestry, test bytes and names, distinct snapshots and partition overlap by
family, branch, target path and old or fixed revision. It cannot certify that
the test ran, that it captured the original contract or that the change caused
the failure. Group related branches and near-duplicate behaviors before
splitting. A shared branch point is fine. Keep ambiguous and low-impact cases
separate from confirmed major regressions.

## Run

Build each binary once and freeze the comparison before opening the holdout.
The command below validates both partitions and prints the number of planned
calls without invoking a model.

```sh
python3 evals/replay.py /path/to/checkout evals/private/manifest.jsonl \
  --split train --model MODEL --baseline /path/to/original/review \
  --candidate target/release/review --out evals/private/run-01
```

Append `--run` to send code to Codex. Each family costs four sequential
reviews against the signed-in account's quota. Each call can take up to ten
minutes. Use `--with-definitions` to enable that option for the candidate
only. Choose a new output directory for each run. The plan records the model,
manifest digest, binary digests and shuffled job order. An interrupted or
incomplete campaign is ineligible for comparison.

Each call receives a fresh two-commit repository containing just the target
file. Both proposals start at the same base. The model never sees an
old-to-fix diff, historical verdict, commit message, test file or ticket.
Preselecting one file makes localization easier and removes cross-file
evidence. This measures a constrained task. It cannot predict whole-PR recall.

## Judge the results

1. Establish the trigger, consequence, original promise and evidence of
   causation independently of the model reports. Record uncertain cases.
2. Read numbered reports without the arm labels in `plan.json`. Count a hit
   only if the trigger and consequence match. A path or keyword is insufficient.
3. Check whether the same diagnosis persists after correction. Separately
   verify other findings on **both** versions before deciding whether they
   are valid. A corrected file is not a clean negative for every other issue.
4. Report paired wins, losses and ties, unresolved findings, missing evidence
   and failures. Avoid a precision estimate from unlabeled findings. Keep a
   fresh set for subsequent tuning and include prospective clean changes to
   measure false alarms independently of historical selection.

Run the fixture tests with `python3 -B -m unittest discover -s evals`. They
use temporary Git repositories and require no model or network access.
