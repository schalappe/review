use super::{ContractHint, Excerpt, contracts::accesses};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Default)]
struct Fields<'a> {
    receiver: &'a str,
    reads: BTreeSet<&'a str>,
    writes: BTreeSet<&'a str>,
    changed_write: bool,
}

/// Find alternate implementations, initializers and methods that share state with an edit.
#[derive(Default)]
pub(super) struct Peers<'a> {
    state: BTreeMap<&'a str, Vec<Fields<'a>>>,
    variants: BTreeSet<(&'a str, &'a str, &'a str)>,
    operations: BTreeSet<(&'a str, Implementation<'a>, &'a str)>,
    pub terms: BTreeSet<&'a str>,
    methods: Vec<(usize, Vec<Excerpt>)>,
    implementations: Vec<Vec<Excerpt>>,
    defaults: BTreeMap<(String, String, String), Vec<Excerpt>>,
}

/// Skip long lines and common comment prefixes when scanning for code.
pub(super) fn code_line(line: &str) -> bool {
    let code = line.trim_start();
    line.len() <= 3200
        && !code.starts_with("//")
        && !code.starts_with('#')
        && !code.starts_with("/*")
}

fn assignment(tail: &str) -> Option<&str> {
    let rhs = tail.strip_prefix('=')?;
    (!rhs.starts_with(['=', '>'])).then(|| rhs.trim_start())
}

/// Split a numbered addition into its head line number and source text.
pub(super) fn added(line: &str) -> Option<(usize, &str)> {
    let (n, code) = line.strip_prefix('+')?.split_once(' ')?;
    Some((n.parse().ok()?, code))
}

/// Read the half-open range of head line numbers from a unified diff header.
pub(super) fn hunk_range(line: &str) -> Option<std::ops::Range<usize>> {
    let range = line
        .strip_prefix("@@ ")?
        .split_whitespace()
        .nth(1)?
        .strip_prefix('+')?;
    let (start, count) = range.split_once(',').unwrap_or((range, "1"));
    let start = start.parse::<usize>().ok()?;
    Some(start..start.checked_add(count.parse().ok()?)?)
}

fn quoted(text: &str) -> Option<&str> {
    let s = text.trim_start();
    let quote = s.chars().next()?;
    if !matches!(quote, '"' | '\'') {
        return None;
    }
    let end = s[1..].find(quote)? + 2;
    (3..=80).contains(&end).then_some(&s[..end])
}

/// Read a leading identifier within the symbol length limit.
pub(super) fn name(s: &str) -> Option<&str> {
    let id = s
        .trim_start()
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .next()?;
    (!id.is_empty() && id.len() <= 80).then_some(id)
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Implementation<'a> {
    base: &'a str,
    concrete: &'a str,
}

fn contract(line: &str) -> Option<Implementation<'_>> {
    let line = line.trim_start();
    if let Some(head) = line.strip_prefix("impl")
        && let Some((head, concrete)) = head.split_once(" for ")
    {
        let base = if head.starts_with('<') {
            head.split_once('>')?.1
        } else {
            head
        };
        return Some(Implementation {
            base: name(base.rsplit("::").next()?)?,
            concrete: name(concrete)?,
        });
    }
    let class = line.split_once("class ")?.1;
    let (_, base) = class
        .split_once(" implements ")
        .or_else(|| class.split_once(" extends "))
        .or_else(|| class.split_once('('))?;
    Some(Implementation {
        base: name(base)?,
        concrete: name(class)?,
    })
}

/// Extract a method name from a supported declaration.
pub(super) fn method(line: &str) -> Option<&str> {
    let (prefix, _) = line.split_once('(')?;
    let prefix = prefix.trim();
    let mut tokens = prefix.split_whitespace();
    while let Some(token) = tokens.next() {
        if matches!(token, "fn" | "def" | "function" | "func") {
            return name(tokens.next()?);
        }
    }
    if line.trim_end().ends_with('{') && !prefix.contains(['.', '=', ':', '!']) {
        let id = prefix.split_whitespace().next_back()?;
        if !matches!(id, "if" | "while" | "switch" | "for" | "catch" | "match") {
            return name(id);
        }
    }
    None
}

impl<'a> Peers<'a> {
    /// Check whether any state or search terms remain to match.
    pub fn is_empty(&self) -> bool {
        self.state.is_empty() && self.terms.is_empty()
    }

    /// Check whether the changed file itself may contain relevant peer code.
    pub fn needs_file(&self, file: &str) -> bool {
        self.state.contains_key(file)
            || self.operations.iter().any(|(path, _, _)| *path == file)
            || self.variants.iter().any(|(path, _, _)| *path == file)
    }

    /// Group field accesses by routine and record variants and implementations from the hunk.
    pub fn collect(&mut self, file: &'a str, hunk: &'a str) {
        let mut groups = BTreeMap::<_, Fields>::new();
        let mut owner = None;
        let mut operation = None;
        let mut routine = 0;
        for (i, line) in hunk.lines().enumerate() {
            if line.len() > 3200 || (i > 0 && line.starts_with('-')) {
                continue;
            }
            let edit = added(line);
            let code = if i == 0 {
                line.rsplit_once("@@ ").map_or("", |(_, s)| s)
            } else {
                edit.map_or(line, |(_, s)| s)
            };
            let code = code.trim_start();
            if !code_line(code) {
                continue;
            }
            if code.starts_with("impl") || code.starts_with("class ") || code.contains(" class ") {
                owner = contract(code);
                operation = None;
            }
            if let Some(id) = method(code) {
                routine += 1;
                operation = Some(id);
            }
            if edit.is_some()
                && self.operations.len() < 32
                && let (Some(binding), Some(op)) = (owner, operation)
                && binding.base.len() >= 4
            {
                self.operations.insert((file, binding, op));
                self.terms.insert(binding.base);
            }
            for (receiver, field, tail) in accesses(code)
                .filter(|(_, _, s)| !s.starts_with('('))
                .take(16)
            {
                if groups.len() >= 16 && !groups.contains_key(&(routine, receiver)) {
                    continue;
                }
                let group = groups.entry((routine, receiver)).or_default();
                group.receiver = receiver;
                if assignment(tail).is_some() {
                    group.writes.insert(field);
                    group.changed_write |= edit.is_some();
                } else if edit.is_some() {
                    if field.chars().any(char::is_lowercase) {
                        group.reads.insert(field);
                    }
                    if (tail.starts_with("==") || tail.starts_with("!="))
                        && self.variants.len() < 32
                    {
                        self.variants.insert((file, receiver, field));
                        self.terms.insert(field);
                    }
                }
            }
        }
        for group in groups.into_values() {
            if group.reads.len() >= 2 || group.changed_write && group.writes.len() >= 2 {
                let profiles = self.state.entry(file).or_default();
                if profiles.len() < 32 {
                    profiles.push(group);
                }
            }
        }
    }

    /// Find peer code in the head file while accounting for lines covered by its patch.
    pub fn visit(&mut self, file: &str, source: &str, names: &BTreeSet<&str>, patch: Option<&str>) {
        if patch.is_none() && self.terms.is_disjoint(names) {
            return;
        }
        let lines: Vec<_> = source.lines().collect();
        let changed: BTreeSet<_> = patch
            .into_iter()
            .flat_map(str::lines)
            .filter_map(added)
            .map(|(n, _)| n)
            .collect();
        let visible: Vec<_> = patch
            .into_iter()
            .flat_map(str::lines)
            .filter_map(hunk_range)
            .collect();
        self.find_defaults(file, &lines, names, &changed);
        let operations: BTreeSet<_> = self
            .operations
            .iter()
            .filter(|(path, binding, _)| {
                names.contains(binding.base)
                    && Path::new(path).extension() == Path::new(file).extension()
            })
            .map(|&(_, base, op)| (base, op))
            .collect();
        let state = self.state.get(file).map_or(&[][..], Vec::as_slice);
        if state.is_empty() && operations.is_empty() {
            return;
        }
        let mut owner = None;
        let mut end = 0;
        for (i, &line) in lines.iter().enumerate() {
            if i < end || !code_line(line) {
                continue;
            }
            let indent = line.len() - line.trim_start().len();
            if let Some(base) = contract(line) {
                owner = Some((i, indent, base));
            } else if !matches!(line.trim(), "" | "where" | "{")
                && owner.is_some_and(|(_, level, _)| indent <= level)
            {
                owner = None;
            }
            let Some(op) = method(line) else { continue };
            end = i + 1;
            while end < lines.len() {
                let next = lines[end];
                let trimmed = next.trim_start();
                if !trimmed.is_empty()
                    && next.len() - trimmed.len() <= indent
                    && !matches!(trimmed, "where" | "{")
                {
                    end += usize::from(trimmed == "}");
                    break;
                }
                end += 1;
            }
            while end > i + 1 && lines[end - 1].trim().is_empty() {
                end -= 1;
            }
            if changed.range(i + 1..=end).next().is_some()
                || visible
                    .iter()
                    .any(|range| range.contains(&(i + 1)) && range.contains(&end))
            {
                continue;
            }
            let start = owner.map_or(i, |(at, _, _)| {
                if i - at < 6 && changed.range(at + 1..i + 1).next().is_none() {
                    at
                } else {
                    i
                }
            });
            if !state.is_empty()
                && let Some((score, entries)) = state_evidence(file, &lines, start, i, end, state)
            {
                self.methods.push((score, entries));
                self.methods
                    .sort_by_key(|(score, _)| std::cmp::Reverse(*score));
                self.methods.truncate(2);
            } else if let Some((_, _, candidate)) = owner
                && operations.iter().any(|(binding, method)| {
                    *method == op
                        && binding.base == candidate.base
                        && binding.concrete != candidate.concrete
                })
                && self.implementations.len() < 2
                && let Some(entries) =
                    passage(file, &lines[..end], start, ContractHint::Implementation)
            {
                self.implementations.push(entries);
            }
        }
    }

    fn find_defaults(
        &mut self,
        file: &str,
        lines: &[&str],
        names: &BTreeSet<&str>,
        changed: &BTreeSet<usize>,
    ) {
        let wanted: BTreeSet<_> = self
            .variants
            .iter()
            .filter(|(path, _, field)| {
                names.contains(field)
                    && Path::new(path).parent() == Path::new(file).parent()
                    && Path::new(path).extension() == Path::new(file).extension()
            })
            .map(|&(_, r, f)| (r, f))
            .collect();
        if wanted.is_empty() {
            return;
        }
        let code = lines.iter().enumerate().filter(|(_, s)| code_line(s));
        let mut handlers = BTreeMap::new();
        for (i, line) in code.clone() {
            if let Some((_, rhs)) = line.split_once("==")
                && let Some(value) = quoted(rhs.trim_start_matches('='))
            {
                handlers.entry(value).or_insert(i);
            }
        }
        for (i, line) in code {
            for (r, f, tail) in accesses(line) {
                if !wanted.contains(&(r, f)) || changed.contains(&(i + 1)) {
                    continue;
                }
                let Some(rhs) = assignment(tail) else {
                    continue;
                };
                let Some(value) = quoted(rhs) else { continue };
                if !matches!(rhs[value.len()..].trim(), "" | ";") {
                    continue;
                }
                let key = (r.to_owned(), f.to_owned(), value.to_owned());
                let handler = handlers.get(value);
                if let Some(old) = self.defaults.get(&key) {
                    if old.len() == 2 || handler.is_none() {
                        continue;
                    }
                } else if self.defaults.len() >= 32 {
                    continue;
                }
                let Some(entry) = excerpt(file, lines, i.saturating_sub(10), ContractHint::Variant)
                else {
                    continue;
                };
                if changed
                    .range(entry.line..entry.line + entry.text.lines().count())
                    .next()
                    .is_some()
                {
                    continue;
                }
                let mut pair = vec![entry];
                if let Some(&at) = handler
                    && let Some(handler) =
                        excerpt(file, lines, at.saturating_sub(3), ContractHint::Variant)
                    && changed
                        .range(handler.line..handler.line + handler.text.lines().count())
                        .next()
                        .is_none()
                    && !super::overlaps(&handler, &pair)
                {
                    pair.push(handler);
                }
                if pair.len() == 2 || !self.defaults.contains_key(&key) {
                    self.defaults.insert(key, pair);
                }
            }
        }
    }

    /// Interleave evidence groups so a single kind of match cannot take all the first slots.
    pub fn select(self) -> impl Iterator<Item = Vec<Excerpt>> {
        let mut defaults: Vec<_> = self.defaults.into_values().collect();
        defaults.sort_by_key(|pair| std::cmp::Reverse(pair.len()));
        let mut methods = self.methods.into_iter().map(|(_, entries)| entries);
        let mut implementations = self.implementations.into_iter();
        methods
            .next()
            .into_iter()
            .chain(defaults.into_iter().take(2))
            .chain(implementations.next())
            .chain(methods)
            .chain(implementations)
    }
}

/// Rank only the part of the method that fits in the request.
fn state_evidence(
    file: &str,
    lines: &[&str],
    start: usize,
    method: usize,
    end: usize,
    state: &[Fields],
) -> Option<(usize, Vec<Excerpt>)> {
    let mut at = start;
    let mut best = None;
    loop {
        let stop = (at + 36).min(end);
        if let Some((score, hint)) = shared(&lines[at.max(method)..stop], state)
            && best.as_ref().is_none_or(|(n, _)| score > *n)
            && let Some(entries) = passage(file, &lines[..stop], at, hint)
        {
            best = Some((score, entries));
        }
        if stop == end {
            return best;
        }
        at += 18;
    }
}

fn passage(file: &str, lines: &[&str], start: usize, hint: ContractHint) -> Option<Vec<Excerpt>> {
    let lines = &lines[..lines.len().min(start + 36)];
    let end = start
        + lines[start..]
            .iter()
            .rposition(|line| !line.trim().is_empty())?
        + 1;
    (start..end)
        .step_by(18)
        .take(2)
        .map(|at| excerpt(file, &lines[..end], at, hint))
        .collect()
}

fn shared(lines: &[&str], state: &[Fields]) -> Option<(usize, ContractHint)> {
    let mut best = None;
    let mut fields = BTreeMap::<_, Fields>::new();
    for (receiver, field, tail) in lines
        .iter()
        .filter(|l| code_line(l))
        .flat_map(|s| accesses(s))
    {
        if tail.starts_with('(') {
            continue;
        }
        let seen = fields.entry(receiver).or_default();
        seen.reads.insert(field);
        if assignment(tail).is_some() {
            seen.writes.insert(field);
        }
    }
    for (receiver, seen) in fields {
        for group in state {
            let writes = group.writes.intersection(&seen.writes).count();
            let reads = group.reads.intersection(&seen.reads).count();
            let (score, hint) = if group.changed_write && writes >= 2 {
                (writes + 4, ContractHint::Initialization)
            } else if receiver == group.receiver && reads >= 2 {
                (
                    reads + group.reads.intersection(&seen.writes).count(),
                    ContractHint::SharedState,
                )
            } else {
                continue;
            };
            if best.is_none_or(|(n, _)| score > n) {
                best = Some((score, hint));
            }
        }
    }
    best
}

/// Build a bounded passage beginning at the selected source line.
pub(super) fn excerpt(
    file: &str,
    lines: &[&str],
    start: usize,
    hint: ContractHint,
) -> Option<Excerpt> {
    let text = lines[start..lines.len().min(start + 18)].join("\n");
    (text.len() <= 3200 && !text.trim().is_empty()).then(|| Excerpt {
        file: file.to_owned(),
        line: start + 1,
        text,
        contract_hint: Some(hint),
    })
}
