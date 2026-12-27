use super::{ContractHint, Excerpt, words};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

fn identifier(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn first(text: &str) -> &str {
    text.trim_start()
        .split(|c| !identifier(c))
        .next()
        .unwrap_or_default()
}

fn last(text: &str) -> &str {
    text.trim_end()
        .rsplit(|c| !identifier(c))
        .next()
        .unwrap_or_default()
}

fn members(line: &str) -> impl Iterator<Item = (&str, &str)> {
    accesses(line).map(|(receiver, member, _)| (receiver, member))
}

/// Yield each receiver, member name and the text following that member.
pub(super) fn accesses(line: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    line.match_indices('.').filter_map(|(i, _)| {
        let receiver = last(line[..i].trim_end_matches('?'));
        let rest = line[i + 1..].trim_start();
        let member = first(rest);
        (!receiver.is_empty()
            && (4..=80).contains(&member.len())
            && member.starts_with(|c: char| c.is_alphabetic() || c == '_'))
        .then_some((receiver, member, rest[member.len()..].trim_start()))
    })
}

#[derive(Default)]
struct References<'a> {
    members: BTreeMap<&'a str, BTreeSet<&'a str>>,
    keys: BTreeSet<&'a str>,
}

/// Match edited references to field declarations, messages and written guidance.
#[derive(Default)]
pub(super) struct Contracts<'a> {
    fields: BTreeMap<&'a str, BTreeSet<&'a str>>,
    groups: Vec<References<'a>>,
    pub terms: BTreeSet<&'a str>,
    matches: Vec<Excerpt>,
}

impl<'a> Contracts<'a> {
    /// Keep a receiver and its explicit type together within one new-side hunk.
    pub fn collect(&mut self, hunk: &'a str) {
        let added = hunk
            .lines()
            .filter(|l| l.starts_with('+') && l.len() <= 3200);
        let mut group = References::default();
        for (receiver, field) in added.clone().flat_map(members) {
            if self.terms.len() < 64 || self.terms.contains(field) {
                group.members.entry(receiver).or_default().insert(field);
                self.terms.insert(field);
            }
        }
        if group.members.is_empty() {
            return;
        }
        let mut types = BTreeMap::new();
        for (index, line) in hunk.lines().enumerate() {
            if line.len() > 3200 || (index != 0 && line.starts_with('-')) {
                continue;
            }
            for (i, _) in line.match_indices(':') {
                let name = last(&line[..i]);
                let ty = first(line[i + 1..].trim_start().trim_start_matches('&'));
                if group.members.contains_key(name) && ty.starts_with(char::is_uppercase) {
                    let old = types.entry(name).or_insert(ty);
                    if *old != ty {
                        *old = "";
                    }
                }
            }
        }
        for (name, ty) in types {
            if !ty.is_empty() {
                for &field in &group.members[name] {
                    self.fields.entry(field).or_default().insert(ty);
                }
            }
        }
        for line in added {
            for quote in ['\'', '"'] {
                for key in line.split(quote).skip(1).step_by(2) {
                    if (self.terms.len() < 64 || self.terms.contains(key))
                        && (4..=80).contains(&key.len())
                        && key.chars().all(identifier)
                    {
                        self.terms.insert(key);
                        group.keys.insert(key);
                    }
                }
            }
        }
        self.groups.push(group);
    }

    /// Look for a declaration or passage that connects references collected from the patch.
    pub fn visit(&mut self, path: &str, source: &str, names: &BTreeSet<&str>) {
        let field = names.iter().any(|name| self.fields.contains_key(name));
        let prose = names.intersection(&self.terms).take(2).count() == 2;
        if !field && !prose {
            return;
        }
        let lines: Vec<_> = source.lines().collect();
        let guide = path.ends_with(".md") || path.ends_with(".rst");
        let (hint, policy, link) = if !guide
            && field
            && let Some((declaration, link)) = self.declaration(&lines)
        {
            (ContractHint::Field, declaration, link)
        } else if (guide || prose)
            && let Some(range) = self.passage(&lines, guide)
        {
            (
                if guide {
                    ContractHint::Guide
                } else {
                    ContractHint::Message
                },
                range,
                None,
            )
        } else {
            return;
        };
        for (kind, range) in
            std::iter::once((hint, policy)).chain(link.map(|r| (ContractHint::Inheritance, r)))
        {
            let line = range.start + 1;
            let text = lines[range].join("\n");
            if text.len() > 3200 {
                break;
            }
            self.matches.push(Excerpt {
                file: path.to_owned(),
                line,
                text,
                contract_hint: Some(kind),
            });
        }
    }

    fn declaration(&self, lines: &[&str]) -> Option<(Range<usize>, Option<Range<usize>>)> {
        let mut owner = None;
        let mut bases = BTreeMap::new();
        let mut fields = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let decl = line.trim_start();
            if decl.is_empty() || line.len() > 3200 || comment(decl) {
                continue;
            }
            let indent = line.len() - decl.len();
            if let Some(name) = type_name(decl) {
                owner = Some((indent, name, None));
                if self.fields.values().any(|owners| owners.contains(name))
                    && let Some((length, parents)) = parents(&lines[i..])
                {
                    for base in parents {
                        bases.entry((base, name)).or_insert(i..i + length);
                    }
                }
                continue;
            }
            let Some((level, ty, member_indent)) = &mut owner else {
                continue;
            };
            if indent <= *level {
                owner = None;
                continue;
            }
            if *member_indent.get_or_insert(indent) != indent || i == 0 || !comment(lines[i - 1]) {
                continue;
            }
            let Some((key, _)) = decl.split_once(':') else {
                continue;
            };
            let key = key
                .trim_start_matches("pub ")
                .trim_start_matches("readonly ")
                .trim_end_matches('?');
            if let Some(types) = self.fields.get(key) {
                fields.push((i, *ty, types));
            }
        }
        for (i, ty, types) in fields {
            let mut start = i;
            while start > i.saturating_sub(16) && comment(lines[start - 1]) {
                start -= 1;
            }
            if start > 0 && type_name(lines[start - 1].trim_start()) == Some(ty) {
                start -= 1;
            }
            let policy = start..i + 1;
            if types.contains(ty) {
                return Some((policy, None));
            }
            if let Some(header) = types
                .iter()
                .find_map(|name| bases.get(&(ty.to_owned(), *name)))
            {
                let joined = start.min(header.start)..(i + 1).max(header.end);
                if joined.len() <= 18
                    && lines[joined.clone()]
                        .iter()
                        .map(|l| l.len() + 1)
                        .sum::<usize>()
                        <= 3200
                {
                    return Some((joined, None));
                }
                return Some((policy, Some(header.clone())));
            }
        }
        None
    }

    /// Require two related references in a single paragraph or string block.
    fn passage(&self, lines: &[&str], guide: bool) -> Option<Range<usize>> {
        let eligible = |l: &str| {
            l.len() <= 3200
                && if guide {
                    !l.trim().is_empty()
                } else {
                    let l = l.trim();
                    l.len() > 1
                        && l.starts_with(['\'', '"'])
                        && l.as_bytes().first() == l.as_bytes().last()
                        && !l[1..l.len() - 1].contains(&l[..1])
                        && l.contains(' ')
                }
        };
        let mut start = 0;
        while start < lines.len() {
            if !eligible(lines[start]) {
                start += 1;
                continue;
            }
            let n = lines[start..]
                .iter()
                .take(14)
                .take_while(|l| eligible(l))
                .count();
            let block = &lines[start..start + n];
            if guide && self.guide_matches(block) {
                return Some(start.saturating_sub(2)..(start + 16).min(lines.len()));
            }
            if !guide && self.message_matches(block) {
                return Some(start.saturating_sub(1)..(start + n + 1).min(lines.len()));
            }
            start += n;
        }
        None
    }

    fn guide_matches(&self, block: &[&str]) -> bool {
        let mut marked = BTreeSet::new();
        for line in block {
            let line = line.replace("``", "`");
            let mut parts = line.split('`').skip(1);
            while let (Some(token), Some(_)) = (parts.next(), parts.next()) {
                if let Some((ty, field)) = token.split_once('.')
                    && self
                        .fields
                        .get(field)
                        .is_some_and(|types| types.contains(ty))
                {
                    return true;
                }
                if let Some(term) = self.terms.get(token) {
                    marked.insert(*term);
                }
            }
        }
        marked.len() >= 2
            && self.groups.iter().any(|g| {
                g.members.values().any(|set| {
                    set.intersection(&marked).any(|field| {
                        field.chars().any(|c| !c.is_ascii_lowercase())
                            && g.keys.intersection(&marked).any(|key| key != field)
                    })
                })
            })
    }

    fn message_matches(&self, block: &[&str]) -> bool {
        let qualified: BTreeSet<_> = block
            .iter()
            .flat_map(|l| members(l))
            .filter(|(_, name)| self.terms.contains(name))
            .collect();
        if qualified.is_empty() {
            return false;
        }
        let found: BTreeSet<_> = block
            .iter()
            .flat_map(|l| words(l))
            .filter(|w| self.terms.contains(w))
            .collect();
        qualified.iter().any(|(object, field)| {
            self.groups.iter().any(|g| {
                g.members.get(object).is_some_and(|set| {
                    set.contains(field) && set.intersection(&found).take(2).count() == 2
                })
            })
        })
    }

    /// Prefer field declarations and inheritance over messages and guides.
    pub fn select(mut self) -> impl Iterator<Item = Excerpt> {
        self.matches.sort_by_key(|e| match e.contract_hint {
            Some(ContractHint::Field | ContractHint::Inheritance) => 0,
            Some(ContractHint::Message) => 1,
            _ => 2,
        });
        self.matches.into_iter()
    }
}

fn type_name(line: &str) -> Option<&str> {
    let mut parts = line.split_whitespace();
    let mut name = parts.next()?;
    while matches!(name, "export" | "public" | "pub" | "abstract") {
        name = parts.next()?;
    }
    matches!(name, "class" | "interface" | "struct" | "type")
        .then(|| first(parts.next().unwrap_or_default()))
}

fn comment(line: &str) -> bool {
    ["//", "#", "/*", "*"]
        .iter()
        .any(|p| line.trim_start().starts_with(p))
}

/// Read direct bases in a short declaration header, ignoring generic constraints.
fn parents(lines: &[&str]) -> Option<(usize, Vec<String>)> {
    let mut header = String::new();
    let mut depth = 0usize;
    for (i, line) in lines.iter().take(12).enumerate() {
        if line.len() > 3200 || line.trim_end().ends_with(':') {
            break;
        }
        for c in line.chars() {
            match c {
                '<' => depth += 1,
                '>' => depth = depth.saturating_sub(1),
                '{' if depth == 0 => {
                    let (_, bases) = header.split_once("extends ")?;
                    return Some((
                        i + 1,
                        bases
                            .split(',')
                            .map(|base| first(base).to_owned())
                            .collect(),
                    ));
                }
                _ if depth == 0 => header.push(c),
                _ => {}
            }
        }
        header.push(' ');
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn later_hunk_headers_supply_types_after_unrelated_string_changes() {
        let mut contracts = Contracts::default();
        let strings = (0..100)
            .map(|i| format!("+{i} 'item{i}'\n"))
            .collect::<String>();
        contracts.collect(&strings);
        contracts.collect("-40,8 +40,8 @@ fn render(w: &Window)\n+45 w.width.max(1)");
        assert!(contracts.fields["width"].contains("Window"));
    }
}
