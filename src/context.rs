mod contracts;
mod flow;
pub mod lookup;
mod peers;

use crate::git::{Scope, Search};
use anyhow::Result;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// Describe how an excerpt may constrain the behavior of the edited code.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ContractHint {
    Field,
    Inheritance,
    Guide,
    Message,
    Variant,
    Implementation,
    Initialization,
    SharedState,
    Producer,
    Recursion,
    Entry,
    Assertion,
}

/// A passage from the head revision with its one-based starting line.
#[derive(Serialize)]
pub struct Excerpt {
    pub file: String,
    pub line: usize,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract_hint: Option<ContractHint>,
}

fn calls(line: &str) -> impl Iterator<Item = &str> {
    line.match_indices('(').filter_map(|(i, _)| {
        let name = line[..i]
            .trim_end()
            .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .next()?;
        ((7..=64).contains(&name.len()) && name.starts_with(|c: char| c.is_ascii_alphabetic()))
            .then_some(name)
    })
}

fn declaration(line: &str, names: &BTreeSet<&str>) -> bool {
    let line = line.trim_start();
    let prefix = line.split('(').next().unwrap_or_default();
    let Some(name) = calls(line).next() else {
        return false;
    };
    let mut words = prefix.split_whitespace();
    matches!(
        words.next(),
        Some(
            "export"
                | "async"
                | "function"
                | "def"
                | "pub"
                | "fn"
                | "public"
                | "protected"
                | "private"
                | "static"
        )
    ) && words.next().is_some()
        && prefix.trim_end().ends_with(name)
        && names.contains(name)
        && !prefix.contains(['=', '.'])
}

/// Supply bounded definition candidates, leaving resolution of overloads to the reviewer.
pub fn excerpts<'a>(
    scope: &Scope,
    patches: impl Iterator<Item = (&'a str, &'a str)>,
) -> Result<Vec<Excerpt>> {
    let mut output = Vec::new();
    for (path, patch) in patches {
        if !matches!(
            path.rsplit_once('.'),
            Some((_, "java" | "ts" | "tsx" | "js" | "jsx" | "py" | "rs"))
        ) {
            continue;
        }
        let mut names = BTreeSet::new();
        let mut previous = ["", ""];
        for line in patch.lines() {
            if line.starts_with('+') {
                for source in [line, previous[0], previous[1]] {
                    names.extend(calls(source).take(12 - names.len()));
                }
            }
            if line.starts_with(['+', ' ']) {
                previous = [line, previous[0]];
            } else if line.starts_with("@@ ") {
                previous = ["", ""];
            }
        }
        if names.is_empty() {
            continue;
        }
        let Some(content) = scope.context_file(path, 1_000_000)? else {
            continue;
        };
        let lines: Vec<_> = content.lines().collect();
        let mut next = 0;
        for (i, line) in lines.iter().enumerate() {
            if i < next || !declaration(line, &names) || patch.contains(*line) {
                continue;
            }
            let indent = line.len() - line.trim_start().len();
            next = (i + 1..(i + 22).min(lines.len()))
                .find(|&j| {
                    let trimmed = lines[j].trim_start();
                    !trimmed.is_empty()
                        && lines[j].len() - trimmed.len() <= indent
                        && !trimmed.starts_with('}')
                })
                .unwrap_or_else(|| (i + 22).min(lines.len()));
            let text = lines[i..next].join("\n");
            if text.len() <= 2400 {
                output.push(Excerpt {
                    file: path.to_owned(),
                    line: i + 1,
                    text,
                    contract_hint: None,
                });
            }
            if output.len() == 6 {
                return Ok(output);
            }
        }
    }
    Ok(output)
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| (4..=80).contains(&s.len()) && s.chars().any(char::is_alphabetic))
}

fn identifiers(line: &str) -> impl Iterator<Item = &str> {
    line.split_inclusive(|c: char| !c.is_alphanumeric() && c != '_')
        .filter_map(|part| {
            let word = words(part).next()?;
            let mixed = word.chars().any(char::is_lowercase)
                && word.chars().skip(1).any(char::is_uppercase);
            (word.contains('_') || !word.is_ascii() || mixed || part.ends_with('(')).then_some(word)
        })
}

fn signals(hunk: &str) -> Vec<&str> {
    let mut names: Vec<_> = hunk
        .lines()
        .next()
        .into_iter()
        .flat_map(identifiers)
        .take(4)
        .collect();
    let mut previous = ["", ""];
    for line in hunk.lines().skip(1) {
        if line.starts_with(['+', '-']) {
            for word in [line, previous[0], previous[1]]
                .into_iter()
                .flat_map(identifiers)
            {
                if !names.contains(&word) {
                    names.push(word);
                    if names.len() == 16 {
                        return names;
                    }
                }
            }
            previous = ["", ""];
        } else {
            previous = [line, previous[0]];
        }
    }
    names
}

struct Links<'a> {
    names: BTreeSet<&'a str>,
    enclosing: BTreeSet<&'a str>,
    module: &'a str,
}

fn stem(path: &str) -> &str {
    std::path::Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
}

fn score(
    groups: &[Links],
    frequency: &BTreeMap<&str, usize>,
    file: &str,
    found: &BTreeSet<&str>,
    focus: &BTreeSet<&str>,
) -> usize {
    let path = stem(file);
    groups
        .iter()
        .map(|g| {
            if !focus.is_empty() && g.names.is_disjoint(focus) {
                return 0;
            }
            let linked = g.module.len() >= 4
                && (found.contains(g.module)
                    || path == g.module
                    || path.split(['-', '_', '.']).any(|s| s == g.module));
            let mut count = usize::from(linked);
            let mut score = 0;
            for &name in g.names.intersection(found) {
                if name == g.module {
                    continue;
                }
                count += 1;
                let occurrences = frequency.get(name).copied().unwrap_or(1);
                let weight = if focus.contains(name) && g.enclosing.contains(name) {
                    12
                } else if focus.contains(name) {
                    4
                } else {
                    1
                };
                score += (1 + 32 / occurrences) * weight;
            }
            if count >= 2 { score } else { 0 }
        })
        .max()
        .unwrap_or(0)
}

fn redundant(text: &str, prior: &[Excerpt], terms: &[&str]) -> bool {
    let relevant = |line: &&str| words(line).any(|w| terms.contains(&w));
    let tokens: BTreeSet<_> = words(text).collect();
    prior.iter().any(|e| {
        if e.text == text {
            return true;
        }
        if !text
            .lines()
            .filter(relevant)
            .eq(e.text.lines().filter(relevant))
        {
            return false;
        }
        let old: BTreeSet<_> = words(&e.text).collect();
        let same = old.intersection(&tokens).count();
        same >= 5 && 5 * same >= 4 * old.len().max(tokens.len())
    })
}

fn generated(source: &str) -> bool {
    source
        .lines()
        .take(6)
        .filter(|line| line.len() <= 3200)
        .map(str::to_ascii_lowercase)
        .any(|line| {
            line.contains("@generated")
                || line.contains("code generated") && line.contains("do not edit")
                || line.contains("automatically generated") && line.contains("do not edit")
        })
}

/// Rank whole-file matches first, then require corroboration in the actual excerpt.
pub fn related(
    scope: &Scope,
    patches: &BTreeMap<&str, &str>,
    skip: &BTreeSet<&str>,
) -> Result<(Vec<Excerpt>, Search)> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut contracts = contracts::Contracts::default();
    let mut peers = peers::Peers::default();
    let mut flow = flow::Flow::default();
    for (path, hunk) in patches
        .iter()
        .flat_map(|(&path, patch)| patch.split("\n@@ ").map(move |hunk| (path, hunk)))
        .take(64)
    {
        contracts.collect(hunk);
        peers.collect(path, hunk);
        flow.collect(path, hunk);
    }
    let groups: Vec<_> = patches
        .iter()
        .flat_map(|(&path, &patch)| {
            patch.split("\n@@ ").map(move |hunk| {
                let enclosing = hunk
                    .lines()
                    .filter(|l| !l.starts_with(['+', '-']))
                    .flat_map(calls)
                    .collect();
                (signals(hunk), stem(path), enclosing)
            })
        })
        .filter(|(names, _, _)| !names.is_empty())
        .take(64)
        .collect();
    let mut terms = Vec::new();
    'round: for index in 0..16 {
        for (names, _, _) in &groups {
            if let Some(&word) = names.get(index)
                && !terms.contains(&word)
            {
                terms.push(word);
                if terms.len() == 32 {
                    break 'round;
                }
            }
        }
    }
    let groups: Vec<_> = groups
        .into_iter()
        .map(|(names, module, enclosing)| Links {
            enclosing,
            names: names.into_iter().collect(),
            module,
        })
        .collect();
    let mut query = terms.clone();
    for g in &groups {
        if query.len() >= 64 {
            break;
        }
        if words(g.module).any(|w| w == g.module) && !query.contains(&g.module) {
            query.push(g.module);
        }
    }
    if terms.is_empty() && contracts.terms.is_empty() && peers.is_empty() && flow.is_empty() {
        return Ok((Vec::new(), Search::default()));
    }
    let dirs: BTreeSet<_> = patches
        .keys()
        .map(|p| std::path::Path::new(p).parent())
        .collect();
    let query: BTreeSet<_> = query.into_iter().collect();
    let scan_terms: BTreeSet<_> = query
        .union(&contracts.terms)
        .copied()
        .chain(peers.terms.iter().copied())
        .chain(flow.terms.iter().copied())
        .collect();
    let skip = skip
        .iter()
        .copied()
        .chain(
            patches
                .keys()
                .copied()
                .filter(|path| !peers.needs_file(path) && !flow.local.contains(*path)),
        )
        .collect();
    let mut files = Vec::new();
    let mut frequency = BTreeMap::new();
    let mut search = scope.scan(
        &skip,
        |file| dirs.contains(&std::path::Path::new(file).parent()) || query.contains(stem(file)),
        deadline,
        |file, source| {
            if generated(source) {
                return;
            }
            let mut names = BTreeSet::new();
            for line in source.lines() {
                if line.len() > 3200 {
                    continue;
                }
                names.extend(words(line).filter_map(|word| scan_terms.get(word).copied()));
                if names.len() == scan_terms.len() {
                    break;
                }
            }
            let patch = patches.get(file).copied();
            peers.visit(file, source, &names, patch);
            flow.visit(file, source, &names, patch);
            if patch.is_some() {
                return;
            }
            contracts.visit(file, source, &names);
            names.retain(|name| query.contains(name));
            if names.iter().any(|name| terms.contains(name)) {
                for &name in &names {
                    *frequency.entry(name).or_insert(0) += 1;
                }
                files.push((file.to_owned(), names, source.to_owned()));
            }
        },
    )?;
    if Instant::now() >= deadline {
        search.limit = Some("time");
        return Ok((Vec::new(), search));
    }
    files.sort_by_cached_key(|(file, found, _)| {
        std::cmp::Reverse((
            score(&groups, &frequency, file, found, &BTreeSet::new()),
            found.iter().map(|w| 32 / frequency[w]).sum::<usize>(),
        ))
    });
    let mut ranked = Vec::new();
    for (file, _, source) in files.into_iter().take(32) {
        if Instant::now() >= deadline {
            search.limit = Some("time");
            break;
        }
        let lines: Vec<_> = source.lines().collect();
        let mut best = 0;
        let mut excerpt = None;
        let mut seen = BTreeMap::new();
        for (i, line) in lines.iter().enumerate() {
            if line.len() > 3200 {
                continue;
            }
            let focus: BTreeSet<_> = identifiers(line)
                .filter(|name| terms.contains(name))
                .collect();
            let mut fresh = false;
            for &name in &focus {
                let hits = seen.entry(name).or_insert(0);
                *hits += 1;
                fresh |= *hits <= 4;
            }
            if !fresh {
                continue;
            }
            let start = i.saturating_sub(8);
            let end = (i + 10).min(lines.len());
            let text = lines[start..end].join("\n");
            if text.len() > 3200 {
                continue;
            }
            let found = words(&text).collect();
            let rank = score(&groups, &frequency, &file, &found, &focus);
            if rank > best {
                best = rank;
                excerpt = Some(Excerpt {
                    file: file.clone(),
                    line: start + 1,
                    text,
                    contract_hint: None,
                });
            }
        }
        if let Some(excerpt) = excerpt {
            ranked.push((best, excerpt));
        }
    }
    ranked.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    let mut selected = Vec::new();
    let mut ranked = ranked.into_iter().map(|(_, entry)| entry);
    selected.extend(ranked.next());
    let mut count = 0;
    for contract in contracts.select() {
        if let Some(existing) = selected.iter_mut().find(|e| {
            e.file == contract.file
                && e.line <= contract.line
                && e.line + e.text.lines().count() >= contract.line + contract.text.lines().count()
        }) {
            existing.contract_hint = contract.contract_hint;
            continue;
        }
        if !overlaps(&contract, &selected) && !redundant(&contract.text, &selected, &terms) {
            selected.push(contract);
            count += 1;
            if count == 2 {
                break;
            }
        }
    }
    for entry in flow.select() {
        if selected.len() == 6 {
            break;
        }
        if !overlaps(&entry, &selected) {
            selected.push(entry);
        }
    }
    for mut group in peers.select() {
        group.retain(|entry| !overlaps(entry, &selected));
        if selected.len() + group.len() <= 6 {
            selected.extend(group);
        }
    }
    for entry in ranked {
        if selected.len() == 6 {
            break;
        }
        if !overlaps(&entry, &selected) && !redundant(&entry.text, &selected, &terms) {
            selected.push(entry);
        }
    }
    Ok((selected, search))
}

fn overlaps(entry: &Excerpt, prior: &[Excerpt]) -> bool {
    prior.iter().any(|p| {
        p.file == entry.file
            && p.line < entry.line + entry.text.lines().count()
            && entry.line < p.line + p.text.lines().count()
    })
}
