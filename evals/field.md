# Targeted lookup on six new projects

**The first review missed three regressions for which supplying one file
changed the diagnosis.** The verifier never saw those cases. Across the
five claims it did recheck, adding the retrieved evidence changed no verdict
relative to another read with the same candidates and no additional excerpts.

The [frozen manifest](field.json) spans six projects absent from prior review
campaigns. These are selected historical failures, including an internal
library failure. They cannot establish general recall, precision or a gain
over a previous build. Prior exposure during model training is unknown.

## Results by target

We required both the causal mechanism and the observed failure on an equivalent
input. A related issue is reported separately. A first-pass hit counts even if
the verifier asks for a test. One additional first pass per introduction
produced the same target classifications. The original run remains primary.

| Project and upstream commits | Reproduced observation | First review | Final target verdict | Diagnostic with a selected file |
| --- | --- | --- | --- | --- |
| pflag [change](https://github.com/spf13/pflag/commit/d77ebfaebd65f3d860d1351b6b4b01827e54e8e5) · [fix](https://github.com/spf13/pflag/commit/9b206e1fe31fb67a821f2bc9212c9f7592717480) | Go count shorthand consumes a filename | Miss | No candidate | Hit |
| itertools [change](https://github.com/rust-itertools/itertools/commit/ce2701e091f14e7e59351e552c442381dab33c78) · [fix](https://github.com/rust-itertools/itertools/commit/e800c65c16b5c25fcb2d309a067261a79c955c29) | Rust fold drops an error after a gap | Miss | No candidate | Hit |
| commons-lang [change](https://github.com/apache/commons-lang/commit/7c19a1ff4c217f03c0be62baf1169d689f566825) · [fix](https://github.com/apache/commons-lang/commit/18e692478dcf91fdceb9b9fdca7c61a1111d63aa) | Java switch label stops compiling | Hit | Supported | Not run |
| fmt [change](https://github.com/fmtlib/fmt/commit/ac8dfd841f746f69a28ffc3e455aa4b0f4c37e9f) · [fix](https://github.com/fmtlib/fmt/commit/b17d5c4f5d5c7dd9a0f5518f3a45e398098b2026) | C++ locale grouping adds a leading comma | Related mechanism | Different symptom | Not run |
| underscore [change](https://github.com/jashkenas/underscore/commit/297b8299221519cc64755e9604ba1f9f29aa51a7) · [fix](https://github.com/jashkenas/underscore/commit/72173baf348b5d21853aceab632ef92b3c93c911) | JavaScript sampling a plain array-like object throws | Hit | Needs test | Not run |
| packaging [change](https://github.com/pypa/packaging/commit/1676a10cdad3f6183dc7f738d3a30950c67199a4) · [fix](https://github.com/pypa/packaging/commit/a33b2941bf334823ab48b059611158d37da5846e) | Python hashing a copied trimmed release throws | Miss | No candidate | Hit |

**Strict result** — two of six initial diagnoses matched the target. One was
supported statically and one reproduced independently. A mechanism-only
score would be three of six. In fmt the reviewer identified the faulty
digit counter on a different group boundary. Neither review described the
specific extra leading separator we measured. We did not independently
validate the different symptom.

Each introduction had a matched control with the same parent, intent and
tests, plus a separate review of the upstream fix against its own parent.
No report repeated the targeted failure on a control or upstream repair.
All six upstream repair reviews were empty. Three matched controls had other
remarks. These controls remove one failure and are not labeled clean changes.

- **pflag** — the control protects count flags specifically. With an optional
  string flag at the end of a cluster, `-bv filename` still consumed the
  filename on both variants. The parent kept it positional. A separate
  objection concerned the scope of the new README wording. The measured
  boolean behavior was unchanged. The actual upstream revert was broader.
- **fmt** — both variants lost the minus sign on a localized negative integer
  and changed default padding. The parent produced `-1,234` and right-aligned
  the positive value. Both edits produced `1,234` and left-aligned it.
  We did not adjudicate every additional finding.
- **Underscore** — the old sample size for 0.5 was zero. Both edits returned
  one element. Whether fractional counts are supported remains unclear.

## What lookup contributed

The 18 reviews completed with 13 complete reports and five reports awaiting
tests. There were no technical errors, exclusions or search limits. The
first pass raised 15 findings on six inputs. The first audit supported seven
and left eight pending. Four follow-up calls covered five pending claims.
One moved to supported and four stayed pending. The other three received
no follow-up. The final reports therefore contained eight supported and
seven pending findings across all topics.

For each of those four calls we replayed the recorded first review and audit.
The runner verified byte-identical inputs and schemas before sending a fresh
copy of the final request without the `evidence` field. The model, instructions,
original context and candidate subset were identical. **All five decisions
matched**, including the one promoted claim about a wide separator in the fmt
control. A second read alone also promoted it. This small, nonrandomized
comparison does not establish that the extra information is generally useless.

Two concrete retrieval gaps stand out.

- On Underscore the verifier requested `clone`, `isArrayLike` and `getLength`.
  It received the latter two. The assignment `_.clone = function(obj)` at
  line 1088 falls outside the current declaration matcher. The actual
  implementation copies an ordinary object to another object without a
  slice method. We reproduced the error for both sampling and shuffling.
- On the pflag control the verifier asked for `isNoOptBoolValue` in
  `flag.go`. The definition is in `bool.go`. The exact-path constraint
  prevented a fallback. Receiver methods such as `func (f *FlagSet)
  parseShortArg(...)` also fall outside the matcher.

## Diagnostic after scoring

On the three introductions that produced no findings, we added one explicit
head file to `--related` and ran a fresh first pass on both the change and
control. Files were selected **after seeing the misses**. This changes
context selection too. It is an upper-bound diagnostic on these examples,
not an automatic result or a blind estimate.

| Supplied file | What was missing | Introduction | Matched control |
| --- | --- | --- | --- |
| pflag `count.go` | Count registration, default increment and value conversion | Count consumes filename | No such claim |
| itertools `src/flatten_ok.rs` | How normal iteration resumes after draining a buffered item | Error lost during fold | No such claim |
| packaging `src/packaging/version.py` | The separate copy constructor | Missing cache field | No such claim |

All three diagnostic triggers reproduced on the introduction and passed on
the matched control. The explicit pflag control also raised a documentation
question about count syntax. The explicit packaging runs raised separate
serialization concerns on both variants. These were outside the targets.
The Python trigger uses a private class. We found no evidence that normal
public canonicalization hashes that instance. Its user impact is uncertain.

## Executable observations

Before any review we executed five states per project in isolated temporary
directories with networking disabled and writes restricted to the directory.
The original parent, matched control and upstream fix all produced the
expected result. The introduction and the immediate parent of the fix
both reproduced the targeted failure. The [runner](field.py) constructs
review inputs only. It never executes upstream code.

| Project | Probe and expected result | Failure |
| --- | --- | --- |
| pflag | Register `CountP("verbose", "v", "")` and parse `-v file`. Expect count 1 and positional `file`. | Invalid numeric argument |
| itertools | Use a resumable double-ended iterator over `Some(Ok([0,1])), None, Some(Err('x')), Some(Ok([4,5]))`. Flatten each end's option in each iterator step. Call `flatten_ok()`, consume 5 with `next_back()` and fold into a vector. | Missing final `Err('x')` after 0, 1, 4 |
| Commons Lang | Compile a string switch with `case CharEncoding.UTF_8:`. | Constant string expression required |
| fmt | Group 12345 with a comma separator and group sizes 3 then 2. Expect `12,345`. Use the historical locale format specifier `n` on the introduction and `L` on the later repair. | `,12,345` |
| Underscore | Sample two items from `{0:'a',1:'b',length:2}`. Sort the result and expect an array containing a and b. | TypeError on slice |
| packaging | Compare the hash of `Version('1.0.0')` with that of `_TrimmedRelease` constructed from it. | Missing `_hash_cache` |

We used Go 1.21.6, Rust 1.95 with either 1.13.0, Temurin JDK 25,
Apple Clang 21 in C++17 header-only mode, Bun 1.4.4 and Python 3.13.18.
The Underscore repair review includes only the changed source module. We
excluded regenerated bundles and source maps and tested the same source
module directly. All introductions were reviewed in full.

## Reproduction

The frozen release SHA-256 was
`4e9486692f02093d450f5f43ba33a3316c31bcb5f4daf8d2d99fbbe3df700589`.
We used Codex CLI 0.180.0 with `gpt-6.3-astra` and the Git subject as
intent, including the original merge subjects. Each review used
`--related --verify --json`. No engine changes were made.

With bare repositories in `target/field/<repository name>`, run the first
command to reconstruct all trees offline. The second requires the saved
binary and a new private directory. It records full prompts and responses
and can consume up to 72 calls on the signed-in account. Keep traces private.

```sh
python3.13 -B evals/field.py
python3.13 -B evals/field.py --run evals/private/field-02
```

This campaign used 44 live calls. The main run used 18 reviews, six audits,
four targeted follow-ups and four paired rechecks. Separate diagnostics added
six first-pass repeats and six explicit-file reviews. These diagnostics used
the same input construction without `--verify` and are outside the runner's
default campaign. We replayed all 32 primary requests offline against saved
responses and checked identical prompt bytes, trees and verdicts. Synthetic
commit IDs may vary with timestamp.
