use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::fs;
use std::path::Path;
use std::process::Command;

const REPO: &str = "schalappe/review";
const WORKFLOW: &str = "schalappe/review/.github/workflows/release.yml";
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
    draft: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    digest: Option<String>,
}

fn version(text: &str) -> Result<[u64; 3]> {
    let mut fields = text.split('.');
    let mut result = [0; 3];
    for number in &mut result {
        let field = fields.next().context("missing version component")?;
        *number = field.parse()?;
        ensure!(number.to_string() == field, "invalid version: {text}");
    }
    ensure!(fields.next().is_none(), "invalid version: {text}");
    Ok(result)
}

fn asset_name() -> Result<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Ok("review-aarch64-apple-darwin"),
        ("linux", "x86_64") => Ok("review-x86_64-unknown-linux-musl"),
        (os, arch) => bail!("no binary for {os} {arch}"),
    }
}

fn github(args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("gh")
        .args(args)
        .env("GH_HOST", "github.com")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .output()
        .context("could not start GitHub CLI (gh)")?;
    ensure!(
        output.status.success(),
        "gh {} failed: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output.stdout)
}

fn verify(path: &Path, digest: &str) -> Result<()> {
    let mut hash = if cfg!(target_os = "macos") {
        let mut cmd = Command::new("shasum");
        cmd.args(["-a", "256"]);
        cmd
    } else {
        Command::new("sha256sum")
    };
    let output = hash
        .arg(path)
        .output()
        .context("could not compute SHA-256")?;
    let actual = String::from_utf8(output.stdout)?;
    ensure!(
        output.status.success()
            && actual
                .split_whitespace()
                .next()
                .is_some_and(|sum| digest == format!("sha256:{sum}")),
        "release asset checksum mismatch"
    );
    github(&[
        "attestation",
        "verify",
        path.to_str().context("invalid download path")?,
        "--repo",
        REPO,
        "--signer-workflow",
        WORKFLOW,
        "--source-ref",
        "refs/heads/main",
        "--deny-self-hosted-runners",
    ])?;
    Ok(())
}

#[cfg(unix)]
fn install(latest: &str, asset: &Asset) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let digest = asset.digest.as_deref().context("missing release digest")?;
    let executable = std::env::current_exe()?;
    ensure!(
        executable.file_name().is_some_and(|name| name == "review"),
        "run the installed review executable to update it"
    );
    let dir = executable.parent().context("missing install directory")?;
    let lock = fs::File::open(&executable)?;
    lock.try_lock().context("another update is in progress")?;
    let staging = tempfile::tempdir_in(dir)?;
    let candidate = staging.path().join(&asset.name);
    github(&[
        "release",
        "download",
        &format!("v{latest}"),
        "--repo",
        REPO,
        "--pattern",
        &asset.name,
        "--dir",
        staging.path().to_str().context("invalid install path")?,
    ])?;
    verify(&candidate, digest)?;
    fs::set_permissions(&candidate, fs::Permissions::from_mode(0o755))?;
    let output = Command::new(&candidate).arg("--version").output()?;
    ensure!(
        output.status.success()
            && String::from_utf8(output.stdout)?.trim() == format!("review {latest}"),
        "downloaded binary does not match the release version"
    );
    let backup = staging.path().join("previous");
    fs::hard_link(&executable, &backup)?;
    fs::rename(backup, executable.with_extension("previous"))?;
    fs::rename(candidate, executable)?;
    Ok(())
}

/// Check the latest stable release and install it only if it is newer.
pub fn run(check: bool) -> Result<()> {
    let name = asset_name()?;
    let release: Release =
        serde_json::from_slice(&github(&["api", &format!("repos/{REPO}/releases/latest")])?)?;
    ensure!(
        !release.draft && !release.prerelease,
        "expected a stable release"
    );
    let latest = release
        .tag_name
        .strip_prefix('v')
        .context("invalid release tag")?;
    if version(latest)? <= version(CURRENT)? {
        println!("review {CURRENT} is up to date");
        return Ok(());
    }
    if check {
        println!("review {latest} is available (installed: {CURRENT})");
        return Ok(());
    }
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == name)
        .with_context(|| format!("{name} is not available for {latest} yet"))?;
    #[cfg(unix)]
    install(latest, asset)?;
    println!("Updated review from {CURRENT} to {latest}");
    Ok(())
}
