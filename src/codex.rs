use anyhow::{Context, Result, bail};
use std::fs::{self, File};
use std::process::Command;
use std::time::{Duration, Instant};

/// Run one ephemeral Codex request and read the answer from its temporary directory.
pub fn run(prompt: &str, model: Option<&str>, schema: &str) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let path = |name| dir.path().join(name);
    fs::write(path("schema.json"), schema)?;
    fs::write(path("input"), prompt)?;
    let mut command = Command::new("codex");
    command.current_dir(dir.path()).env_clear();
    for key in [
        "PATH",
        "HOME",
        "CODEX_HOME",
        "LANG",
        "TMPDIR",
        "SSL_CERT_FILE",
        "HTTPS_PROXY",
        "NO_PROXY",
    ] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    command.args([
        "exec",
        "--ephemeral",
        "--ignore-user-config",
        "--ignore-rules",
        "--no-read-memories",
        "--skip-git-repo-check",
        "--sandbox",
        "read-only",
        "--no-subagents",
        "--web-search",
        "disabled",
        "--disable",
        "shell_tool",
        "--json",
        "--output-schema",
        "schema.json",
        "--output-last-message",
        "answer",
    ]);
    if let Some(model) = model {
        command.arg("--model").arg(model);
    }
    let mut child = command
        .arg("-")
        .stdin(File::open(path("input"))?)
        .stdout(File::create(path("events"))?)
        .stderr(File::create(path("stderr"))?)
        .spawn()
        .context("could not start codex exec")?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                let events = fs::read_to_string(path("events"))?;
                let stderr = fs::read_to_string(path("stderr"))?;
                let message = events
                    .lines()
                    .rev()
                    .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
                    .find(|e| e["type"] == "turn.failed" || e["type"] == "error")
                    .and_then(|e| {
                        e["error"]["message"]
                            .as_str()
                            .or(e["message"].as_str())
                            .map(str::to_owned)
                    })
                    .unwrap_or_else(|| {
                        stderr
                            .lines()
                            .find(|line| !line.is_empty())
                            .unwrap_or("no diagnostic")
                            .to_owned()
                    });
                bail!(
                    "codex exec failed ({status}): {}",
                    message.chars().take(500).collect::<String>()
                );
            }
            return fs::read_to_string(path("answer")).context("Codex returned no answer");
        }
        if start.elapsed() >= Duration::from_secs(600) {
            child.kill()?;
            child.wait()?;
            bail!("Codex timed out after 600 seconds");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
