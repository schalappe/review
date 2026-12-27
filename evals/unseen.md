# First exposure to six projects · 2026-12-27

**No demonstrated first-pass gain.** On five technically comparable regressions,
both builds reproduced the targeted diagnosis in four cases. Both missed the
specific Markdown failure. The previous build gave a working example of a
related failure there. The candidate's example did not fail. The sixth report
contained a valid diagnosis and a separate invalid citation. A replay kept
the diagnosis and cleared the technical error.

## What counted

We selected six projects absent from our previous evaluations. Before running
the model we pinned [18 upstream changes and the executable probes](unseen.json).
For each project we reviewed the introducing change, its eventual correction,
and an independent edit. Each was compared with its own first parent. We
executed the same targeted probe on both sides of the introduction and
both sides of the repair. We also exercised the independent edit before and
after. None of the expected outputs or future fixes went into the review of
the introducing change.

Count one hit per introducing change when the reviewer explains the mechanism
and observed failure and its example reproduces that behavior. Equivalent
inputs count. A shared faulty line alone earns no credit. For the first pass
we include findings subsequently sent for testing or refuted. We exclude
a pair if either report has a technical error. The initial result stands
even if a separate replay succeeds. Adjudication was manual and not fully blind.

## Case ledger

Each row links the upstream introduction, repair and independent edit in that
order. The last column is the candidate verifier's assessment of the target
or the closest diagnosis. It had no access to the probe results.

| Project and revisions | Observed regression | Previous | Candidate | Verification |
| --- | --- | --- | --- | --- |
| more-itertools [9b2f584](https://github.com/more-itertools/more-itertools/commit/9b2f584333716a1e3b6b545e82f76ab1568b3094) · [a59ba81](https://github.com/more-itertools/more-itertools/commit/a59ba81be87f92e6b75067837da1e21d8f5dd15e) · [25c42bc](https://github.com/more-itertools/more-itertools/commit/25c42bc6a007e633523796a0ef095956dc2ee393) | Slicing a range through SequenceView raises TypeError instead of returning values 1, 2, 3 | Hit | Hit | Supported |
| markdown [f925349](https://github.com/Python-Markdown/markdown/commit/f9253495f5d9919f2fdd5e147832b5fc21330f65) · [c438647](https://github.com/Python-Markdown/markdown/commit/c4386475a6b6daea43b7d7717add4271adc9a3c1) · [6c359af](https://github.com/Python-Markdown/markdown/commit/6c359afebabad18c6c4cc54b92f3c9787f2b19cc) | A table loses the second cell after conditional HTML comments | Miss | Miss | Needs test, example failed to reproduce |
| luxon [e1d9886](https://github.com/moment/luxon/commit/e1d9886e478167593217d6621f9a79bc958e89d6) · [8a798d1](https://github.com/moment/luxon/commit/8a798d11be628373a5f7742391162950e5b222be) · [0123c6c](https://github.com/moment/luxon/commit/0123c6c1c180c7d8c880ce8809d7905d194c5638) | Negative 30 minutes loses its sign with zero hours | Hit | Hit | Needs test, reproduced |
| chroma.js [f5e7432](https://github.com/gka/chroma.js/commit/f5e743259f5e14e51d9b834c3e47a999a95a768f) · [39ec527](https://github.com/gka/chroma.js/commit/39ec527350b07974354808db25011555f21c7940) · [a2d0405](https://github.com/gka/chroma.js/commit/a2d0405d19456ca9938814b5cea25b4c5d211729) | Selecting D50 for Lab changes unrelated OKLab coordinates | Hit | Hit | Needs test, reproduced |
| geopy [3479b0c](https://github.com/geopy/geopy/commit/3479b0c79cff7a68b12b3cf1a5d15e529d2fa114) · [0c9b7e0](https://github.com/geopy/geopy/commit/0c9b7e0f59825325b38a78af0356a8a8c4165532) · [2be3e65](https://github.com/geopy/geopy/commit/2be3e657a996b284ca7a892aed0027ca2f5f5f3e) | Reading the first two coordinates with a slice raises TypeError | Hit | Hit | Supported |
| wcwidth [04d6d90](https://github.com/jquast/wcwidth/commit/04d6d90ca4a7c3aef1a5a156b277ac9da79abb3a) · [4c91403](https://github.com/jquast/wcwidth/commit/4c914039ba6c70ea2508420b591e3319683d5185) · [f22d465](https://github.com/jquast/wcwidth/commit/f22d4652897824fc2fbabdc11181d233f8445ace) | A character limit of four for a single wide character raises IndexError instead of returning width two | Hit | Technical failure | Target supported in partial report |
| **Five comparable pairs** | **Four shared hits and one shared miss** | **4/5** | **4/5** | **2 supported targets** |

**Markdown sensitivity.** Both reviews found the incorrect end-relative offset
in the comment handler. The previous example `<!--foo</p>-->` became
`<p></p>--&gt;</p>`. The candidate example `<!-- </div>-->` survived unchanged
through the public API. The verifier specifically questioned the assumption
that the input had no trailing padding. Crediting any reproduced symptom
of that offset error would give the previous build 5/5 and the candidate 4/5.
Neither described the frozen conditional-comment table loss.

**Pending tests.** In Luxon the original output was `0:-30`, the change
produced `0:30`, and the later explicit single-sign mode yielded `-0:30`.
The original implementation did not yet expose the named mode. We also
confirmed the loss with the reviewer's default `hh:mm` format. In chroma.js
the D50 conversion of `#7654cd` shifted the third coordinate from about
−0.1657 to −0.1256, then back to −0.1656. The reviewer's neutral white
example also acquired a color cast. These calls demonstrate why treating
every pending test as either confirmed or dismissed would mislead.

**Technical failure.** The wcwidth diff was 548,876 bytes. We kept the parent
version of the generated zero-width table to fit the CLI input limit. Both
the full and reduced changes reproduced the same IndexError. The candidate
rejected a separate citation outside the changed lines. A single fresh run on
the same reduced diff supported the target without citation errors and left
two other claims pending. Including that replay in a separate sensitivity
check gives 5/6 for both builds. A warning about the missing table in the
previous report and the replay is an artifact of our reduction.

## Repairs and independent changes

Neither build alleged that the original failure persisted in any of the six
repairs. Both builds flagged the same two of the twelve other inputs. They
produced no findings on the remaining ten. The corrections include upstream
tests and revealing commit subjects, so they are easier than an unlabeled
alternative implementation of the original change.

| Project | Independent observation | Findings on repair or independent edit |
| --- | --- | --- |
| more-itertools | A size-one locate window still finds indices 1 and 3 | None |
| Python-Markdown | Boolean fenced-code options render instead of raising TypeError | Both inputs, detailed below |
| Luxon | ISO month zero is rejected | None |
| chroma.js | Hex alpha 80 retains 128/255 instead of 0.5 | None |
| geopy | Explicit plus signs on both coordinates parse successfully | None |
| wcwidth | The flag after a newline stays a single grapheme | None |

* On the Markdown repair both reviewers flagged a different collision when
  preceding text repeats a comment's body. The candidate requested a test.
  Its input already lost the comment on the parent and did not finish within
  the local three-second check on the change. The [next upstream edit](https://github.com/Python-Markdown/markdown/commit/7f29f1a69d236f5bb11645c2fa03fcf701487c8c)
  removed the lookup. We leave the claimed before/after rendering unresolved.
* On the independent edit both builds objected to two explicit options.
  The candidate verifier supported both objections. Before the edit, both
  values raised TypeError. Afterward, true emits `linenums="linenums"` and
  false omits the attribute, exactly as the new tests specify. The changelog
  describes ordinary attribute serialization, which leaves room for a different
  interpretation. Neither review established a previously working consumer
  or a requirement to preserve literal strings. We count one disputed edit
  with two unsupported regression claims. These twelve inputs cannot establish
  a general false-positive rate.

## Other findings outside the score

* Both builds caught string slices returning an iterator representation and
  geopy slice assignment failing. Both reproduced. The old geopy assignment
  updated indexed reads while leaving the coordinate attributes unchanged.
* The previous Markdown claim about `<![foo]>` did not reproduce. Both
  versions of the library produced the same escaped paragraph.
* In Luxon, the previous reviewer found an extra sign on zero minutes with
  Bengali digits. The candidate found a shift from `-1:-02` to `-1:01` for
  fractional seconds. Both outputs reproduced. The intended rounding rule
  after the sign change remains unclear.
* The previous chroma.js review found that an OKLCH round trip changed blue
  from 128 to 130. The candidate found that the new parser rejected leading
  decimal points and percentage alpha. We reproduced these limitations of
  newly introduced functionality.
* Both wcwidth reviews identified skipped control characters after a joiner.
  The candidate also noticed that consecutive joiners contradicted the new
  specification. The latter result was already present on the parent.
  Source inspection confirmed the generator uses an age-data URL for
  categories and discards a set as one element. We did not regenerate Unicode
  data or attribute an end-user rendering error to those generator findings.

## Reproduction and limits

The [runner](unseen.py) used Codex CLI 0.180.0 with `gpt-6.3-astra`,
`--related --json`, and the original subject as intent. Only the candidate
used `--verify`. A local recording stand-in captured 18 identical pairs of
first-pass JSON payloads. None included a `contract_hint` field. The first-pass
instruction text differed. This tests instruction changes on existing context
and supplies no direct evidence for the usefulness of the new hint labels.

There were 36 initial first passes, eight candidate verification calls and
two calls for the separate replay. Of the 36 reports, 31 completed, four
only needed tests and one had a technical error. No context search hit its
limit. The runner records all reports and exits unsuccessfully on technical
failures. Results vary between model calls.

With bare repositories under `target/unseen/<repository name>` and the saved
binaries, choose a new output directory for each run. A full run consumes up
to 54 calls with the frozen builds and took about two minutes and fifteen
seconds here. Substituting a candidate with targeted lookup raises the upper
bound to 72 calls on the signed-in account.

```sh
python3.13 -B evals/unseen.py target/unseen target/unseen/baseline target/unseen/candidate evals/private/unseen-02
```

| Local executable | SHA-256 |
| --- | --- |
| Previous | `c975c1e1e7764b777542f1c137453dfa3999f8babb2d05989af880bdffaa465b` |
| Candidate | `b9795495c8dafe2820e9eb95ed1fef477247699a11b396b93a2f71aec4fa6417` |

The runner never executes upstream code. For independent validation we
extracted only the manifest paths from Git archives into separate temporary
directories. We ran the two probe strings there with networking disabled and
writes confined to the temporary directory. We used Python 3.13.18 with
`-B -c`, Python 3.11.13 with geographiclib 2.1 for geopy, and Bun 1.4.4
with `--no-install -e` for JavaScript. The probes describe the frozen inputs.
Inspect them before any independent execution.

This is a small study with four Python and two JavaScript projects. Two
regressions involve sequence slicing. The projects are new to this evaluation
history. Prior model exposure is unknown. Historical selection favors
reproducible, later-corrected problems. Reserve fresh projects for the next
comparison and keep this set for regression testing.
