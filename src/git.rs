use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::collections::BTreeSet;
use std::io::{Read, Seek, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn git_command(args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "protocol.allow=never",
            "-c",
            "diff.suppressBlankEmpty=false",
        ])
        .args(args)
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("LC_ALL", "C");
    command
}

fn git(args: &[&str]) -> Result<Vec<u8>> {
    let output = git_command(args).output().context("could not start Git")?;
    ensure!(
        output.status.success(),
        "git {} failed: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output.stdout)
}

fn revision(name: &str) -> Result<String> {
    let bytes = git(&[
        "rev-parse",
        "--verify",
        "--end-of-options",
        &format!("{name}^{{commit}}"),
    ])
    .with_context(|| format!("cannot resolve {name:?} to a local commit"))?;
    Ok(String::from_utf8(bytes)?.trim().to_owned())
}

fn common_ancestor(a: &str, b: &str) -> Result<String> {
    let output = String::from_utf8(git(&["merge-base", "--all", a, b])?)?;
    ensure!(output.lines().count() == 1, "expected one common ancestor");
    Ok(output.trim().to_owned())
}

/// Resolved revisions for a review, including the common ancestor used for repository guidance.
#[derive(Serialize)]
pub struct Scope {
    pub base: String,
    pub merge_base: String,
    pub head: String,
    pub since: Option<String>,
}

impl Scope {
    /// Resolve commit IDs and check that any previous review lies between the merge base and head.
    pub fn resolve(base: &str, head: &str, since: Option<&str>) -> Result<Self> {
        let base = revision(base)?;
        let head = revision(head)?;
        let merge_base = common_ancestor(&base, &head)?;
        let since = since.map(revision).transpose()?;
        if let Some(previous) = &since {
            ensure!(
                common_ancestor(previous, &head)? == *previous
                    && common_ancestor(previous, &merge_base)? == merge_base,
                "--since must be between the merge base and head"
            );
        }
        Ok(Self {
            base,
            merge_base,
            head,
            since,
        })
    }

    /// Resolve a literal repository path without following links or consulting the checkout.
    pub fn context_file(&self, path: &str, max_bytes: usize) -> Result<Option<String>> {
        if !context_path(path) {
            return Ok(None);
        }
        let entry = git(&[
            "ls-tree",
            "-lz",
            "--full-tree",
            &self.head,
            "--",
            &format!(":(literal){path}"),
        ])?;
        let Some((meta, name)) = std::str::from_utf8(&entry)?.split_once('\t') else {
            return Ok(None);
        };
        let fields: Vec<_> = meta.split_whitespace().collect();
        if name.strip_suffix('\0') != Some(path)
            || !matches!(fields.as_slice(), ["100644" | "100755", "blob", _, _])
            || fields[3].parse::<usize>()? > max_bytes
        {
            return Ok(None);
        }
        let bytes = git(&["cat-file", "blob", fields[2]])?;
        if bytes.contains(&0) {
            return Ok(None);
        }
        Ok(String::from_utf8(bytes).ok())
    }

    /// Read REVIEW.md at the merge base so the patch cannot change its own review instructions.
    pub fn guide(&self) -> Result<String> {
        let entry = String::from_utf8(git(&[
            "ls-tree",
            "--full-tree",
            &self.merge_base,
            "--",
            "REVIEW.md",
        ])?)?;
        let mut fields = entry.split_whitespace();
        if !matches!(fields.next(), Some("100644" | "100755")) {
            return Ok(String::new());
        }
        let oid = fields
            .nth(1)
            .context("invalid Git tree entry for REVIEW.md")?;
        Ok(String::from_utf8(git(&["cat-file", "blob", oid])?)?)
    }

    fn diff(&self, options: &[&str]) -> Result<Vec<u8>> {
        let start = self.since.as_ref().unwrap_or(&self.merge_base);
        let mut args = vec![
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            "--no-relative",
            "--ignore-submodules=none",
            start,
            &self.head,
        ];
        args.extend_from_slice(options);
        git(&args)
    }

    /// List changed paths, including exclusions and changes to existing file modes.
    pub fn changes(&self) -> Result<Vec<Change>> {
        let raw = String::from_utf8(self.diff(&["--raw", "-z", "--"])?)?;
        let mut fields = raw.split_terminator('\0');
        let mut changes = Vec::new();
        while let Some(header) = fields.next() {
            let mut metadata = header.trim_start_matches(':').split_whitespace();
            let old = metadata.next().context("missing original file mode")?;
            let new = metadata.next().context("missing new file mode")?;
            let path = fields
                .next()
                .context("missing path in Git diff")?
                .to_owned();
            let excluded = if [old, new].contains(&"160000") {
                Some("submodule")
            } else if [old, new].contains(&"120000") {
                Some("symbolic link")
            } else if sensitive_name(&path) {
                Some("potential credential file")
            } else {
                None
            };
            let mode_changed = old != "000000" && new != "000000" && old != new;
            changes.push(Change {
                path,
                excluded,
                mode_changed,
            });
        }
        Ok(changes)
    }

    /// Return the unified diff for one literal path with eight lines of surrounding context.
    pub fn patch(&self, path: &str) -> Result<Vec<u8>> {
        self.diff(&[
            "--unified=8",
            "--output-indicator-new=+",
            "--output-indicator-old=-",
            "--output-indicator-context= ",
            "--",
            &format!(":(top,literal){path}"),
        ])
    }
}

const TREE_LIMIT: usize = 8 * 1024 * 1024;
const FILE_LIMIT: usize = 4096;
const BYTE_LIMIT: usize = 32 * 1024 * 1024;

/// Record the work performed by a context search and the limit that stopped it, if any.
#[derive(Default, Serialize)]
pub struct Search {
    pub files: usize,
    pub bytes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<&'static str>,
}

fn context_path(path: &str) -> bool {
    !path
        .split('/')
        .any(|p| matches!(p, "" | "." | "..") || sensitive_name(p))
}

/// Return true when a repository-relative path matches a file or directory prefix.
pub fn matches_prefix(path: &str, pattern: &str) -> bool {
    let mut normalized = pattern.trim();
    if normalized.is_empty() {
        return false;
    }
    let mut saw_dot = false;
    while let Some(rest) = normalized.strip_prefix("./") {
        saw_dot = true;
        normalized = rest;
    }
    normalized = normalized.trim_end_matches('/');
    if normalized == "." || (normalized.is_empty() && saw_dot) {
        return !path.is_empty();
    }
    !normalized.is_empty()
        && (path == normalized
            || path
                .strip_prefix(normalized)
                .is_some_and(|rest| rest.starts_with('/')))
}

/// Return true for lockfiles and generated schema or client artifacts skipped from diffs by default.
pub fn generated_artifact(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let name = path.rsplit('/').next().unwrap_or_default();
    matches!(
        name,
        "cargo.lock"
            | "package-lock.json"
            | "pnpm-lock.yaml"
            | "yarn.lock"
            | "bun.lock"
            | "openapi.json"
            | "swagger.json"
            | "generated.ts"
            | "generated.tsx"
            | "generated.js"
            | "generated.d.ts"
    ) || [
        ".min.js", ".min.css", ".js.map", ".css.map", ".pb.go", ".g.dart",
    ]
    .iter()
    .any(|suffix| name.ends_with(suffix))
        || name.contains(".generated.")
}

fn generated(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let mut parts = lower.rsplit('/');
    let _name = parts.next();
    parts.any(|dir| {
        matches!(
            dir,
            "compiled" | "generated" | "__generated__" | "node_modules" | ".next"
        )
    }) || generated_artifact(path)
}

/// Drain a bounded pipe concurrently so a stalled Git process can be stopped and reaped.
fn bounded_git(
    args: &[&str],
    input: Stdio,
    max: usize,
    deadline: Instant,
) -> Result<Option<Vec<u8>>> {
    if Instant::now() >= deadline {
        return Ok(None);
    }
    let mut err = tempfile::tempfile()?;
    let mut child = git_command(args)
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(err.try_clone()?)
        .spawn()?;
    let output = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        output
            .take(max as u64 + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let status = loop {
        if reader.is_finished()
            && let Some(status) = child.try_wait()?
        {
            break status;
        }
        if Instant::now() >= deadline {
            if child.try_wait()?.is_none() {
                child.kill()?;
                child.wait()?;
            }
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let bytes = reader
        .join()
        .map_err(|_| anyhow::anyhow!("Git output reader failed"))??;
    if !status.success() && bytes.len() <= max {
        err.rewind()?;
        let mut reason = String::new();
        err.take(4096).read_to_string(&mut reason)?;
        anyhow::bail!("git {} failed: {}", args[0], reason.trim());
    }
    Ok(Some(bytes))
}

struct Blob<'a> {
    path: &'a str,
    oid: &'a str,
    size: usize,
}

fn candidate<'a>(entry: &'a [u8], skip: &BTreeSet<&str>) -> Option<Blob<'a>> {
    let (meta, path) = std::str::from_utf8(entry).ok()?.split_once('\t')?;
    let mut fields = meta.split_whitespace();
    if !matches!(fields.next(), Some("100644" | "100755")) || fields.next() != Some("blob") {
        return None;
    }
    let oid = fields.next()?;
    let size = fields.next()?.parse().ok()?;
    if !(1..=256_000).contains(&size)
        || skip.contains(path)
        || !context_path(path)
        || generated(path)
    {
        return None;
    }
    Some(Blob { path, oid, size })
}

impl Scope {
    /// Select eligible blobs by metadata before requesting their content in one Git batch.
    pub fn scan(
        &self,
        skip: &BTreeSet<&str>,
        priority: impl Fn(&str) -> bool,
        deadline: Instant,
        mut visit: impl FnMut(&str, &str),
    ) -> Result<Search> {
        let mut search = Search::default();
        let Some(mut listing) = bounded_git(
            &["ls-tree", "-rlz", "--full-tree", &self.head],
            Stdio::null(),
            TREE_LIMIT,
            deadline,
        )?
        else {
            search.limit = Some("time");
            return Ok(search);
        };
        if listing.len() > TREE_LIMIT {
            search.limit = Some("tree");
            listing.truncate(
                listing[..TREE_LIMIT]
                    .iter()
                    .rposition(|b| *b == 0)
                    .map_or(0, |i| i + 1),
            );
        }
        let mut blobs: Vec<_> = listing
            .split(|b| *b == 0)
            .filter_map(|entry| candidate(entry, skip))
            .collect();
        blobs.sort_by_cached_key(|b| !priority(b.path));
        let mut input = std::io::BufWriter::new(tempfile::tempfile()?);
        let mut bytes = 0;
        let mut count = 0;
        for blob in &blobs {
            if count == FILE_LIMIT || bytes + blob.size > BYTE_LIMIT {
                search.limit = Some(if count == FILE_LIMIT {
                    "files"
                } else {
                    "bytes"
                });
                break;
            }
            writeln!(input, "{}", blob.oid)?;
            bytes += blob.size;
            count += 1;
        }
        if count == 0 {
            return Ok(search);
        }
        input.rewind()?;
        let max = bytes + count * 96;
        let Some(batch) = bounded_git(
            &["cat-file", "--batch", "--buffer"],
            input.into_inner()?.into(),
            max,
            deadline,
        )?
        else {
            search.limit = Some("time");
            return Ok(search);
        };
        let mut rest = batch.as_slice();
        for blob in &blobs[..count] {
            if Instant::now() >= deadline {
                search.limit = Some("time");
                return Ok(search);
            }
            let header = format!("{} blob {}\n", blob.oid, blob.size);
            let payload = rest
                .strip_prefix(header.as_bytes())
                .context("unexpected Git blob header")?;
            let (content, tail) = payload
                .split_at_checked(blob.size)
                .context("truncated Git blob")?;
            rest = tail
                .strip_prefix(b"\n")
                .context("missing Git blob delimiter")?;
            search.files += 1;
            search.bytes += blob.size;
            if !content.contains(&0)
                && let Ok(text) = std::str::from_utf8(content)
            {
                visit(blob.path, text);
            }
        }
        ensure!(rest.is_empty(), "unexpected Git batch output");
        Ok(search)
    }
}

/// A changed path and the metadata needed to decide whether to review its patch.
pub struct Change {
    pub path: String,
    pub excluded: Option<&'static str>,
    pub mode_changed: bool,
}

fn sensitive_name(path: &str) -> bool {
    let name = path
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        name.as_str(),
        ".env"
            | ".netrc"
            | ".npmrc"
            | ".pypirc"
            | ".git-credentials"
            | "id_rsa"
            | "id_ed25519"
            | "credentials"
            | "secrets.toml"
            | ".secrets.toml"
    ) || name.starts_with(".env.")
        || name.starts_with("credentials.")
        || [".pem", ".key", ".p12", ".pfx", ".tfstate"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stalled_git_is_stopped_at_the_search_deadline() {
        let (reader, _writer) = std::io::pipe().unwrap();
        let start = Instant::now();
        let result = bounded_git(
            &["hash-object", "--stdin"],
            reader.into(),
            128,
            start + Duration::from_millis(100),
        );
        assert!(result.unwrap().is_none());
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn git_failure_is_distinct_from_truncation_and_timeout() {
        let deadline = Instant::now() + Duration::from_secs(2);
        assert!(bounded_git(&["invalid-command-for-test"], Stdio::null(), 128, deadline).is_err());
        let output = bounded_git(&["--version"], Stdio::null(), 4, deadline);
        assert_eq!(output.unwrap().unwrap(), b"git v");
    }
}
