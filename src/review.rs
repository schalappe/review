use crate::{
    codex,
    context::{self, Excerpt, lookup},
    git::{Scope, Search},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write;
use std::process::ExitCode;

const MAX_REQUEST_BYTES: usize = 256_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Side {
    Old,
    New,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Severity {
    Critical,
    Major,
}

#[derive(Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Finding {
    file: String,
    side: Side,
    line: usize,
    severity: Severity,
    title: String,
    trigger: String,
    introduced_by: String,
    impact: String,
    fix: String,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    verification: Option<Check>,
}

struct Patch {
    text: String,
    changed: HashSet<(Side, usize)>,
}

fn start(range: Option<&str>, prefix: char) -> Result<usize> {
    let range = range
        .and_then(|s| s.strip_prefix(prefix))
        .context("invalid diff range")?;
    Ok(range.split(',').next().unwrap_or_default().parse()?)
}

fn number_lines(diff: &str) -> Result<Patch> {
    let mut text = String::new();
    let mut changed = HashSet::new();
    let mut position = None;
    for line in diff.split_terminator('\n') {
        if let Some(header) = line.strip_prefix("@@ ") {
            let mut fields = header.split_whitespace();
            position = Some((start(fields.next(), '-')?, start(fields.next(), '+')?));
            writeln!(text, "{line}")?;
        } else if let Some((old, new)) = &mut position {
            if let Some(content) = line.strip_prefix('+') {
                changed.insert((Side::New, *new));
                writeln!(text, "+{new} {content}")?;
                *new += 1;
            } else if let Some(content) = line.strip_prefix('-') {
                changed.insert((Side::Old, *old));
                writeln!(text, "-{old} {content}")?;
                *old += 1;
            } else if line.starts_with(' ') {
                writeln!(text, "{line}")?;
                *old += 1;
                *new += 1;
            } else if line.starts_with('\\') {
                writeln!(text, "{line}")?;
            } else {
                anyhow::bail!("unexpected patch format");
            }
        }
    }
    Ok(Patch { text, changed })
}

#[derive(Serialize)]
struct Source {
    file: String,
    line: usize,
    end_line: usize,
    origin: &'static str,
}

#[derive(Serialize)]
struct Coverage {
    #[serde(skip_serializing_if = "Option::is_none")]
    related: Option<Search>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lookup: Option<Search>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    context: Vec<Source>,
    reviewed: Vec<String>,
    excluded: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    skipped: BTreeMap<String, String>,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Complete,
    Incomplete,
}

/// The review outcome, including coverage, verification results and recoverable errors.
#[derive(Serialize)]
pub struct Report {
    status: Status,
    #[serde(flatten)]
    scope: Scope,
    coverage: Coverage,
    findings: Vec<Finding>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    needs_test: Vec<Finding>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    refuted: Vec<Finding>,
    errors: Vec<String>,
}

impl Report {
    /// Return 2 for incomplete reviews, 1 for findings and 0 for a clean review.
    pub fn exit_code(&self) -> ExitCode {
        match self.status {
            Status::Incomplete => ExitCode::from(2),
            Status::Complete if self.findings.is_empty() => ExitCode::SUCCESS,
            Status::Complete => ExitCode::from(1),
        }
    }

    /// Print the human-readable review with coverage and finding locations.
    pub fn print(&self) {
        println!(
            "{} · {} file(s) reviewed · {} finding(s) · {}..{}",
            match self.status {
                Status::Complete => "Complete",
                Status::Incomplete => "Incomplete",
            },
            self.coverage.reviewed.len(),
            self.findings.len(),
            &self.scope.since.as_ref().unwrap_or(&self.scope.merge_base)[..10],
            &self.scope.head[..10]
        );
        if !self.needs_test.is_empty() || !self.refuted.is_empty() {
            println!(
                "{} need testing · {} refuted",
                self.needs_test.len(),
                self.refuted.len()
            );
        }
        for (stage, search) in [
            ("Related", &self.coverage.related),
            ("Verification", &self.coverage.lookup),
        ] {
            if let Some(search) = search
                && let Some(limit) = search.limit
            {
                eprintln!(
                    "{stage} context limited by {limit} after {} files ({} bytes)",
                    search.files, search.bytes
                );
            }
        }
        for source in &self.coverage.context {
            println!(
                "Context ({}) {:?}:{}-{}",
                source.origin, source.file, source.line, source.end_line
            );
        }
        for f in self
            .findings
            .iter()
            .chain(&self.needs_test)
            .chain(&self.refuted)
        {
            if let Some(check) = &f.verification {
                println!(
                    "\nStatic check ({:?}) · {}\n  Before: {}\n  After: {}",
                    check.verdict, check.reason, check.before, check.after
                );
            }
            println!(
                "\n{:?} · {}:{} ({:?}) · {}\n  Trigger: {}\n  Change: {}\n  Impact: {}\n  Fix: {}",
                f.severity,
                f.file,
                f.line,
                f.side,
                f.title,
                f.trigger,
                f.introduced_by,
                f.impact,
                f.fix
            );
        }
        for (path, reason) in &self.coverage.excluded {
            eprintln!("Excluded {path:?}: {reason}");
        }
        for (path, reason) in &self.coverage.skipped {
            eprintln!("Skipped {path:?}: {reason}");
        }
        for error in &self.errors {
            eprintln!("{error}");
        }
    }
}

fn read_finding(value: serde_json::Value, patches: &BTreeMap<String, Patch>) -> Result<Finding> {
    let f: Finding = serde_json::from_value(value)?;
    let patch = patches.get(&f.file).context("file outside the diff")?;
    ensure!(
        patch.changed.contains(&(f.side, f.line)),
        "citation outside changed lines in {:?}",
        f.file
    );
    ensure!(
        [&f.title, &f.trigger, &f.introduced_by, &f.impact, &f.fix]
            .iter()
            .all(|s| !s.trim().is_empty()),
        "blank finding field"
    );
    Ok(f)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    findings: Vec<serde_json::Value>,
}

fn collect_patches(
    scope: &Scope,
    args: &crate::Args,
    excluded: &mut BTreeMap<String, String>,
    skipped: &mut BTreeMap<String, String>,
    errors: &mut Vec<String>,
) -> Result<BTreeMap<String, Patch>> {
    let mut patches = BTreeMap::new();
    let changes = scope.changes()?;
    ensure!(!changes.is_empty(), "no committed changes to review");
    let mut size = 0;
    for change in changes {
        let path = change.path;
        if !args.path.is_empty()
            && !args
                .path
                .iter()
                .any(|pattern| crate::git::matches_prefix(&path, pattern))
        {
            skipped.insert(path, "outside --path".into());
            continue;
        }
        if args
            .exclude
            .iter()
            .any(|pattern| crate::git::matches_prefix(&path, pattern))
        {
            skipped.insert(path, "excluded by --exclude".into());
            continue;
        }
        if let Some(reason) = change.excluded {
            excluded.insert(path, reason.into());
            continue;
        }
        if !args.include_generated && crate::git::generated_artifact(&path) {
            skipped.insert(path, "generated file".into());
            continue;
        }
        let bytes = scope.patch(&path)?;
        size += bytes.len();
        ensure!(
            size <= MAX_REQUEST_BYTES,
            "diff exceeds {MAX_REQUEST_BYTES} bytes, no review submitted (use --path or --exclude to review in slices)"
        );
        let Ok(diff) = String::from_utf8(bytes) else {
            excluded.insert(path, "non-UTF-8 content".into());
            continue;
        };
        ensure!(
            diff.lines()
                .filter(|line| line.starts_with("diff --git "))
                .count()
                == 1,
            "ambiguous patch for {path:?}"
        );
        let patch = number_lines(&diff)?;
        if patch.changed.is_empty() {
            excluded.insert(path, "binary or metadata-only change".into());
        } else {
            if change.mode_changed {
                errors.push(format!(
                    "Executable bit change in {path:?} requires manual review"
                ));
            }
            patches.insert(path, patch);
        }
    }
    Ok(patches)
}

fn build_prompt(
    scope: &Scope,
    intent: &str,
    args: &crate::Args,
    patches: &BTreeMap<String, Patch>,
    excluded: &BTreeMap<String, String>,
    skipped: &BTreeMap<String, String>,
) -> Result<(serde_json::Value, Vec<Source>, Option<Search>)> {
    let mut sources = Vec::new();
    let contents: BTreeMap<_, _> = patches
        .iter()
        .map(|(path, p)| (path.as_str(), p.text.as_str()))
        .collect();
    let mut data = serde_json::json!({
        "intent": intent, "incremental": scope.since.is_some(),
        "review_criteria": scope.guide()?, "patches": contents, "excluded": excluded,
    });
    let instructions = include_str!("prompt.md");
    let mut skip: BTreeSet<_> = excluded
        .keys()
        .chain(skipped.keys())
        .map(String::as_str)
        .chain(["REVIEW.md"])
        .collect();
    let mut remaining = MAX_REQUEST_BYTES
        .checked_sub(instructions.len() + 1 + serde_json::to_vec(&data)?.len())
        .context("review input exceeds 256000 bytes, no review submitted")?;
    let mut context = Vec::new();
    let mut definitions = Vec::new();
    let mut attach = |origin: &'static str, entry: Excerpt| -> Result<()> {
        let (key, output) = if origin == "definition" {
            ("definitions", &mut definitions)
        } else {
            ("context", &mut context)
        };
        let overhead = if output.is_empty() {
            format!(",\"{key}\":[]").len()
        } else {
            1
        };
        let cost = serde_json::to_vec(&entry)?.len() + overhead;
        if cost > remaining {
            ensure!(
                origin != "explicit",
                "requested context exceeds review input limit, no review submitted"
            );
            return Ok(());
        }
        remaining -= cost;
        sources.push(Source {
            file: entry.file.clone(),
            line: entry.line,
            end_line: entry.line + entry.text.lines().count().saturating_sub(1),
            origin,
        });
        output.push(entry);
        Ok(())
    };
    for file in args.context.iter().collect::<BTreeSet<_>>() {
        ensure!(
            !excluded.contains_key(file),
            "excluded context file {file:?}"
        );
        let text = scope.context_file(file, MAX_REQUEST_BYTES)?.with_context(|| {
            format!("cannot attach {file:?} at head, check path, type, size and credential exclusions")
        })?;
        skip.insert(file.as_str());
        attach(
            "explicit",
            Excerpt {
                file: file.clone(),
                line: 1,
                text,
                contract_hint: None,
            },
        )?;
    }
    let mut related = None;
    if args.related {
        let (entries, search) = context::related(scope, &contents, &skip)?;
        related = Some(search);
        for entry in entries {
            attach("related", entry)?;
        }
    }
    if args.with_definitions {
        let files = contents
            .iter()
            .filter(|(p, _)| !args.context.iter().any(|f| f == **p))
            .map(|(&path, &patch)| (path, patch));
        for entry in context::excerpts(scope, files)? {
            attach("definition", entry)?;
        }
    }
    if !context.is_empty() {
        data["context"] = serde_json::to_value(context)?;
    }
    if !definitions.is_empty() {
        data["definitions"] = serde_json::to_value(definitions)?;
    }
    Ok((data, sources, related))
}

fn ask(
    instructions: &str,
    data: &serde_json::Value,
    schema: &str,
    model: Option<&str>,
) -> Result<String> {
    let prompt = format!("{instructions}\n{data}");
    ensure!(
        prompt.len() <= MAX_REQUEST_BYTES,
        "input exceeds {MAX_REQUEST_BYTES} bytes, no request submitted"
    );
    codex::run(&prompt, model, schema)
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Verdict {
    Supported,
    Refuted,
    NeedsTest,
}

#[derive(Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Check {
    index: usize,
    verdict: Verdict,
    #[serde(skip_serializing)]
    file: String,
    citation: String,
    before: String,
    after: String,
    reason: String,
    #[serde(default, skip_serializing)]
    missing: Vec<lookup::Request>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Audit {
    checks: Vec<Check>,
}

fn audit(
    data: &serde_json::Value,
    findings: &[&Finding],
    model: Option<&str>,
) -> Result<Vec<Check>> {
    let answer = ask(
        include_str!("verify.md"),
        data,
        include_str!("checks.json"),
        model,
    )?;
    let Audit { mut checks } =
        serde_json::from_str(&answer).context("invalid verification response")?;
    ensure!(
        checks.len() == findings.len(),
        "expected one check per finding"
    );
    checks.sort_by_key(|check| check.index);
    for (index, (check, f)) in checks.iter_mut().zip(findings).enumerate() {
        ensure!(
            index == check.index,
            "missing or repeated verification index {index}"
        );
        ensure!(
            [&check.before, &check.after, &check.reason]
                .iter()
                .all(|v| !v.trim().is_empty()),
            "empty verification field for finding {index}"
        );
        let prefix = match f.side {
            Side::New => '+',
            Side::Old => '-',
        };
        let marker = format!("{prefix}{}", f.line);
        ensure!(
            check.file == f.file && check.citation == marker,
            "incorrect verification location for finding {index}, expected {:?} {marker}",
            f.file
        );
        let numbered = format!("{marker} ");
        check.citation = data["patches"][&f.file]
            .as_str()
            .and_then(|patch| {
                patch
                    .split_terminator('\n')
                    .find(|line| line.starts_with(&numbered))
            })
            .context("missing changed line for verification")?
            .to_owned();
        ensure!(
            check.verdict != Verdict::Supported || check.before.trim() != check.after.trim(),
            "identical outcomes for supported finding {index}"
        );
    }
    Ok(checks)
}

fn follow_up(
    scope: &Scope,
    mut data: serde_json::Value,
    findings: &[&Finding],
    checks: &mut [Check],
    coverage: &mut Coverage,
    model: Option<&str>,
) -> Result<()> {
    if !checks
        .iter()
        .any(|c| c.verdict == Verdict::NeedsTest && !c.missing.is_empty())
    {
        return Ok(());
    }
    let visible = lookup::Visible::from_input(&data);
    let mut requests = Vec::new();
    for slot in 0..6 {
        for check in checks.iter().filter(|c| c.verdict == Verdict::NeedsTest) {
            if let Some(request) = check.missing.get(slot)
                && requests.len() < 8
                && !requests.contains(&request)
                && visible.accepts(request)
            {
                requests.push(request);
            }
        }
    }
    if requests.is_empty() {
        return Ok(());
    }
    let skip = coverage
        .excluded
        .keys()
        .chain(coverage.skipped.keys())
        .map(String::as_str)
        .chain(["REVIEW.md"])
        .collect();
    let (entries, search) = lookup::resolve(scope, &skip, &visible, &requests)?;
    coverage.lookup = Some(search);
    data.as_object_mut().unwrap().remove("lookup_available");
    data["evidence"] = serde_json::json!([]);
    let mut budget = MAX_REQUEST_BYTES
        .saturating_sub(include_str!("verify.md").len() + 1 + serde_json::to_vec(&data)?.len());
    let mut selected = Vec::new();
    let mut evidence = Vec::<Excerpt>::new();
    let mut callees = Vec::new();
    let mut attach = |entry: Excerpt| -> Result<bool> {
        if evidence
            .iter()
            .any(|e| e.file == entry.file && e.line == entry.line && e.text == entry.text)
        {
            return Ok(true);
        }
        let cost = serde_json::to_vec(&entry)?.len() + 1;
        if cost > budget || evidence.len() >= 12 {
            return Ok(false);
        }
        budget -= cost;
        evidence.push(entry);
        Ok(true)
    };
    for (request, matched) in requests.into_iter().zip(entries) {
        if let Some(found) = matched
            && attach(found.primary)?
        {
            selected.push(request);
            callees.extend(found.callees);
        }
    }
    for entry in callees {
        attach(entry)?;
    }
    if evidence.is_empty() {
        return Ok(());
    }
    let pending: Vec<_> = checks
        .iter()
        .filter(|c| {
            c.verdict == Verdict::NeedsTest
                && c.missing.iter().take(6).any(|r| selected.contains(&r))
        })
        .map(|c| c.index)
        .collect();
    let subset: Vec<_> = pending.iter().map(|&i| findings[i]).collect();
    data["candidates"] = serde_json::to_value(&subset)?;
    data["evidence"] = serde_json::to_value(&evidence)?;
    coverage
        .context
        .extend(evidence.into_iter().map(|entry| Source {
            file: entry.file,
            line: entry.line,
            end_line: entry.line + entry.text.lines().count() - 1,
            origin: "verification",
        }));
    let updated = audit(&data, &subset, model)?;
    for (index, mut check) in pending.into_iter().zip(updated) {
        check.index = index;
        checks[index] = check;
    }
    Ok(())
}

/// Review eligible patches and optionally verify findings before computing the final status.
pub fn run(scope: Scope, intent: &str, args: &crate::Args) -> Result<Report> {
    let mut errors = Vec::new();
    let mut excluded = BTreeMap::new();
    let mut skipped = BTreeMap::new();
    let patches = collect_patches(&scope, args, &mut excluded, &mut skipped, &mut errors)?;
    let mut findings = Vec::new();
    let mut needs_test = Vec::new();
    let mut refuted = Vec::new();
    let mut coverage = Coverage {
        related: None,
        lookup: None,
        context: Vec::new(),
        reviewed: patches.keys().cloned().collect(),
        excluded,
        skipped,
    };
    if !patches.is_empty() {
        let mut data;
        (data, coverage.context, coverage.related) = build_prompt(
            &scope,
            intent,
            args,
            &patches,
            &coverage.excluded,
            &coverage.skipped,
        )?;
        let answer = ask(
            include_str!("prompt.md"),
            &data,
            include_str!("schema.json"),
            args.model.as_deref(),
        )?;
        let response: Response = serde_json::from_str(&answer).context("invalid Codex response")?;
        for (index, item) in response.findings.into_iter().enumerate() {
            match read_finding(item, &patches) {
                Ok(f) if !findings.contains(&f) => findings.push(f),
                Ok(_) => (),
                Err(e) => errors.push(format!("Invalid finding {}: {e}", index + 1)),
            }
        }
        if args.verify && !findings.is_empty() {
            let candidates: Vec<_> = findings.iter().collect();
            data["candidates"] = serde_json::to_value(&candidates)?;
            if args.related {
                data["lookup_available"] = true.into();
            }
            match audit(&data, &candidates, args.model.as_deref()) {
                Ok(mut checks) => {
                    if args.related
                        && let Err(error) = follow_up(
                            &scope,
                            data,
                            &candidates,
                            &mut checks,
                            &mut coverage,
                            args.model.as_deref(),
                        )
                    {
                        errors.push(format!("Evidence lookup or follow-up failed, original checks retained: {error:#}"));
                    }
                    for (mut finding, check) in
                        std::mem::take(&mut findings).into_iter().zip(checks)
                    {
                        let group = match check.verdict {
                            Verdict::Supported => &mut findings,
                            Verdict::Refuted => &mut refuted,
                            Verdict::NeedsTest => &mut needs_test,
                        };
                        finding.verification = Some(check);
                        group.push(finding);
                    }
                }
                Err(error) => errors.push(format!(
                    "Verification failed, original findings retained: {error:#}"
                )),
            }
        }
    }
    Ok(Report {
        status: if coverage.excluded.is_empty() && errors.is_empty() && needs_test.is_empty() {
            Status::Complete
        } else {
            Status::Incomplete
        },
        scope,
        coverage,
        findings,
        needs_test,
        refuted,
        errors,
    })
}
