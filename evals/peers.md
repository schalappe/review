# Proactive context before the first review

Both independent first reviews found all three previously missed regressions.
Neither run reported the target failure on any matched control. These cases
guided development and represent three specific failures of retrieval. They
cannot estimate detection rates on new projects. The model may already know
the public code.

## What reached the reviewer

The [earlier campaign](field.md) missed each target twice. Supplying a
manually chosen file had helped in each case. This time the CLI chose
excerpts from the committed head automatically. The review instructions,
patches, intent, review criteria and model stayed the same.

| Project | New evidence at the introduction | Diagnosis in both runs |
| --- | --- | --- |
| pflag | `count.go` lines 50–66 and 12–29, alongside the boolean default in `bool.go` | With a count shorthand, `-v file` tries to parse the filename as an integer instead of incrementing the count and preserving the argument. |
| packaging | `src/packaging/version.py` lines 987–1000 | Copying a version through the private `_TrimmedRelease` constructor skips initialization of the new cache. Hashing the copy raises `AttributeError`. |
| itertools | `src/flatten_ok.rs` lines 41–73 and 123–155, four excerpts | After a backward step leaves an item buffered, the outer iterator can yield nothing and then resume. Repeated forward steps recover the error after the gap. The specialized fold drops it. |

We required the same mechanism and observable outcome as the
[reproductions](field.md). The explicit contract and operation matcher
also has a regression test with two Rust traits sharing a method name.
The three historical hits do not independently validate that matcher.

## Other findings on matched controls

Each control corrects only the named failure. Across six control reviews,
three had other findings. The Rust control was quiet in both runs.

- Both Go reviews noted that the new README promises a separated value
  while the control protects count flags. With `-v 3`, the parent and
  control returned count 1 and positional argument `3`. The introduction
  returned count 3 with no positional argument. The objection concerns
  documentation. One run also identified the optional string at the end of
  a cluster consuming a filename, reproduced in the earlier campaign.
- One Python review reported two serialization failures. We reproduced
  both on the introduction and control using Python 3.13. Serializing a
  previously hashed `Version("1.0+build")` with `PYTHONHASHSEED=1` and
  restoring it with seed 2 gave a different hash from a fresh equal object.
  Set membership failed. Hashing an object restored from the parent version
  raised `AttributeError` for the missing cache. Both checks passed on the
  parent. The Python control's full request was identical to the earlier
  build's, so the additional findings cannot be credited to retrieval.

## Checks and reproducibility

The baseline release SHA-256 was
`4e9486692f02093d450f5f43ba33a3316c31bcb5f4daf8d2d99fbbe3df700589`.
The evaluated release was
`cbd82e7f58d33a064b93f3cd013d7d790732d8b0080a22b39e54dc86a2064381`.

- With the cached repositories, use [field.fixture](field.py) to rebuild
  the change, matched control and upstream fix for all six entries in
  [field.json](field.json). Use [six.prepare](six.py) for both sides of the
  30 [earlier pairs](six.json). Check tree identities, base and intent.
  A local stand-in for Codex can capture the first request and return
  `{"findings":[]}` without sending any code.
- Across these 78 inputs, all retained their first ordinary match and
  stayed within the scan and request limits. The context changed on 8 of
  18 field inputs and 24 of 60 earlier inputs. Every prior contract hint
  from the 60-input set was retained. The largest request increase was
  809 bytes. Only the context field changed. These checks measure evidence
  delivery, not model accuracy on the other projects.
- For pflag, packaging and itertools, run [oss.review](oss.py) twice on
  each change and control with `related=True`, `side="head"`,
  `audit=False` and `gpt-6.3-astra`. Each call uses the original intent
  and no explicit context. Compare each actual request to the offline
  capture. All 12 matched byte for byte and completed without technical
  errors. Only first-pass findings were evaluated.
- A separate 12-call development run also changed the instructions. That
  version displaced an explicit attachment near the request limit. We
  dropped the extra instructions, retained the original size limit and
  excluded that run from the reported results. The two experiments used
  24 live calls in total.
