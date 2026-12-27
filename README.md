# review

Review a committed Git change with an independent Codex session. Each invocation
returns findings and exits. The calling agent owns the decisions, fixes, tests
and merge. There is no queue, daemon or shared review state.

## Build and run

Use a Rust toolchain supporting edition 2024. The runtime needs Git and a
signed-in Codex CLI. GitHub PRs also need an authenticated GitHub CLI (`gh`).
Development took place on macOS with Rust 1.95 and Codex CLI 0.180.

```sh
cargo build --release --locked
review_bin="$PWD/target/release/review"
cd /path/to/your/checkout
"$review_bin" --base origin/main --intent "Pages start at 1."
"$review_bin" --pr 42 --json
```

To install the `review` command on your Cargo path, run `cargo install --path . --locked`
from this project.

## Update the CLI

On Apple Silicon Macs and x86-64 Linux, use a recent GitHub CLI signed in to
github.com. The update commands work outside a Git repository.

```sh
review update --check
review update
```

The check reports the latest stable version without downloading a binary.
An update requires a writable installation directory. It compares the
download's SHA-256 with GitHub's release metadata, verifies the GitHub
attestation from this repository's release workflow on `main`, then checks
the executable's version. It keeps `review.previous` beside `review` and
replaces the executable atomically. If the asset is still building or
verification fails, retry later.

For unattended updates, schedule the absolute path to `review` with the
`update` argument at login or startup and every 15 minutes. Use a user
LaunchAgent on macOS or a systemd user timer on Linux. Include `gh` and
`shasum` (macOS) or `sha256sum` (Linux) in the service's PATH. To roll back,
pause the scheduled updates and move `review.previous` back to `review`.

## Choose a change

- `review --base origin/main` reviews changes from the common ancestor of
  `origin/main` and `HEAD` to `HEAD`. Use `--head REV` to choose another commit.
- `review --pr 42` reads the PR title, body, base and head from GitHub. Draft
  and ready PRs work the same way. Both commits and their history must be
  available locally. The command never fetches, checks out, comments or updates a PR.
- Add `--since REV` to either form for an incremental review. The previous
  commit must descend from the merge base and be an ancestor of the head.
  The result covers only that range. The caller retains earlier findings.
- Add `--intent TEXT` for context such as acceptance criteria. Linked tickets
  are not retrieved automatically. Include constraints known **before** the review,
  such as the expected output or a compatibility requirement. Use `--model NAME`
  to select the Codex model.
- Use `--related` to look for supporting excerpts outside the patch. Use
  `--context PATH` for a specific file. Both options are off by default.
- Add `--verify` to challenge each proposed finding in a fresh Codex session.
  This adds one call if there are findings. Combining it with `--related`
  allows one further call if a missing definition is found, for a maximum of
  three calls per review. All calls use the same model. Empty reviews skip
  verification. The CLI never runs project code.

The comparison uses committed content, including deleted files. Staged and
unstaged changes are outside its scope. The report identifies the exact base,
merge base, optional previous revision and head. Check the head again before
acting on a result if the branch may have moved.

## Give the reviewer project context

State the intended change and what must keep working. The agent can supply
a short specification, an existing caller, a schema or a test that defines
the contract. Choose evidence that existed when the change was proposed.
No project-specific setup, index or language server is required.

```sh
review --base origin/main --related --json
review --pr 42 --context docs/format.md --context src/reader.rs \
  --intent "Readers must still open files produced by the previous release."
```

- `--context PATH` includes the full text at the selected head. Repeat it
  with literal paths from the repository root, even from a subdirectory.
  A missing, excluded, non-regular, non-UTF-8, NUL-containing or oversized
  attachment fails the request before submission. Explicit files take priority.
- `--related` searches the committed head for identifiers near edits and
  in hunk headers. It considers up to 64 hunks, 32 identifiers and enough
  module names to reach 64 search terms. It favors uncommon shared names
  and examines passages in the 32 highest-ranked matches. Each passage
  needs two signals from the same hunk. One may be the changed module's
  name in the text or filename. Matches near an enclosing call or
  declaration get additional weight. Matching lines must agree verbatim
  before similar excerpts can be collapsed.
- During the same scan, [contract retrieval](src/context/contracts.rs)
  considers up to 64 additional names from the first 64 hunks. For example,
  if a change reads `layer.opacity` and the hunk types `layer` as `Layer`,
  the CLI looks for documentation on that field or a guide mentioning
  `Layer.opacity`. It follows one explicit `extends` relationship when both
  declarations share a file. It can also match two code references in one
  Markdown or reStructuredText paragraph, or a quoted diagnostic mentioning
  a qualified name and another member of the same receiver.
- [Implementation comparisons](src/context/peers.rs) use the same scan
  before the first review. The first 64 hunks can supply up to 32 pairs
  of contract and operation and 32 comparisons of a field. The CLI looks
  for another type implementing the same operation, or distinct quoted
  defaults assigned to the same receiver and field in the same directory
  and language. It favors assignments with a nearby or separate comparison
  of that literal in the same file.
- The scan can also read a changed file at the committed head. When a hunk
  writes a new value alongside other assignments, the CLI looks for another
  method writing at least two of those fields together, including copies
  and factories. When an edit reads multiple fields on one receiver, the
  CLI looks for methods using at least two of them on the same receiver.
  Writes to those fields add weight. A long method can supply two adjacent
  excerpts. A method already fully visible in a hunk is skipped.
- [Value flow](src/context/flow.rs) uses the same scan. In a changed
  routine it looks for an entry guard on an edited parameter or a recursive
  call and up to two levels of callers in the same file. Across files it
  can pair a tagged queue read with consecutive writes of the tag and
  variable. It can also match a field read with an object builder that
  calls a changed operation and an assertion on the same receiver and
  field. JavaScript and TypeScript share a search group. Other file
  extensions must match. These are textual clues, so a similarly named
  method or a test for a different object can still be unrelated.
- The strongest ordinary match keeps first place. Up to two slots then go
  to documented contracts. Value flow comes next, followed by the first
  state-sharing method, up to two defaults and the first implementation.
  Remaining methods, implementations and ordinary matches fill any space.
  All share the six-excerpt limit. Coverage reports their original paths
  and line ranges as `related`. Findings still have to cite changed lines.
- This is a text search. It recognizes common indented methods and explicit
  relationships such as `impl … for`, `implements`, `extends` and Python
  base classes. It can miss aliases, short names, implicit relationships,
  differently formatted declarations and initialization in another file.
  A matching name or literal can be unrelated. Use `--context` for decisive
  evidence.
- Git lists at most 8 MiB of tree entries for consideration. Before reading
  file contents, the CLI skips files over 256,000 bytes, common lockfiles,
  generated paths such as `compiled/` and `generated/`, and common output
  suffixes such as `.min.js` and `.pb.go`. It prioritizes nearby directories
  and filenames matching search terms. It requests up to 4,096 files and
  32 MiB of content in a single batch, then checks for generation markers
  in the first six lines. Lines over 3,200 bytes are ignored for matching.
- Automatic search has a five-second budget. It keeps up to six excerpts
  of at most 18 lines and 3,200 bytes each. A limit can leave useful callers
  out, as can short names, aliases, dynamic dispatch or a directory name
  that looks generated. These filters and budgets apply only to automatic
  discovery. Changed files retain normal patch coverage. Use `--context`
  for a known contract, including generated files.
- `--with-definitions` is a separate, optional search for helpers in the
  changed file. All three options share the same request and size limit.

For each rule, the reviewer compares the promised outcome for a valid
input with what the old code, new code and changed tests do. For example,
a new test can approve a helper's return value while skipping the consumer
that depends on it. If the change deliberately replaces a rule, describe
the new scope and version in `--intent`. A failing old test alone cannot
establish a product regression.

All passes receive internal hints identifying field declarations,
inheritance links, guides, diagnostics and possible comparison paths when
retrieved by `--related`. The reviewer must check whether the evidence
applies. For a conflict it should explain the rule, source and limits of
the test in `introduced_by`. Hints do not change the report format or the
number of model calls. No pass runs the code.

## Check the proposed findings

```sh
review --pr 42 --related --verify --json
```

With `--verify`, a second isolated session receives the same evidence and
the first session's validated findings. It traces **the same input** before
and after the patch and tries to disprove the stated effect. This is static
analysis. It cannot certify a runtime result. The CLI requires one decision
per candidate. The verifier returns the file and signed line number (for
example, `+42` or `-17`). Both must match the candidate. The CLI takes the
numbered citation directly from the supplied patch, preserving tabs and
spaces. It preserves the original claim in each group.

| JSON group | Decision | Action for the caller |
| --- | --- | --- |
| `findings` | `supported` | Inspect the supplied explanation and assess the fix. |
| `needs_test` | `needs_test` | Run the proposed reproducer on both revisions. The report stays incomplete. |
| `refuted` | `refuted` | Inspect the contrary evidence before discarding the claim. |

Each checked item includes `verification` with its zero-based candidate
index, verdict, numbered citation, before and after outcomes and rationale.
Empty auxiliary groups are omitted. If verification fails or the combined
input exceeds the limit, all initial findings remain in `findings` without a
verification object. The report is incomplete and `errors` explains why.
Without the flag, findings use the original single-pass format.

### Resolve missing definitions before the final verdict

With both `--related` and `--verify`, the verifier can name missing local
definitions for a `needs_test` finding. For example, a duration formatter may
drop a minus sign only if a conversion helper retains a zero-valued unit.
The CLI looks for the helper at the pinned head, including parts of changed
files outside the patch. It never gives Codex access to the checkout.

- Each pending finding can name up to six identifiers. The CLI takes up to
  eight distinct requests in rounds across findings. A name must occur in
  supplied code (including deletions) or refer to a file already supplied.
  A nonempty path must match exactly. For unqualified names the CLI ranks
  signatures in documentation (`.md`, `.mdx`, `.rst`, `.adoc`, `.txt`, `.html`)
  below other definitions. Within each group it favors files already in
  the evidence. It skips ties at the best rank.
- One more local scan uses the same exclusions, file and byte limits and
  five-second budget as the initial search. Each matched definition can
  bring up to three directly called definitions in the same file. The CLI
  sends at most twelve excerpts of up to 6,000 bytes each, subject to the
  overall request limit. A matched module up to 128 lines and 3,200 bytes
  may be sent whole to preserve imports, constants and exports.
- One fresh session receives the original input, the new evidence and only
  those pending claims for which a new definition fit. The same citation
  checks apply. Indices in the report always refer to the first review.
  A lookup failure or invalid follow-up leaves earlier checks intact and
  adds an error. Empty or ambiguous searches leave the claim pending without
  another model call. There is no recursive search or automatic retry.

This is a name and indentation heuristic. It can miss declarations or
retrieve an unrelated overload. A definition removed from the head is only
available through the patch. Runtime behavior, external dependencies and
ambiguous product requirements can still require a test or a decision.

## Interpret the result

| Exit | JSON status | Meaning |
| --- | --- | --- |
| 0 | `complete` | No outstanding major or critical findings in this scope |
| 1 | `complete` | One or more major or critical findings |
| 2 | `incomplete` | Inspect findings, pending tests, exclusions and errors before acting |
| 2 | `error` | No usable report. Inspect the error before retrying |

With `--json`, stdout contains one JSON object. A report includes `coverage.reviewed`
(paths supplied to a successful model call), `coverage.excluded` (paths and reasons),
`errors`, and `findings`. An error object has `status` and `error`. Coverage describes
the input supplied to Codex. It cannot establish that the model understood every line.
When supporting text was supplied, `coverage.context` lists its files, inclusive
line ranges and origin (`explicit`, `related`, `definition` or `verification`). The text stays
out of that list. Supporting files do not count as reviewed patches or provide
valid finding locations. A complete report can have no automatic matches.

With `--related`, `coverage.related.files` and `bytes` count processed blobs
before content filtering. An optional `limit` reports `tree`, `files`, `bytes`
or `time`. When the additional definition search runs, `coverage.lookup`
reports its own counts and limit. The text report also flags a limit. This affects optional context
only. A Git command failure is an error.

The [review instructions](src/prompt.md) ask the reviewer to compare the same
input before and after the change, try to disprove a suspected failure and
check whether the change actually caused it. These are instructions to the
model. The CLI validates the report structure and locations.

Each [finding](src/schema.json) must cite a changed line. The one-based line number
refers to the old revision for removals and the new revision for additions.
Only exact duplicates are removed. A clean report does not authorize a merge.

## Scope and data handling

The CLI sends the supplied intent, PR metadata, review criteria from the merge
base's root `REVIEW.md`, excluded path names and numbered patches with eight lines
of surrounding context to Codex. The model runs in a temporary directory with
shell tools, web search and subagents disabled. It cannot independently trace
callers outside the supplied context. Each real review uses the signed-in account's quota.

The optional context flags send additional committed text to Codex, including
unchanged files when requested. Automatic excerpts are dropped if space runs
out. The CLI never drops an explicit attachment to fit a patch.

With `--with-definitions`, Codex can also receive unchanged code outside the
patch from the committed head of a reviewed Java, JavaScript, TypeScript,
Python or Rust file. The CLI looks for names near additions and includes up
to six excerpts of at most 22 lines and 2,400 bytes each when space permits.
Name matching can miss helpers or select an overload. Excerpts do not expand
the set of lines a finding may cite. This uses the same model call.

Binary files, non-UTF-8 content, symlinks, gitlinks, metadata-only changes and
[common credential filenames](src/git.rs) are excluded. Changes to the executable
bit require manual inspection. Filename filtering cannot detect secrets inside
ordinary files or PR descriptions. Review only material you can share with Codex.

The CLI refuses empty comparisons and inputs exceeding 256,000 bytes for the
combined patches or rendered request. It never silently truncates a patch.
Each Codex call has a ten-minute timeout. There is no automatic retry.

## Verify the CLI

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

The Unix integration tests use temporary Git repositories and local stand-ins
for Codex and GitHub. They run without network access or model calls.

See [evaluation](evals/README.md) for controlled cross-project checks and
private historical comparisons. Python is only used by the evaluation scripts.

## Releases

Use Conventional Commits for the commits that land on `main`, including squash
titles. [Release Please](https://github.com/googleapis/release-please) chooses
the highest version bump since the last release.

| Commit | Example starting at `0.1.0` |
| --- | --- |
| `fix: handle an empty diff` | `0.1.1` |
| `feat: add a report format` | `0.2.0` |
| `feat!: change the JSON schema` or a `BREAKING CHANGE:` footer | `1.0.0` |
| `docs:`, `chore:`, `ci:`, `test:` or `refactor:` alone | No release |

On each push to `main`, [Test and release](.github/workflows/release.yml)
prepares a release PR when needed. It tests the proposed commit, or the pushed
commit when there is no release. A successful run automatically squashes the
bot's release PR, tags the merged commit as `vX.Y.Z` and publishes the GitHub
release. The same workflow then builds the tagged commit for macOS arm64
and Linux x86-64, attests each binary and attaches it to the release. Retry
failed binary jobs from that workflow run if either asset is missing. The
workflow does not publish to crates.io.

If tests fail, push a correction to `main`. To retry after a transient failure,
run **Test and release** on `main` from the Actions tab. The workflow uses
GitHub's built-in token and requires permission for Actions to create pull
requests.
