use super::contracts::accesses;
use super::peers::{added, code_line, excerpt, hunk_range, method, name};
use super::{ContractHint, Excerpt, words};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Default)]
struct Link {
    builder: Option<Excerpt>,
    assertion: Option<Excerpt>,
}

/// Trace changed values to producers, assertions and local dispatch conditions.
#[derive(Default)]
pub(super) struct Flow<'a> {
    pub local: BTreeSet<&'a str>,
    pub terms: BTreeSet<&'a str>,
    tokens: BTreeSet<(&'a str, &'a str, &'a str)>,
    fields: BTreeMap<(&'a str, &'a str, &'a str), Link>,
    methods: BTreeMap<&'a str, BTreeSet<&'a str>>,
    local_context: Vec<Excerpt>,
    writer: Option<Excerpt>,
}

fn language(file: &str) -> &str {
    match Path::new(file)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
    {
        "tsx" | "jsx" | "ts" => "js",
        ext => ext,
    }
}

fn invokes(line: &str, op: &str, local: bool) -> bool {
    let line = line.split_once("//").map_or(line, |(s, _)| s);
    let line = line.split_once('#').map_or(line, |(s, _)| s);
    line.match_indices('(').any(|(i, _)| {
        let Some(prefix) = line[..i].trim_end().strip_suffix(op) else {
            return false;
        };
        !prefix.ends_with(|c: char| c.is_alphanumeric() || c == '_')
            && (!local || !prefix.ends_with("::"))
            && (!local
                || !prefix.ends_with('.')
                || prefix.ends_with("self.")
                || prefix.ends_with("this."))
    })
}

impl<'a> Flow<'a> {
    /// Check whether there are any local files or terms to trace.
    pub fn is_empty(&self) -> bool {
        self.local.is_empty() && self.terms.is_empty()
    }

    /// Record operations and field references associated with additions in this hunk.
    pub fn collect(&mut self, file: &'a str, hunk: &'a str) {
        let header = hunk.lines().next().unwrap_or_default();
        let edits = hunk
            .lines()
            .skip(1)
            .filter(|l| l.len() <= 3200)
            .filter_map(added);
        if !header.trim_start_matches("@@ ").starts_with("-0,0 ") && edits.clone().next().is_some()
        {
            self.local.insert(file);
        }
        let mut tag = None;
        let mut operation = header.rsplit_once("@@ ").and_then(|(_, s)| method(s));
        let changed: BTreeSet<_> = edits.flat_map(|(_, s)| words(s)).collect();
        for line in hunk
            .lines()
            .skip(1)
            .filter(|l| l.len() <= 3200 && !l.starts_with('-'))
        {
            let edit = added(line);
            let code = edit.map_or(line, |(_, s)| s).trim_start();
            if !code_line(code) {
                continue;
            }
            if let Some(rest) = code
                .strip_prefix("when ")
                .or_else(|| code.strip_prefix("case "))
            {
                tag = name(rest.trim_start_matches([':', '"', '\'']));
            }
            if self.tokens.len() < 16
                && let Some(tag) = tag
                && let Some((lhs, rhs)) = code.split_once(" = ")
                && [".shift", ".pop", ".popleft", ".dequeue"]
                    .iter()
                    .any(|op| rhs.contains(op))
                && let Some(slot) = lhs.split_whitespace().next_back()
                && slot.len() >= 4
                && tag.len() >= 4
                && changed.contains(slot)
            {
                self.tokens.insert((file, tag, slot));
                self.terms.insert(tag);
            }
            if let Some(op) = method(code) {
                operation = Some(op);
            }
            if edit.is_none() || code.is_empty() {
                continue;
            }
            if let Some(op) = operation
                && op.len() >= 4
            {
                let ops = self.methods.entry(file).or_default();
                if ops.len() < 32 {
                    ops.insert(op);
                }
            }
            for (receiver, field, tail) in accesses(code) {
                if self.fields.len() < 32
                    && !tail.starts_with(['(', '='])
                    && (field.contains('_') || field.chars().skip(1).any(char::is_uppercase))
                {
                    self.fields.entry((file, receiver, field)).or_default();
                    self.terms.insert(field);
                }
            }
        }
    }

    /// Search a head file for callers, writers and assertions linked to the edits.
    pub fn visit(&mut self, file: &str, source: &str, names: &BTreeSet<&str>, patch: Option<&str>) {
        if let Some(patch) = patch {
            if self.local_context.is_empty() && self.local.contains(file) {
                self.local_context = local_context(file, source, patch);
            }
            return;
        }
        if names.is_disjoint(&self.terms) {
            return;
        }
        let lines: Vec<_> = source.lines().collect();
        for &(path, tag, slot) in &self.tokens {
            if self.writer.is_some()
                || !names.contains(tag)
                || language(file) != language(path)
                || !source.contains(slot)
            {
                continue;
            }
            for (i, line) in lines.iter().enumerate() {
                if !code_line(line) || !words(line).any(|w| w == tag) {
                    continue;
                }
                let Some(sink) = push(line, tag) else {
                    continue;
                };
                if lines.get(i + 1).and_then(|s| push(s, slot)) == Some(sink) {
                    self.writer =
                        excerpt(file, &lines, i.saturating_sub(9), ContractHint::Producer);
                    break;
                }
            }
        }
        for (&(path, receiver, field), link) in &mut self.fields {
            if !names.contains(field) || language(file) != language(path) {
                continue;
            }
            let Some(ops) = self.methods.get(path) else {
                continue;
            };
            for (i, line) in lines.iter().enumerate() {
                if link.builder.is_some() && link.assertion.is_some() {
                    break;
                }
                if !code_line(line) || !line.contains(field) {
                    continue;
                }
                let assertion = line.contains("expect(")
                    || line.contains("assert")
                    || line.contains("require.");
                if link.assertion.is_none()
                    && assertion
                    && accesses(line).any(|(obj, key, _)| obj == receiver && key == field)
                {
                    link.assertion =
                        excerpt(file, &lines, i.saturating_sub(8), ContractHint::Assertion);
                }
                if link.builder.is_some()
                    || !line
                        .trim_start()
                        .strip_prefix(field)
                        .is_some_and(|s| s.trim_start().starts_with(':'))
                {
                    continue;
                }
                let start = i.saturating_sub(12);
                if let Some(at) = (start..i)
                    .rev()
                    .find(|&j| code_line(lines[j]) && method(lines[j]).is_some())
                    && lines[at + 1..i]
                        .iter()
                        .any(|s| code_line(s) && ops.iter().any(|op| invokes(s, op, false)))
                {
                    link.builder = excerpt(file, &lines, at, ContractHint::Producer);
                }
            }
        }
    }

    /// Prefer a producer with a matching assertion and include the local calling context.
    pub fn select(self) -> impl Iterator<Item = Excerpt> {
        let link = self
            .fields
            .into_values()
            .filter(|l| l.builder.is_some())
            .max_by_key(|l| l.assertion.is_some())
            .unwrap_or_default();
        self.writer
            .into_iter()
            .chain(link.builder)
            .chain(link.assertion)
            .chain(self.local_context)
    }
}

fn push<'a>(line: &'a str, value: &str) -> Option<&'a str> {
    let line = line.trim();
    let (sink, arg) = line
        .split_once(" << ")
        .or_else(|| line.split_once(".push("))
        .or_else(|| line.split_once(".append("))?;
    (name(arg.trim_start_matches([':', '"', '\'']))? == value).then_some(sink)
}

struct Routine<'a> {
    name: &'a str,
    start: usize,
    end: usize,
}

fn caller<'a>(
    lines: &[&str],
    routines: &'a [Routine],
    op: &str,
) -> Option<(&'a Routine<'a>, usize)> {
    routines.iter().filter(|r| r.name != op).find_map(|r| {
        (r.start + 1..r.end)
            .find(|&i| code_line(lines[i]) && invokes(lines[i], op, true))
            .map(|at| (r, at))
    })
}

fn guarded<'a>(header: &[&str], edits: impl Iterator<Item = &'a str>) -> bool {
    let Some((_, args)) = header[0].split_once('(') else {
        return false;
    };
    let names: BTreeSet<_> = words(args.split(')').next().unwrap_or_default())
        .filter(|&w| !matches!(w, "self" | "this"))
        .collect();
    let shared: BTreeSet<_> = edits
        .flat_map(words)
        .filter(|w| names.contains(w))
        .collect();
    !shared.is_empty()
        && header[1..].iter().any(|line| {
            let line = line.trim_start();
            (line.starts_with("if ") || line.starts_with("if(") || line.starts_with("guard "))
                && words(line).any(|w| shared.contains(w))
        })
}

/// Follow the changing argument and up to two local callers to the dispatch guard.
fn local_context(file: &str, source: &str, patch: &str) -> Vec<Excerpt> {
    let lines: Vec<_> = source.lines().collect();
    let edits: BTreeSet<_> = patch.lines().filter_map(added).map(|(n, _)| n).collect();
    let visible: Vec<_> = patch.lines().filter_map(hunk_range).collect();
    let mut routines = Vec::new();
    let mut entry = None;
    let mut end = 0;
    for (i, line) in lines.iter().enumerate() {
        if i < end || !code_line(line) {
            continue;
        }
        let Some(op) = method(line) else { continue };
        if line.contains("=>") || line.contains("function(") {
            continue;
        }
        let python =
            line.trim_start().starts_with("def ") || line.trim_start().starts_with("async def ");
        let indent = line.len() - line.trim_start().len();
        end = i + 1;
        while end < lines.len() {
            let next = lines[end];
            let code = next.trim_start();
            if !code.is_empty()
                && next.len() - code.len() <= indent
                && (code.starts_with('}')
                    || (python && !code.starts_with(')'))
                    || method(next).is_some()
                    || line.trim_end().ends_with(':'))
            {
                break;
            }
            end += 1;
        }
        routines.push(Routine {
            name: op,
            start: i,
            end,
        });
    }
    for r in &routines {
        let Some(&edit) = edits.range(r.start + 1..=r.end).next() else {
            continue;
        };
        let python_method = lines[r.start].contains("(self") || lines[r.start].contains("(cls");
        let Some(call) = (r.start + 1..r.end).find(|&i| {
            let code = lines[i].trim_start();
            code_line(code)
                && !code.starts_with(">>>")
                && (!python_method || code.contains("self.") || code.contains("cls."))
                && invokes(code, r.name, true)
        }) else {
            if entry.is_none()
                && edit > r.start + 18
                && !visible.iter().any(|v| v.contains(&(r.start + 1)))
                && guarded(
                    &lines[r.start..r.start + 18],
                    edits.range(edit..=r.end).map(|&n| lines[n - 1]),
                )
            {
                entry = excerpt(file, &lines, r.start, ContractHint::Entry);
            }
            continue;
        };
        if visible
            .iter()
            .any(|v| v.contains(&(r.start + 1)) && v.contains(&(call + 1)))
        {
            continue;
        }
        let mut starts = vec![
            (r.start, r.end),
            (call.saturating_sub(5).max(r.start), r.end),
        ];
        if let Some((wrapper, at)) = caller(&lines, &routines, r.name) {
            starts.push((at.saturating_sub(10).max(wrapper.start), wrapper.end));
            if let Some((outer, dispatch)) = caller(&lines, &routines, wrapper.name) {
                starts.push((outer.start, outer.end));
                starts.push((dispatch.saturating_sub(5).max(outer.start), outer.end));
            }
            starts.push((wrapper.start, wrapper.end));
        }
        if let Some(range) = visible.iter().find(|range| range.contains(&edit)) {
            starts.insert(2, (range.start.saturating_sub(19).max(r.start), r.end));
        }
        let mut entries: Vec<Excerpt> = Vec::new();
        for (mut start, mut stop) in starts {
            stop = stop.min(start + 18);
            for prior in &entries {
                let left = prior.line - 1;
                let right = left + prior.text.split('\n').count();
                if left <= start {
                    start = start.max(right);
                } else {
                    stop = stop.min(left);
                }
            }
            if start < stop
                && let Some(e) = excerpt(file, &lines[..stop], start, ContractHint::Recursion)
                && !visible.iter().any(|v| {
                    v.contains(&e.line) && v.contains(&(e.line + e.text.lines().count() - 1))
                })
            {
                entries.push(e);
            }
        }
        return entries;
    }
    entry.into_iter().collect()
}
