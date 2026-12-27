use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::process::Command;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullRequest {
    title: String,
    body: String,
    head_ref_oid: String,
    base_ref_oid: String,
}

/// Return the PR base and head commit IDs followed by its title and description.
pub fn resolve(number: u64) -> Result<(String, String, String)> {
    let output = Command::new("gh")
        .args([
            "pr",
            "view",
            &number.to_string(),
            "--json",
            "title,body,headRefOid,baseRefOid",
        ])
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .context("could not start GitHub CLI (gh)")?;
    ensure!(
        output.status.success(),
        "gh pr view failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    let pr: PullRequest =
        serde_json::from_slice(&output.stdout).context("invalid GitHub PR metadata")?;
    for oid in [&pr.base_ref_oid, &pr.head_ref_oid] {
        ensure!(
            oid.len() == 40 && oid.bytes().all(|b| b.is_ascii_hexdigit()),
            "expected a full GitHub commit ID"
        );
    }
    Ok((
        pr.base_ref_oid,
        pr.head_ref_oid,
        format!("{}\n{}\n", pr.title, pr.body),
    ))
}
