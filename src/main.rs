mod codex;
mod context;
mod git;
mod github;
mod review;

use anyhow::Result;
use clap::{ArgGroup, Parser};
use review::Report;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    version,
    about = "Review a committed Git change with Codex, without publishing anything."
)]
#[command(group(ArgGroup::new("source").required(true).args(["base", "pr"])))]
struct Args {
    /// Compare against the common ancestor with this Git revision.
    #[arg(long)]
    base: Option<String>,
    /// Review the exact base and head of a GitHub PR in this repository.
    #[arg(long)]
    pr: Option<u64>,
    /// Review this revision instead of HEAD.
    #[arg(long, requires = "base")]
    head: Option<String>,
    /// Limit the diff to changes after this previously reviewed commit.
    #[arg(long)]
    since: Option<String>,
    /// Describe the intended behavior or acceptance criteria.
    #[arg(long)]
    intent: Option<String>,
    /// Override the Codex model.
    #[arg(long)]
    model: Option<String>,
    /// Attach a committed text file from the head by repository-relative path. Repeatable.
    #[arg(long, value_name = "PATH")]
    context: Vec<String>,
    /// Find supporting excerpts outside the patch at the head commit.
    #[arg(long)]
    related: bool,
    /// Include experimental name-matched source excerpts from the head commit.
    #[arg(long)]
    with_definitions: bool,
    /// Audit reported triggers. With --related, allow one more call for missing definitions.
    #[arg(long)]
    verify: bool,
    /// Print one machine-readable report.
    #[arg(long)]
    json: bool,
}

fn run(args: &Args) -> Result<Report> {
    let (base, head, mut intent) = match args.pr {
        Some(number) => github::resolve(number)?,
        None => (
            args.base.clone().expect("clap requires --base or --pr"),
            args.head.clone().unwrap_or_else(|| "HEAD".into()),
            String::new(),
        ),
    };
    if let Some(text) = &args.intent {
        intent.push_str(text);
    }
    let scope = git::Scope::resolve(&base, &head, args.since.as_deref())?;
    review::run(scope, &intent, args)
}

fn main() -> ExitCode {
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(error) if error.use_stderr() && std::env::args_os().any(|s| s == "--json") => {
            println!(
                "{}",
                serde_json::json!({"status":"error","error":error.to_string()})
            );
            return ExitCode::from(2);
        }
        Err(error) => error.exit(),
    };
    match run(&args) {
        Ok(report) => {
            if args.json {
                println!("{}", serde_json::json!(report));
            } else {
                report.print();
            }
            report.exit_code()
        }
        Err(error) => {
            if args.json {
                println!(
                    "{}",
                    serde_json::json!({"status": "error", "error": format!("{error:#}")})
                );
            } else {
                eprintln!("review: {error:#}");
            }
            ExitCode::from(2)
        }
    }
}
