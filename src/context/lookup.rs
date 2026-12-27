use super::{Excerpt, calls, generated};
use crate::git::{Scope, Search};
use anyhow::Result;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// A file and symbol proposed for lookup during verification.
#[derive(Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    file: String,
    symbol: String,
}

fn separator(c: char) -> bool {
    !c.is_alphanumeric() && c != '_'
}

/// Names and head lines already shown to the reviewer.
#[derive(Default)]
pub struct Visible<'a> {
    head: BTreeMap<&'a str, BTreeSet<&'a str>>,
    names: BTreeSet<&'a str>,
}

impl<'a> Visible<'a> {
    /// Index names from both sides of the diff and retain only head lines for duplicate detection.
    pub fn from_input(data: &'a serde_json::Value) -> Self {
        let mut visible = Self::default();
        for (file, patch) in data["patches"].as_object().into_iter().flatten() {
            let code = visible.head.entry(file).or_default();
            for line in patch.as_str().unwrap_or_default().lines() {
                let content = if let Some(text) = line.strip_prefix(' ') {
                    text
                } else if let Some((_, text)) = line
                    .strip_prefix(['+', '-'])
                    .and_then(|l| l.split_once(' '))
                {
                    text
                } else {
                    continue;
                };
                visible.names.extend(content.split(separator));
                if !line.starts_with('-') {
                    code.insert(content);
                }
            }
        }
        for key in ["context", "definitions"] {
            for entry in data[key].as_array().into_iter().flatten() {
                if let (Some(file), Some(text)) = (entry["file"].as_str(), entry["text"].as_str()) {
                    visible.head.entry(file).or_default().extend(text.lines());
                    visible.names.extend(text.split(separator));
                }
            }
        }
        visible
    }

    /// Require a plausible identifier and a file or symbol already present in the input.
    pub fn accepts(&self, request: &Request) -> bool {
        let name = request.symbol.as_str();
        (2..=80).contains(&name.len())
            && !name.contains(separator)
            && name.chars().any(char::is_alphabetic)
            && (self.head.contains_key(request.file.as_str()) || self.names.contains(name))
    }
}

fn declares(line: &str, name: &str) -> bool {
    let line = line.trim();
    if line.starts_with(['*', '/', '#', '-', '"', '\'', '`']) {
        return false;
    }
    let Some((offset, _)) = line.match_indices(name).find(|(offset, _)| {
        let prefix = &line[..*offset];
        let suffix = &line[offset + name.len()..];
        (prefix.is_empty() || prefix.ends_with(char::is_whitespace))
            && (suffix.is_empty() || suffix.starts_with(separator))
    }) else {
        return false;
    };
    let before = line[..offset].trim_end();
    let after = line[offset + name.len()..].trim_start();
    if before.contains(['=', '.', '(', ')', '/', '#', '"', '\'', ':'])
        || matches!(
            before.split_whitespace().next(),
            Some(
                "return"
                    | "await"
                    | "yield"
                    | "new"
                    | "throw"
                    | "if"
                    | "elif"
                    | "unless"
                    | "else"
                    | "while"
                    | "for"
                    | "match"
                    | "assert"
                    | "switch"
            )
        )
    {
        return false;
    }
    after.starts_with('(') && (!before.is_empty() || line.ends_with('{'))
        || after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>")
        || after.starts_with(':') && !after.starts_with("::")
}

fn excerpt(file: &str, lines: &[&str], i: usize) -> Option<Excerpt> {
    let start = i.saturating_sub(6);
    let mut end = i + 1;
    let indent = lines[i].len() - lines[i].trim_start().len();
    while end < lines.len() && end < i + 80 {
        let line = lines[end];
        let trimmed = line.trim_start();
        if !trimmed.is_empty() && line.len() - trimmed.len() <= indent {
            if trimmed.starts_with(['}', ']']) {
                end += 1;
            }
            break;
        }
        end += 1;
    }
    let text = lines[start..end].join("\n");
    (text.len() <= 6000).then(|| Excerpt {
        file: file.into(),
        line: start + 1,
        text,
        contract_hint: None,
    })
}

fn unique_definition(lines: &[&str], name: &str) -> Option<usize> {
    let mut matches = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.len() <= 3200 && declares(line, name));
    let (index, _) = matches.next()?;
    matches.next().is_none().then_some(index)
}

/// Include a bounded first hop of local callees, never recursively expand the tree.
fn dependencies(file: &str, lines: &[&str], i: usize, primary: &Excerpt) -> Vec<Excerpt> {
    let mut names = BTreeSet::new();
    primary
        .text
        .lines()
        .skip(i + 1 - primary.line)
        .filter(|l| !l.trim_start().starts_with(['/', '#', '*']))
        .flat_map(calls)
        .filter(|name| names.insert(*name))
        .take(12)
        .filter_map(|name| unique_definition(lines, name))
        .filter(|&j| j < primary.line - 1 || j >= primary.line - 1 + primary.text.lines().count())
        .filter_map(|j| excerpt(file, lines, j))
        .take(3)
        .collect()
}

/// A candidate definition and the local callees selected to explain it.
pub struct Match {
    pub primary: Excerpt,
    pub callees: Vec<Excerpt>,
}

fn collect_match(
    file: &str,
    source: &str,
    lines: &[&str],
    i: usize,
    visible: &Visible,
) -> Option<Match> {
    let mut primary = excerpt(file, lines, i)?;
    if let Some(prior) = visible.head.get(file)
        && primary
            .text
            .lines()
            .skip(i + 1 - primary.line)
            .all(|l| l.trim().is_empty() || prior.contains(l))
    {
        return None;
    }
    if source.len() <= 3200 && lines.len() <= 128 {
        primary.line = 1;
        primary.text = lines.join("\n");
        return Some(Match {
            primary,
            callees: Vec::new(),
        });
    }
    let callees = dependencies(file, lines, i, &primary);
    Some(Match { primary, callees })
}

/// Resolve names against eligible head blobs. Never interpret a model string as a Git path.
pub fn resolve(
    scope: &Scope,
    skip: &BTreeSet<&str>,
    visible: &Visible,
    requests: &[&Request],
) -> Result<(Vec<Option<Match>>, Search)> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut matches: Vec<_> = requests.iter().map(|_| (0, None)).collect();
    let mut search = scope.scan(
        skip,
        |file| visible.head.contains_key(file) || requests.iter().any(|r| r.file == file),
        deadline,
        |file, source| {
            if generated(source) {
                return;
            }
            let mut lines = None;
            for (request, (best, found)) in requests.iter().zip(&mut matches) {
                if !request.file.is_empty() && request.file != file {
                    continue;
                }
                let documentation = matches!(
                    std::path::Path::new(file)
                        .extension()
                        .and_then(|s| s.to_str()),
                    Some("md" | "mdx" | "rst" | "adoc" | "txt" | "html")
                );
                let rank =
                    1 + 2 * u8::from(!documentation) + u8::from(visible.head.contains_key(file));
                if rank < *best || !source.contains(&request.symbol) {
                    continue;
                }
                let lines = lines.get_or_insert_with(|| source.lines().collect::<Vec<_>>());
                for (i, line) in lines.iter().enumerate() {
                    if line.len() > 3200 || !declares(line, &request.symbol) {
                        continue;
                    }
                    if rank == *best {
                        *found = None;
                        break;
                    }
                    *best = rank;
                    *found = collect_match(file, source, lines, i, visible);
                }
            }
        },
    )?;
    if Instant::now() >= deadline {
        search.limit = Some("time");
    }
    for (request, (_, found)) in requests.iter().zip(&mut matches) {
        if search.limit == Some("time") || search.limit.is_some() && request.file.is_empty() {
            *found = None;
        }
    }
    Ok((
        matches.into_iter().map(|(_, entry)| entry).collect(),
        search,
    ))
}
