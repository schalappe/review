# Resolving missing definitions before the verdict

The [unseen-project campaign](unseen.md) surfaced two distinct kinds of
uncertainty. Luxon and chroma.js needed implementation details. Markdown
also exposed a plausible diagnosis whose exact example did not fail. We
used these as development cases for [targeted lookup](../src/context/lookup.rs).
They are no longer independent validation data.

## Fixed proposals

We reused 13 validated findings from seven technically usable reports that
had findings in the earlier candidate run. This excludes wcwidth because
of the unrelated invalid citation in its initial report. We reconstructed
the inputs from the [pinned revisions](unseen.json) using [prepare](unseen.py).
We removed the old verification objects and restored proposal order by index.
A local stand-in supplied those proposals instead of sampling another first pass.
Neither the probes, the historical fixes nor the previous verdicts were
attached to the review of an introduction.

We ran the new verifier with `gpt-6.3-astra` on all seven inputs and froze
its checks and requests. During development we replayed that step locally,
then called the model on the new evidence. The table shows the last complete
set of follow-ups. A final offline replay verified identical request bytes.
The initial verifier supported four claims. Of the nine pending claims, the
follow-up supported four, refuted two and kept three pending. Six inputs
needed one additional call each. No settled claim was reconsidered.

| Input | Originally pending | Supported after lookup | Refuted after lookup | Still pending |
| --- | ---: | ---: | ---: | ---: |
| more-itertools change | 2 | 2 | 0 | 0 |
| Markdown change | 1 | 0 | 1 | 0 |
| Markdown repair | 1 | 0 | 1 | 0 |
| Markdown independent edit | 2 | 0 | 0 | 2 |
| Luxon change | 2 | 1 | 0 | 1 |
| chroma.js change | 1 | 1 | 0 | 0 |
| geopy change | 0 | 0 | 0 | 0 |

- The implementation of the more-itertools slice iterator confirmed both
  the string representation and range constructor failures.
- The Markdown preprocessors add two trailing newlines. That changes the
  offsets for the claimed input `<!-- </div>-->`, which renders unchanged
  on both revisions. The repair example already dropped a comment before
  the edit. Refuting that specific attribution does not settle the effect of
  a different parser position. The independent edit's two boolean formatting
  claims still require a decision about the intended representation.
- Luxon's unit conversion and normalization retain a zero hour. The proposed
  negative half-hour loses its only sign. The separate fractional rounding
  claim still lacked the locale formatter's implementation.
- In chroma.js the setter, illuminant data, module bindings and conversion
  explain why D50 affects OKLab. An earlier attempt with narrower excerpts
  left this diagnosis pending. Keeping small matched modules intact made
  the connection visible.

These are verifier decisions on selected cases. Additional sampling alone can
change decisions. This exercise cannot isolate the effect of extra evidence
from a fresh model call or estimate precision on new projects.

## Fresh end-to-end runs

We also ran the release CLI on the introductions in rows 2, 3 and 4 of the
manifest with the same model, original subjects and `--related --verify --json`.
All three reports completed without errors or exclusions. The eight model
calls included three reviews, three audits and two follow-ups. We executed the
examples separately on the first parent and the introducing commit.

| Project | Additional evidence | Observations |
| --- | --- | --- |
| Python-Markdown | No lookup | This time the reviewer proposed `<!--abc</b>-->`. It became `<p></b>--&gt;</p>`. This reproduces a related failure, not the original conditional table case. |
| Luxon | Eight excerpts, 151 blobs scanned | Formatting negative 30 minutes as `hh:mm` changed from `00:-30` to `00:30`. |
| chroma.js | Three modules, 194 blobs scanned | With D50 selected, white acquired nonzero OKLab chroma. The inverse conversion of neutral white changed from [255, 255, 255] to [235, 255, 255]. The new CSS parser accepted `0.1` and `0.5` but rejected their leading-dot forms. |

The full runs used release SHA-256
`4e9486692f02093d450f5f43ba33a3316c31bcb5f4daf8d2d99fbbe3df700589`.
Replaying the three changes from scratch can consume up to nine calls. The
[CLI tests](../tests/cli.rs) exercise lookup, scope and failure handling
without a model or network access.
