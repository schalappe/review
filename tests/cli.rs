#![cfg(unix)]

use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use tempfile::TempDir;

struct Repo(TempDir);

impl Repo {
    fn new() -> Self {
        let repo = Repo(tempfile::tempdir().unwrap());
        repo.git(&["init", "-q", "-b", "main"]);
        repo.write("REVIEW.md", "Preserve the active contract.");
        repo.write("item [1].py", "def read():\n    return 1\n");
        repo.commit();
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        let result = Command::new("git")
            .current_dir(self.0.path())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    }

    fn write(&self, path: &str, data: &str) {
        fs::write(self.0.path().join(path), data).unwrap();
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "snapshot"]);
    }

    fn bin(&self, name: &str, script: &str) {
        let file = self.0.path().join("bin").join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, format!("#!/bin/sh\nset -eu\n{script}\n")).unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
    }

    fn answer(&self, findings: Value) {
        let out = json!({"findings": findings});
        self.bin(
            "codex",
            &format!(
                r#"
test "$1" = exec
test -s schema.json
test ! -d .git
cat > '{}/prompt'
printf '%s' '{out}' > answer
"#,
                self.0.path().display()
            ),
        );
    }

    fn prompt(&self) -> Value {
        let prompt = fs::read_to_string(self.0.path().join("prompt")).unwrap();
        serde_json::from_str(prompt.lines().last().unwrap()).unwrap()
    }

    fn run(&self, args: &[&str], code: i32) -> Value {
        let bin = self.0.path().join("bin");
        if !bin.join("codex").exists() {
            self.bin("codex", "echo 'unexpected model invocation' >&2; exit 99");
        }
        let path = std::env::join_paths(
            std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        let subdir = self.0.path().join("nested");
        fs::create_dir_all(&subdir).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_review"))
            .current_dir(subdir)
            .env("PATH", path)
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

fn finding(line: usize, side: &str, trigger: &str) -> Value {
    json!({"file":"item [1].py","line":line,"side":side,"severity":"major",
           "title":"Lost result","trigger":trigger,"introduced_by":"Removed return",
           "impact":"No value","fix":"Restore value"})
}

#[test]
fn pins_both_revisions_and_loads_review_guide_from_merge_base() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.write("REVIEW.md", "Changed guide");
    repo.write("item [1].py", "def read():\n    return 2\n");
    repo.commit();
    let head = repo.git(&["rev-parse", "HEAD"]);
    repo.write("item [1].py", "uncommitted");
    repo.answer(json!([]));
    let out = repo.run(&["--base", "HEAD^", "--intent", "Real intent"], 0);
    assert_eq!(out["status"], "complete");
    assert_eq!(out["head"], head);
    assert_eq!(out["merge_base"], base);
    let data = repo.prompt();
    assert_eq!(data["review_criteria"], "Preserve the active contract.");
    assert_eq!(data["intent"], "Real intent");
    assert_eq!(
        data["patches"]["item [1].py"],
        "@@ -1,2 +1,2 @@\n def read():\n-2     return 1\n+2     return 2\n"
    );
}

#[test]
fn deletion_only_preserves_distinct_triggers() {
    let repo = Repo::new();
    repo.git(&["rm", "item [1].py"]);
    repo.commit();
    let a = finding(2, "old", "first call");
    let b = finding(2, "old", "retry");
    repo.answer(json!([a, b, a]));
    let out = repo.run(&["--base", "HEAD^"], 1);
    assert_eq!(out["findings"], json!([a, b]));
    assert!(
        repo.prompt()["patches"]["item [1].py"]
            .as_str()
            .unwrap()
            .contains("-2     return 1")
    );
}

#[test]
fn invalid_findings_cannot_erase_valid_evidence_or_report_success() {
    let repo = Repo::new();
    repo.write("item [1].py", "def read():\n    return 0");
    repo.commit();
    let valid = finding(2, "new", "first call");
    let mut foreign = valid.clone();
    foreign["file"] = json!("foreign.py");
    repo.answer(json!([
        finding(1, "new", "context line"),
        valid,
        foreign,
        {},
        finding(3, "old", "invalid")
    ]));
    let out = repo.run(&["--base", "HEAD^"], 2);
    assert_eq!(out["status"], "incomplete");
    assert_eq!(out["findings"], json!([valid]));
    assert_eq!(out["errors"].as_array().unwrap().len(), 4);
}

#[test]
fn binary_changes_are_incomplete() {
    let repo = Repo::new();
    repo.write("sample", "\0abc");
    repo.commit();
    let out = repo.run(&["--base", "HEAD^"], 2);
    assert_eq!(out["status"], "incomplete");
    assert!(out["coverage"]["excluded"]["sample"].is_string());
    assert_eq!(out["coverage"]["reviewed"], json!([]));
}

#[test]
fn explicit_since_reviews_only_the_requested_range() {
    let repo = Repo::new();
    repo.write("a", "first");
    repo.commit();
    repo.write("b", "second");
    repo.commit();
    repo.answer(json!([]));
    let out = repo.run(&["--base", "HEAD~2", "--since", "HEAD^"], 0);
    assert_eq!(out["coverage"]["reviewed"], json!(["b"]));
    assert_eq!(repo.prompt()["incremental"], true);
    let out = repo.run(
        &["--base", "HEAD~2", "--head", "HEAD^", "--since", "HEAD"],
        2,
    );
    assert!(out["error"].as_str().unwrap().contains("--since"));
}

#[test]
fn a_pr_resolves_to_pinned_git_objects_even_if_local_head_moves() {
    let repo = Repo::new();
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.write("change", "one");
    repo.commit();
    let head = repo.git(&["rev-parse", "HEAD"]);
    repo.write("later", "two");
    repo.commit();
    let metadata = json!({"title":"Update","body":"PR intent","baseRefOid":base,"headRefOid":head});
    repo.bin(
        "gh",
        &format!(r#"test "$1 $2 $3" = "pr view 42"; printf '%s' '{metadata}'"#),
    );
    repo.answer(json!([]));
    let out = repo.run(&["--pr", "42"], 0);
    assert_eq!(out["head"], head);
    assert_eq!(out["coverage"]["reviewed"], json!(["change"]));
    assert_eq!(repo.prompt()["intent"], "Update\nPR intent\n");
}

#[test]
fn model_failures_and_invalid_json_are_errors() {
    let repo = Repo::new();
    repo.write("change", "one");
    repo.commit();
    repo.bin(
        "codex",
        r#"echo '{"type":"turn.failed","error":{"message":"quota exceeded"}}'; exit 1"#,
    );
    let out = repo.run(&["--base", "HEAD^"], 2);
    assert_eq!(out["status"], "error");
    assert!(out["error"].as_str().unwrap().contains("quota exceeded"));
    repo.bin("codex", "echo '{}' > answer");
    assert_eq!(repo.run(&["--base", "HEAD^"], 2)["status"], "error");
}

#[test]
fn empty_or_oversized_inputs_do_not_call_codex() {
    let repo = Repo::new();
    repo.answer(json!([]));
    assert_eq!(repo.run(&["--base", "HEAD"], 2)["status"], "error");
    repo.write("huge", &"abc".repeat(90000));
    repo.commit();
    assert_eq!(repo.run(&["--base", "HEAD^"], 2)["status"], "error");
    assert!(!repo.0.path().join("prompt").exists());
}

#[test]
fn json_argument_errors_are_machine_readable() {
    let repo = Repo::new();
    let out = repo.run(&["--base", "HEAD^", "--pr", "42"], 2);
    assert_eq!(out["status"], "error");
    assert!(out["error"].as_str().unwrap().contains("--pr"));
}

#[test]
fn mode_changes_and_gitlinks_cannot_look_fully_reviewed() {
    let repo = Repo::new();
    repo.write("item [1].py", "def read():\n    return 3\n");
    fs::set_permissions(
        repo.0.path().join("item [1].py"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    repo.git(&["add", "-A"]);
    let head = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("160000,{head},sub"),
    ]);
    repo.git(&["commit", "-qm", "mode and gitlink"]);
    repo.answer(json!([]));
    let out = repo.run(&["--base", "HEAD^"], 2);
    assert_eq!(out["status"], "incomplete");
    assert_eq!(out["coverage"]["excluded"]["sub"], "submodule");
    assert!(
        out["errors"][0]
            .as_str()
            .unwrap()
            .contains("Executable bit")
    );
    assert!(repo.prompt()["patches"]["item [1].py"].is_string());
}

#[test]
fn blank_context_survives_local_git_configuration() {
    let repo = Repo::new();
    repo.git(&["config", "diff.suppressBlankEmpty", "true"]);
    repo.write("test", "old\n\nend\n");
    repo.commit();
    repo.write("test", "new\n\nend\n");
    repo.commit();
    repo.answer(json!([]));
    assert_eq!(repo.run(&["--base", "HEAD^"], 0)["status"], "complete");
    assert!(
        repo.prompt()["patches"]["test"]
            .as_str()
            .unwrap()
            .contains("\n \n end")
    );
}

#[test]
fn symlink_and_credential_contents_are_excluded() {
    let repo = Repo::new();
    repo.write(".env.local", "must stay local");
    std::os::unix::fs::symlink("symlink target", repo.0.path().join("shortcut")).unwrap();
    repo.write("safe", "safe");
    repo.commit();
    repo.answer(json!([]));
    let out = repo.run(&["--base", "HEAD^"], 2);
    assert_eq!(out["coverage"]["reviewed"], json!(["safe"]));
    let prompt = repo.prompt().to_string();
    assert!(!prompt.contains("must stay local"));
    assert!(!prompt.contains("symlink target"));
}

#[test]
fn branch_review_uses_the_fork_point_and_survives_multiple_hunks() {
    let repo = Repo::new();
    let original = (1..=50).map(|i| format!("row {i}\n")).collect::<String>();
    repo.write("item [1].py", &original);
    repo.commit();
    let fork = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["switch", "-c", "feature"]);
    repo.write(
        "item [1].py",
        &original
            .replace("row 1\n", "first\nsecond\n")
            .replace("row 50\n", "last\n"),
    );
    repo.commit();
    repo.git(&["switch", "main"]);
    repo.write("base-only", "other branch");
    repo.commit();
    repo.answer(json!([
        finding(51, "new", "last"),
        finding(50, "old", "removed")
    ]));
    let out = repo.run(&["--base", "main", "--head", "feature"], 1);
    assert_eq!(out["merge_base"], fork);
    assert_eq!(out["coverage"]["reviewed"], json!(["item [1].py"]));
    assert_eq!(out["findings"].as_array().unwrap().len(), 2);
}

#[test]
fn context_is_opt_in_and_limited_to_committed_helpers_in_the_changed_file() {
    let repo = Repo::new();
    let source = format!(
        "def checked_value(raw):\n    return raw.strip()\n\ndef unrelated():\n    return 'unrelated'\n{}def read():\n    return 1\n",
        "\n".repeat(16)
    );
    repo.write("item [1].py", &source);
    repo.write(
        "helpers.py",
        "def checked_value(raw):\n    return 'other module'\n",
    );
    repo.commit();
    repo.write(
        "item [1].py",
        &source.replace("return 1", "return checked_value('x')"),
    );
    repo.commit();
    repo.write(
        "item [1].py",
        "def checked_value(raw):\n    return 'uncommitted'\n",
    );
    repo.answer(json!([]));
    repo.run(&["--base", "HEAD^"], 0);
    assert!(repo.prompt().get("definitions").is_none());
    repo.answer(json!([finding(1, "new", "call")]));
    let out = repo.run(&["--base", "HEAD^", "--with-definitions"], 2);
    assert_eq!(out["status"], "incomplete");
    assert_eq!(out["coverage"]["reviewed"], json!(["item [1].py"]));
    assert_eq!(
        repo.prompt()["definitions"],
        json!([{"file":"item [1].py","line":1,"text":"def checked_value(raw):\n    return raw.strip()\n"}])
    );
}

#[test]
fn adjacent_helpers_keep_their_own_bodies() {
    let repo = Repo::new();
    let source = format!(
        "class Values {{\n    public int currentValue() {{\n        return 2;\n    }}\n    public int adjustedValue(int x) {{\n        return x + 1;\n    }}\n{}    int count() {{\n        return 0;\n    }}\n}}\n",
        "\n".repeat(12)
    );
    repo.write("Values.java", &source);
    repo.commit();
    repo.write(
        "Values.java",
        &source.replace("return 0", "return adjustedValue(currentValue())"),
    );
    repo.commit();
    repo.answer(json!([]));
    repo.run(&["--base", "HEAD^", "--with-definitions"], 0);
    let data = repo.prompt();
    let defs = data["definitions"].as_array().unwrap();
    assert_eq!(defs.len(), 2);
    assert!(defs[0]["text"].as_str().unwrap().contains("return 2"));
    assert!(defs[1]["text"].as_str().unwrap().contains("return x + 1"));
}

#[test]
fn missing_helper_is_not_a_failed_review() {
    let repo = Repo::new();
    repo.write(
        "item [1].py",
        "def read():\n    return external_module.normalized_value(4)\n",
    );
    repo.commit();
    repo.answer(json!([]));
    assert_eq!(
        repo.run(&["--base", "HEAD^", "--with-definitions"], 0)["status"],
        "complete"
    );
    assert!(repo.prompt().get("definitions").is_none());
}

#[test]
fn related_context_links_callers_and_contracts_without_extending_review_scope() {
    let repo = Repo::new();
    repo.write(
        "pipeline.jl",
        "function integrate_signal(sample_bins)\n  sum(sample_bins)\nend\n",
    );
    repo.write(
        "consumer.jl",
        "include(\"pipeline.jl\")\nreading = integrate_signal(measurements)\n",
    );
    repo.write(
        "units.md",
        "integrate_signal takes sample_bins in seconds.\n",
    );
    repo.write("other.jl", "integrate_signal(unrelated)\n");
    repo.write("credentials.txt", "pipeline integrate_signal sensitive");
    repo.write("binary", "pipeline integrate_signal\0hidden");
    std::os::unix::fs::symlink("pipeline integrate_signal", repo.0.path().join("link")).unwrap();
    repo.commit();
    repo.write(
        "pipeline.jl",
        "function integrate_signal(sample_bins)\n  sum(sample_bins) / 1000\nend\n",
    );
    repo.commit();
    repo.write("consumer.jl", "uncommitted");
    repo.answer(json!([]));
    repo.run(&["--base", "HEAD^"], 0);
    assert!(repo.prompt().get("context").is_none());
    let mut invalid = finding(1, "new", "call");
    invalid["file"] = json!("consumer.jl");
    repo.answer(json!([invalid]));
    let result = repo.run(&["--base", "HEAD^", "--related"], 2);
    assert_eq!(result["coverage"]["reviewed"], json!(["pipeline.jl"]));
    assert_eq!(result["status"], "incomplete");
    let prompt = repo.prompt();
    let context = prompt["context"].as_array().unwrap();
    assert_eq!(context.len(), 2, "{context:?}");
    assert!(context.iter().any(
        |e| e["file"] == "consumer.jl" && e["text"].as_str().unwrap().contains("measurements")
    ));
    assert!(
        context
            .iter()
            .any(|e| e["file"] == "units.md" && e["text"].as_str().unwrap().contains("seconds"))
    );
    assert_eq!(result["coverage"]["context"].as_array().unwrap().len(), 2);
    assert!(!result.to_string().contains("measurements"));
}

#[test]
fn explicit_context_is_literal_pinned_and_never_silently_dropped() {
    let repo = Repo::new();
    repo.write("units [1]", "Angles are in radians.\n");
    repo.write("units 1", "Other contract");
    repo.write("schema", "angle: float");
    repo.write("credentials.txt", "private");
    repo.write("data", "x\0y");
    repo.write("large", &"x".repeat(256000));
    std::os::unix::fs::symlink("schema", repo.0.path().join("sym")).unwrap();
    repo.commit();
    repo.write("item [1].py", "def read():\n    return 3\n");
    repo.commit();
    repo.write("schema", "changed in checkout");
    repo.answer(json!([]));
    for path in [
        "absent",
        "credentials.txt",
        "sym",
        "data",
        "large",
        "../schema",
        "/tmp/schema",
        ".",
    ] {
        let out = repo.run(&["--base", "HEAD^", "--context", path], 2);
        assert_eq!(out["status"], "error", "{path}");
        assert!(!repo.0.path().join("prompt").exists());
    }
    let report = repo.run(
        &[
            "--base",
            "HEAD^",
            "--context",
            "units [1]",
            "--context",
            "schema",
            "--context",
            "schema",
        ],
        0,
    );
    let context = repo.prompt()["context"].clone();
    assert_eq!(context.as_array().unwrap().len(), 2);
    assert!(context.to_string().contains("Angles are in radians."));
    assert!(context.to_string().contains("angle: float"));
    assert_eq!(report["coverage"]["reviewed"], json!(["item [1].py"]));
}

#[test]
fn related_uses_deleted_names_and_handles_no_matches() {
    let repo = Repo::new();
    repo.write(
        "shapes.ex",
        "def surface_area(mesh_faces), do: length(mesh_faces)\n",
    );
    repo.write(
        "scene.ex",
        "import shapes\nexported = surface_area(vertices)\n",
    );
    repo.commit();
    repo.git(&["rm", "shapes.ex"]);
    repo.commit();
    repo.answer(json!([]));
    repo.run(&["--base", "HEAD^", "--related"], 0);
    assert_eq!(repo.prompt()["context"][0]["file"], "scene.ex");
    repo.write("unique.R", "unseen_helper <- function(local_signal) 0\n");
    repo.commit();
    repo.run(&["--base", "HEAD^", "--related"], 0);
    assert!(repo.prompt().get("context").is_none());
}

#[test]
fn shared_keywords_do_not_hide_the_schema() {
    let repo = Repo::new();
    for i in 0..40 {
        repo.write(
            &format!("other-{i}.sql"),
            "SELECT category FROM items WHERE visible = 1;\n",
        );
    }
    repo.write(
        "schema.sql",
        "CREATE TABLE run_samples (reading_id INT, input_value INT);\n",
    );
    repo.write("unrelated.sql", "SELECT reading_id FROM other_table;\n");
    repo.commit();
    repo.write(
        "query.sql",
        "SELECT reading_id FROM run_samples WHERE input_value > 1;\n",
    );
    repo.commit();
    repo.answer(json!([]));
    let out = repo.run(&["--base", "HEAD^", "--related"], 0);
    assert_eq!(
        out["coverage"]["context"],
        json!([{"file":"schema.sql","line":1,"end_line":1,"origin":"related"}])
    );
}

#[test]
fn paired_signals_must_come_from_one_hunk() {
    let repo = Repo::new();
    repo.write("other.txt", "first_symbol and second_symbol\n");
    let original = format!("start\n{}end\n", "blank\n".repeat(32));
    repo.write("source", &original);
    repo.commit();
    repo.write(
        "source",
        &original
            .replace("start", "first_symbol")
            .replace("end", "second_symbol"),
    );
    repo.commit();
    repo.answer(json!([]));
    repo.run(&["--base", "HEAD^", "--related"], 0);
    assert!(repo.prompt().get("context").is_none());
}

#[test]
fn explicit_files_take_priority_over_automatic_excerpts_and_do_not_repeat() {
    let repo = Repo::new();
    repo.write("dispatch", "load_dataset(shard_count)\n");
    repo.write("user-guide", "load_dataset(shard_count)\n");
    repo.write(
        "archive",
        &format!("load_dataset(shard_count)\n{}\n", "x".repeat(3000)),
    );
    repo.write("manual", &"m".repeat(252000));
    repo.commit();
    repo.write("dispatch", "load_dataset(shard_count + 1)\n");
    repo.commit();
    repo.answer(json!([]));
    let out = repo.run(
        &[
            "--base",
            "HEAD^",
            "--context",
            "user-guide",
            "--context",
            "manual",
            "--related",
        ],
        0,
    );
    assert_eq!(out["coverage"]["context"].as_array().unwrap().len(), 2);
    assert_eq!(repo.prompt()["context"].as_array().unwrap().len(), 2);
    assert!(!repo.prompt().to_string().contains("archive"));
}

#[test]
fn context_uses_requested_head_even_when_a_new_commit_changes_the_contract() {
    let repo = Repo::new();
    repo.write("spec", "combine_rows(input_rows) preserves order");
    repo.commit();
    repo.write("filter", "combine_rows(input_rows)\n");
    repo.commit();
    repo.write("spec", "combine_rows(input_rows) reorders the data");
    repo.commit();
    repo.answer(json!([]));
    repo.run(&["--base", "HEAD~2", "--head", "HEAD^", "--related"], 0);
    assert_eq!(
        repo.prompt()["context"][0]["text"],
        "combine_rows(input_rows) preserves order"
    );
}

#[test]
fn rare_calls_beat_early_duplicates_and_shared_templates() {
    let repo = Repo::new();
    for i in 0..40 {
        repo.write(
            &format!("aaa-{i}.txt"),
            &format!(
                "shared_event(common_field)\ninitialize the default response payload for variant{i}"
            ),
        );
    }
    repo.write(
        "zz_test_detector.rb",
        "require 'detector'\ncalibrate_signal(reference_reading)\n",
    );
    repo.commit();
    repo.write(
        "detector.rb",
        "def calibrate_signal(reference_reading)\n  shared_event(common_field)\nend\n",
    );
    repo.commit();
    repo.answer(json!([]));
    repo.run(&["--base", "HEAD^", "--related"], 0);
    let data = repo.prompt();
    let entries = data["context"].as_array().unwrap();
    assert_eq!(entries[0]["file"], "zz_test_detector.rb");
    assert_eq!(entries.len(), 2, "{entries:?}");
}

#[test]
fn header_symbol_leads_to_matching_test_after_many_incidental_matches() {
    let repo = Repo::new();
    let source = format!(
        "def estimate_noise(samples):\n{}    return normalize_value(samples)\n",
        "    pass\n".repeat(12)
    );
    repo.write("audio.py", &source);
    repo.write(
        "test_audio.py",
        &format!(
            "{}estimate_noise([1, 2])\n",
            "normalize_value(3)\n".repeat(100)
        ),
    );
    repo.commit();
    repo.write(
        "audio.py",
        &source.replace("normalize_value(samples)", "normalize_value(samples) * 2"),
    );
    repo.commit();
    repo.answer(json!([]));
    repo.run(&["--base", "HEAD^", "--related"], 0);
    assert!(
        repo.prompt()["context"][0]["text"]
            .as_str()
            .unwrap()
            .contains("estimate_noise([1, 2])")
    );
}

fn check(index: usize, verdict: &str) -> Value {
    json!({"index":index,"verdict":verdict,"file":"item [1].py","citation":"+2","before":"one","after":"two","reason":"changed output"})
}

fn audit_repo(findings: Value, checks: Value) -> Repo {
    let repo = Repo::new();
    repo.write("item [1].py", "def read():\n    return 2\n");
    repo.commit();
    answer_audit(&repo, findings, checks);
    repo
}

fn answer_audit(repo: &Repo, findings: Value, checks: Value) {
    repo.bin(
        "codex",
        &format!(
            r#"
if grep -q '"checks"' schema.json; then
    cat > '{0}/audit'
    printf '%s' '{1}' > answer
else
    cat > '{0}/review'
    printf '%s' '{2}' > answer
fi
"#,
            repo.0.path().display(),
            json!({"checks":checks}),
            json!({"findings":findings})
        ),
    );
}

#[test]
fn verification_routes_each_candidate_and_reuses_the_original_evidence() {
    let repo = audit_repo(
        json!([
            finding(2, "new", "first"),
            finding(2, "new", "second"),
            finding(2, "new", "third")
        ]),
        json!([
            check(2, "needs_test"),
            check(0, "supported"),
            check(1, "refuted")
        ]),
    );
    let result = repo.run(&["--verify", "--base", "HEAD^"], 2);
    assert_eq!(result["status"], "incomplete");
    assert_eq!(result["findings"][0]["trigger"], "first");
    assert_eq!(result["refuted"][0]["trigger"], "second");
    assert_eq!(result["needs_test"][0]["trigger"], "third");
    assert_eq!(
        result["needs_test"][0]["verification"]["reason"],
        "changed output"
    );
    assert_eq!(result["errors"], json!([]));
    let input = |name| -> Value {
        let prompt = fs::read_to_string(repo.0.path().join(name)).unwrap();
        serde_json::from_str(prompt.lines().last().unwrap()).unwrap()
    };
    let mut audit = input("audit");
    let candidates = audit.as_object_mut().unwrap().remove("candidates").unwrap();
    assert_eq!(candidates.as_array().unwrap().len(), 3);
    assert_eq!(audit, input("review"));
}

#[test]
fn verification_never_discards_candidates_on_invalid_checks() {
    let proposal = finding(2, "new", "first");
    let other = finding(2, "new", "second");
    let mut wrong = check(0, "refuted");
    wrong["citation"] = json!("+2     return 22");
    let mut other_file = check(0, "supported");
    other_file["file"] = json!("unrelated.py");
    let mut other_line = check(0, "supported");
    other_line["citation"] = json!("+20");
    let mut same = check(0, "supported");
    same["after"] = same["before"].clone();
    for checks in [
        json!([]),
        json!([check(0, "refuted"), check(0, "supported")]),
        json!([wrong, check(1, "refuted")]),
        json!([other_file, check(1, "refuted")]),
        json!([other_line, check(1, "refuted")]),
        json!([same, check(1, "supported")]),
    ] {
        let original = json!([proposal, other]);
        let repo = audit_repo(original.clone(), checks);
        let result = repo.run(&["--base", "HEAD^", "--verify"], 2);
        assert_eq!(result["status"], "incomplete");
        assert_eq!(result["findings"], original);
        assert!(
            result["errors"][0]
                .as_str()
                .unwrap()
                .contains("Verification failed")
        );
    }
}

#[test]
fn verification_is_optional_and_skips_empty_reports() {
    let repo = audit_repo(json!([]), json!([]));
    repo.run(&["--base", "HEAD^", "--verify"], 0);
    assert!(!repo.0.path().join("audit").exists());
    let repo = audit_repo(
        json!([finding(2, "new", "call")]),
        json!([check(0, "refuted")]),
    );
    repo.run(&["--base", "HEAD^"], 1);
    assert!(!repo.0.path().join("audit").exists());
    let result = repo.run(&["--base", "HEAD^", "--verify"], 0);
    assert_eq!(result["findings"], json!([]));
    assert_eq!(result["refuted"][0]["verification"]["verdict"], "refuted");
}

#[test]
fn preserve_distinct_comparisons_and_find_imports_beyond_the_shortlist() {
    let repo = Repo::new();
    for i in 0..40 {
        repo.write(&format!("aaa-{i}.txt"), "input_rows price_list\n");
    }
    for (name, op) in [("low", "<"), ("high", ">")] {
        repo.write(&format!("zzz-{name}.py"),&format!("from cart import compute_total\nreturn compute_total(input_rows, price_list, currency_code, decimal_places) {op} 0\n"));
    }
    repo.write(
        "zzz-import.py",
        "from cart import compute_total\nvalue = compute_total(rows)\n",
    );
    repo.commit();
    repo.write(
        "cart.py",
        "def compute_total(input_rows, price_list, currency_code, decimal_places):\n    return 0\n",
    );
    repo.commit();
    repo.answer(json!([]));
    repo.run(&["--base", "HEAD^", "--related"], 0);
    let data = repo.prompt();
    let files: Vec<_> = data["context"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["file"].as_str().unwrap())
        .collect();
    for file in ["zzz-low.py", "zzz-high.py", "zzz-import.py"] {
        assert!(files.contains(&file), "{files:?}");
    }
}

#[test]
fn verifier_failure_is_incomplete_and_preserves_every_original_finding() {
    let repo = Repo::new();
    repo.write("item [1].py", "def read():\n    return 2\n");
    repo.commit();
    let original = json!([finding(2, "old", "first")]);
    repo.bin(
        "codex",
        &format!(
            r#"
cat >/dev/null
if grep -q '"checks"' schema.json; then
    echo "verification unavailable" >&2
    exit 1
fi
printf '%s' '{}' > answer
"#,
            json!({"findings":original})
        ),
    );
    let out = repo.run(&["--base", "HEAD^", "--verify"], 2);
    assert_eq!(out["status"], "incomplete");
    assert_eq!(out["findings"], original);
    assert!(
        out["errors"][0]
            .as_str()
            .unwrap()
            .contains("verification unavailable")
    );
}

#[test]
fn old_side_citations_are_supported_and_never_accepted_as_new_side() {
    let mut decision = check(0, "supported");
    decision["citation"] = json!("-2");
    let valid = audit_repo(json!([finding(2, "old", "broken")]), json!([decision]));
    let out = valid.run(&["--base", "HEAD^", "--verify"], 1);
    assert_eq!(out["findings"][0]["verification"]["verdict"], "supported");
    assert_eq!(
        out["findings"][0]["verification"]["citation"],
        "-2     return 1"
    );
    let wrong = audit_repo(json!([finding(2, "new", "broken")]), json!([decision]));
    assert_eq!(
        wrong.run(&["--base", "HEAD^", "--verify"], 2)["status"],
        "incomplete"
    );
}

#[test]
fn verification_preserves_mixed_indent_and_trailing_spaces_from_the_diff() {
    let repo = audit_repo(
        json!([finding(2, "new", "value")]),
        json!([check(0, "supported")]),
    );
    repo.write("item [1].py", "def read():\n  \t\treturn \"a  b\"  \n");
    repo.git(&["commit", "-qm", "mixed indentation", "--", "item [1].py"]);
    let result = repo.run(&["--verify", "--base", "HEAD^"], 1);
    let verification = &result["findings"][0]["verification"];
    assert_eq!(verification["citation"], "+2   \t\treturn \"a  b\"  ");
    assert!(verification.get("file").is_none());
}

#[test]
fn generated_results_do_not_displace_a_caller_or_hide_explicit_context() {
    let repo = Repo::new();
    let body = "from signal_math import estimate_signal\nestimate_signal(raw_samples)\n";
    for dir in ["compiled", "generated", "src"] {
        fs::create_dir(repo.0.path().join(dir)).unwrap();
    }
    for i in 0..40 {
        repo.write(&format!("compiled/chart{i}.js"), body);
    }
    repo.write("generated/model.py", body);
    repo.write("client.min.js", body);
    repo.write("vendor.pb.go", body);
    repo.write(
        "auto.py",
        &format!("# Code generated by tools. DO NOT EDIT.\n{body}"),
    );
    repo.write("long.py", &format!("{}\n{body}", "x".repeat(260_000)));
    repo.write("src/caller.py", body);
    repo.commit();
    repo.write("signal_math.py", "def estimate_signal(raw_samples): pass\n");
    repo.write("compiled/changed.js", "export const version = 2;\n");
    repo.commit();
    repo.answer(json!([]));
    let out = repo.run(
        &[
            "--base",
            "HEAD^",
            "--related",
            "--context",
            "generated/model.py",
        ],
        0,
    );
    let input = repo.prompt();
    let context = input["context"].as_array().unwrap();
    assert_eq!(context.len(), 2, "{context:?}");
    assert_eq!(context[0]["file"], "generated/model.py");
    assert_eq!(context[1]["file"], "src/caller.py");
    assert_eq!(out["coverage"]["related"]["files"], 3);
    assert_eq!(
        out["coverage"]["reviewed"],
        json!(["compiled/changed.js", "signal_math.py"])
    );
}

#[test]
fn related_search_prioritizes_nearby_callers_within_the_byte_budget() {
    let repo = Repo::new();
    let root = repo.0.path();
    fs::create_dir(root.join("src")).unwrap();
    repo.write(
        "src/caller.py",
        "from signal_math import estimate_signal\nestimate_signal(raw_samples)\n",
    );
    fs::write(root.join("a.bin"), vec![0; 256_000]).unwrap();
    for i in 0..132 {
        fs::hard_link(root.join("a.bin"), root.join(format!("a{i}.bin"))).unwrap();
    }
    repo.commit();
    repo.write(
        "src/signal_math.py",
        "def estimate_signal(raw_samples): pass\n",
    );
    repo.commit();
    repo.answer(json!([]));
    let result = repo.run(&["--base", "HEAD^", "--related"], 0);
    let coverage = &result["coverage"];
    assert_eq!(coverage["related"]["limit"], "bytes");
    assert!(coverage["related"]["bytes"].as_u64().unwrap() <= 32 * 1024 * 1024);
    assert_eq!(coverage["context"][0]["file"], "src/caller.py");
    assert_eq!(result["status"], "complete");
}

#[test]
fn related_follows_a_typed_field_to_its_documented_parent() {
    let repo = Repo::new();
    let policy = "/** With no threshold, keep all readings. */";
    repo.write(
        "instrument.ts",
        &format!("interface Limits {{\n  {policy}\n  threshold?: number;\n}}\n{}export interface Probe extends Limits {{}}\n", "\n".repeat(35)),
    );
    repo.write("other.ts", "interface Probe {}\ninterface Unrelated {\n  /** Always discard the sample. */\n  threshold?: number;\n}\n");
    repo.write(
        "caller.ts",
        "import {sampleReading} from './sensor';\nsampleReading(activeProbe);\n",
    );
    for i in 0..40 {
        repo.write(
            &format!("example{i}.ts"),
            &format!("sampleReading(activeProbe, {i})\n"),
        );
    }
    repo.commit();
    repo.write("sensor.ts", "export function sampleReading(activeProbe: Probe) {\n  return activeProbe.threshold ?? 10;\n}\n");
    repo.commit();
    repo.write("instrument.ts", "uncommitted");
    repo.answer(json!([]));
    let out = repo.run(&["--base", "HEAD^", "--related"], 0);
    let data = repo.prompt();
    let context = data["context"].as_array().unwrap();
    let declaration = context
        .iter()
        .find(|e| e["file"] == "instrument.ts")
        .expect("missing field contract");
    assert_eq!(declaration["contract_hint"], "field");
    assert!(declaration["text"].as_str().unwrap().contains(policy));
    assert!(
        declaration["text"]
            .as_str()
            .unwrap()
            .contains("threshold?: number")
    );
    assert!(
        context
            .iter()
            .any(|e| e["file"] == "caller.ts" && e.get("contract_hint").is_none())
    );
    assert!(context.iter().any(|e| e["file"] == "instrument.ts"
        && e["contract_hint"] == "inheritance"
        && e["line"] == 40
        && e["text"].as_str().unwrap().contains("Probe extends Limits")));
    assert!(!data.to_string().contains("Always discard"));
    assert!(context.len() <= 6);
    assert_eq!(out["coverage"]["reviewed"], json!(["sensor.ts"]));
}

#[test]
fn related_recovers_documented_fields_even_without_mixed_case_names() {
    let repo = Repo::new();
    repo.write(
        "types.rs",
        "pub struct Window {\n    /// A zero width disables smoothing.\n    pub width: usize,\n}\n",
    );
    repo.write(
        "guide.md",
        "The `Window.width` parameter counts input samples.\n",
    );
    repo.write(
        "unrelated.md",
        "The `Chart.width` parameter counts pixels.\n",
    );
    repo.write(
        "other.rs",
        "pub struct Chart {\n    /// Pixel width.\n    pub width: usize,\n}\n",
    );
    repo.commit();
    repo.write(
        "plot.rs",
        "fn draw(w: &Window) -> usize {\n    w.width.max(1)\n}\n",
    );
    repo.commit();
    repo.answer(json!([]));
    repo.run(&["--base", "HEAD^", "--related"], 0);
    let data = repo.prompt();
    assert!(data.to_string().contains("disables smoothing"), "{data}");
    assert!(!data.to_string().contains("Pixel width"));
    assert!(data.to_string().contains("counts input samples"));
    assert!(!data.to_string().contains("counts pixels"));
}

#[test]
fn related_links_code_references_in_guides_and_diagnostics() {
    let repo = Repo::new();
    repo.write("formats.rst", "Time units\n----------\n\nUse ``ticks64`` with the ``units`` key to store ticks.\n\nThe default is the coarsest exact unit.\n");
    repo.write("sink.py", "CONVERSION_ERROR = (\n    \"The old format cannot store clock.ticks64 values \"\n    \"when the encoded integer exceeds the int32 range.\"\n)\n");
    repo.write(
        "unrelated.md",
        "The `units` field has no other limitations.\n",
    );
    repo.commit();
    repo.write(
        "write.py",
        "value = clock.ticks64(raw)\nrecord['units'] = clock.int32(value)\n",
    );
    repo.commit();
    repo.answer(json!([]));
    repo.run(&["--base", "HEAD^", "--related"], 0);
    let data = repo.prompt();
    assert!(data.to_string().contains("coarsest exact unit"), "{data}");
    assert!(data.to_string().contains("exceeds the int32 range"));
    assert_eq!(data["context"][0]["contract_hint"], "message");
    assert_eq!(data["context"][1]["contract_hint"], "guide");
    assert!(!data.to_string().contains("no other limitations"));
}

#[test]
fn contracts_reject_nested_fields_and_generic_constraints() {
    let repo = Repo::new();
    repo.write("limits.ts","interface Bounds {\n  /** An unrelated constraint. */\n  width: number;\n}\ninterface Window<T extends Bounds> {\n  child: {\n    /** A nested measurement. */\n    width: number;\n  };\n}\n");
    repo.write(
        "types.ts",
        "interface Other {\n  /** A different window. */\n  width: number;\n}\n",
    );
    repo.commit();
    repo.write("draw.ts", "function draw(w: Window) { return w.width; }\n");
    repo.commit();
    repo.answer(json!([]));
    repo.run(&["--base", "HEAD^", "--related"], 0);
    assert!(repo.prompt().get("context").is_none());
}

#[test]
fn a_distant_contract_and_a_caller_can_share_a_file() {
    let repo = Repo::new();
    repo.write("types.rs",&format!("use sensor::read_samples;\nread_samples(active_probe);\n{}pub struct Probe {{\n    /// A zero rate stops sampling.\n    pub rate: u32,\n}}\n","\n".repeat(40)));
    repo.commit();
    repo.write(
        "sensor.rs",
        "fn read_samples(active_probe: &Probe) -> u32 {\n    active_probe.rate.max(1)\n}\n",
    );
    repo.commit();
    repo.answer(json!([]));
    let out = repo.run(&["--base", "HEAD^", "--related"], 0);
    let list = out["coverage"]["context"].as_array().unwrap();
    assert_eq!(list.len(), 2, "{list:?}");
    assert_eq!(list[0]["line"], 1);
    assert_eq!(list[1]["line"], 43);
    assert_eq!(list[1]["end_line"], 45);
}

#[test]
fn contractual_evidence_cannot_be_assembled_across_unrelated_edits() {
    let repo = Repo::new();
    repo.write(
        "manual.md",
        "Use `ticks64` only with the `units` setting.\n",
    );
    repo.write("decoy.py", "    \"report.ticks64\", \"report.int32\"\n");
    repo.write(
        "message.py",
        "    \"The report.ticks64 value exceeds the int32 range.\"\n",
    );
    let gap = "pass\n".repeat(40);
    repo.write("read.py", &format!("old()\n{gap}old()\n"));
    repo.commit();
    repo.write(
        "read.py",
        &format!("report.ticks64(data)\n{gap}report.int32(data['units'])\n"),
    );
    repo.commit();
    repo.answer(json!([]));
    repo.run(&["--base", "HEAD^", "--related"], 0);
    assert!(repo.prompt().get("context").is_none());
}

#[test]
fn shared_caller_and_contract_reach_both_passes_once() {
    let repo = Repo::new();
    repo.write("probe.py","from sensor import read_samples\nclass Probe:\n    # Zero disables sampling.\n    period: int\nread_samples(active_probe)\n");
    repo.commit();
    repo.write(
        "item [1].py",
        "def read_samples(active_probe: Probe):\n    return max(1, active_probe.period)\n",
    );
    repo.write("test_probe.py", "assert read_samples(Probe(0)) == 1\n");
    repo.commit();
    answer_audit(
        &repo,
        json!([finding(2, "new", "sampling")]),
        json!([check(0, "refuted")]),
    );
    let out = repo.run(&["--base", "HEAD^", "--related", "--verify"], 0);
    for pass in ["review", "audit"] {
        let prompt = fs::read_to_string(repo.0.path().join(pass)).unwrap();
        let data: Value = serde_json::from_str(prompt.lines().last().unwrap()).unwrap();
        let context = data["context"].as_array().unwrap();
        assert_eq!(context.len(), 1);
        assert_eq!(context[0]["contract_hint"], "field");
        assert!(
            context[0]["text"]
                .as_str()
                .unwrap()
                .contains("read_samples(active_probe)")
        );
        assert!(
            data["patches"]["test_probe.py"]
                .as_str()
                .unwrap()
                .contains("== 1")
        );
    }
    assert!(out["coverage"]["context"][0].get("contract_hint").is_none());
    assert_eq!(out["coverage"]["context"][0]["origin"], "related");
}

fn lookup_repo(requests: Value, last: Value) -> Repo {
    let repo = Repo::new();
    repo.write("helper.py", "def measure(value):\n    return value * 7\n");
    repo.write(
        "copy.py",
        "def measure_more(value):\n    return value * 3\n",
    );
    repo.write(
        "generated.py",
        "# @generated\ndef measure(value):\n    return 40\n",
    );
    repo.write(".env", "def measure(value):\n    return 42\n");
    repo.commit();
    repo.write("item [1].py", "def read():\n    return measure(2)\n");
    repo.commit();
    repo.write("helper.py", "def measure(value):\n    return 999\n");
    let mut pending = check(1, "needs_test");
    pending["missing"] = requests;
    let mut settled = check(0, "supported");
    settled["missing"] = json!([{"file":"","symbol":"measure"}]);
    repo.bin(
        "codex",
        &format!(
            r#"
dir='{0}'
if ! grep -q '"checks"' schema.json; then
    cat > "$dir/first"
    printf '%s' '{1}' > answer
elif test ! -f "$dir/audit"; then
    cat > "$dir/audit"
    printf '%s' '{2}' > answer
else
    test ! -f "$dir/final"
    cat > "$dir/final"
    printf '%s' '{3}' > answer
fi
"#,
            repo.0.path().display(),
            json!({"findings":[finding(2,"new","settled"),finding(2,"new","pending")]}),
            json!({"checks":[pending,settled]}),
            json!({"checks":[last]})
        ),
    );
    repo
}

#[test]
fn lookup_rechecks_only_pending_claims_with_new_committed_evidence_once() {
    let mut last = check(0, "refuted");
    last["missing"] = json!([{"file":"","symbol":"measure"}]);
    let repo = lookup_repo(json!([{"file":"","symbol":"measure"}]), last);
    let out = repo.run(&["--verify", "--related", "--base", "HEAD^"], 1);
    assert_eq!(out["findings"][0]["trigger"], "settled");
    assert_eq!(out["refuted"][0]["verification"]["index"], 1);
    assert_eq!(out["refuted"][0]["trigger"], "pending");
    assert_eq!(out["coverage"]["reviewed"], json!(["item [1].py"]));
    assert!(out["coverage"]["lookup"]["files"].as_u64().unwrap() > 0);
    assert_eq!(
        out["coverage"]["context"]
            .as_array()
            .unwrap()
            .last()
            .unwrap(),
        &json!({"origin":"verification","file":"helper.py","line":1,"end_line":2})
    );
    let prompt = fs::read_to_string(repo.0.path().join("final")).unwrap();
    let data: Value = serde_json::from_str(prompt.lines().last().unwrap()).unwrap();
    assert_eq!(data["candidates"].as_array().unwrap().len(), 1);
    assert_eq!(data["candidates"][0]["trigger"], "pending");
    assert!(data.get("lookup_available").is_none());
    assert_eq!(
        data["evidence"][0]["text"],
        "def measure(value):\n    return value * 7"
    );
}

#[test]
fn failed_follow_up_keeps_both_original_verdicts() {
    let repo = lookup_repo(
        json!([{"file":"","symbol":"measure"}]),
        check(1, "supported"),
    );
    let out = repo.run(&["--verify", "--related", "--base", "HEAD^"], 2);
    assert_eq!(out["findings"][0]["verification"]["index"], 0);
    assert_eq!(out["needs_test"][0]["verification"]["index"], 1);
    assert!(
        out["errors"][0]
            .as_str()
            .unwrap()
            .contains("original checks retained")
    );
}

#[test]
fn lookup_skips_disabled_ambiguous_unseen_and_already_supplied_code() {
    let repo = lookup_repo(
        json!([{"file":"","symbol":"measure"}]),
        check(0, "supported"),
    );
    repo.run(&["--verify", "--base", "HEAD^"], 2);
    assert!(!repo.0.path().join("final").exists());
    for name in ["measure", "independent", "../other", "read"] {
        let repo = lookup_repo(json!([{"file":"","symbol":name}]), check(0, "supported"));
        repo.write(
            "other.py",
            "def measure(v):\n    return v + 1\ndef independent():\n    return 3\n",
        );
        repo.git(&["add", "other.py"]);
        repo.git(&["commit", "-qm", "other definition"]);
        repo.write("item [1].py", "def read():\n    return measure(3)\n");
        repo.git(&["commit", "-qm", "change", "--", ":(literal)item [1].py"]);
        let out = repo.run(&["--verify", "--related", "--base", "HEAD^"], 2);
        assert!(out["errors"].as_array().unwrap().is_empty());
        assert_eq!(out["needs_test"][0]["trigger"], "pending");
        assert!(!repo.0.path().join("final").exists());
    }
}

#[test]
fn lookup_respects_exact_paths_and_never_uses_an_unrelated_fallback() {
    for file in ["missing.py", ".env", "../helper.py", "generated.py"] {
        let repo = lookup_repo(
            json!([{"file":file,"symbol":"measure"}]),
            check(0, "supported"),
        );
        let out = repo.run(&["--verify", "--related", "--base", "HEAD^"], 2);
        assert!(out["errors"].as_array().unwrap().is_empty());
        assert!(!repo.0.path().join("final").exists());
    }
}

#[test]
fn lookup_follows_removed_calls_and_ignores_conditions_and_comments() {
    for code in ["    return 3", "    if measure(3): return 3"] {
        let repo = lookup_repo(json!([{"file":"","symbol":"measure"}]), check(0, "refuted"));
        repo.write(
            "helper.py",
            "# measure(x)\ndef measure(value):\n    return value * 7\n",
        );
        repo.git(&["commit", "-qm", "doc", "--", "helper.py"]);
        repo.write("item [1].py", &format!("def read():\n{code}\n"));
        repo.git(&["commit", "-qm", "change", "--", ":(literal)item [1].py"]);
        let out = repo.run(&["--verify", "--related", "--base", "HEAD^"], 1);
        assert_eq!(out["refuted"][0]["trigger"], "pending");
        let text = fs::read_to_string(repo.0.path().join("final")).unwrap();
        assert!(text.contains("return value * 7"));
    }
}

#[test]
fn lookup_reads_one_local_hop_from_a_changed_file_and_stops() {
    let repo = lookup_repo(
        json!([{"file":"item [1].py","symbol":"measure"}]),
        check(0, "needs_test"),
    );
    let gap = "\n".repeat(90);
    let source = format!(
        "{gap}def measure(x): return convert_units(x)\n{gap}def convert_units(x):\n    return another_helper(x)\n{gap}def another_helper(x):\n    return 333\n"
    );
    for n in [2, 3] {
        repo.write(
            "item [1].py",
            &format!("def read():\n    return measure({n})\n{source}"),
        );
        repo.git(&["commit", "-qm", "change", "--", ":(literal)item [1].py"]);
    }
    let out = repo.run(&["--verify", "--related", "--base", "HEAD^"], 2);
    assert_eq!(out["errors"], json!([]));
    let text = fs::read_to_string(repo.0.path().join("final")).unwrap();
    assert!(text.contains("def measure(x)"));
    assert!(text.contains("def convert_units(x)"));
    assert!(!text.contains("return 333"));
}

#[test]
fn lookup_does_not_displace_explicit_context_or_recheck_without_room() {
    let repo = lookup_repo(
        json!([{"file":"","symbol":"measure"}]),
        check(0, "supported"),
    );
    repo.write(
        "helper.py",
        &format!(
            "def measure(value):\n    return value * 7\n# {}",
            "x".repeat(3000)
        ),
    );
    repo.write("guide.txt", &"x".repeat(250_000));
    repo.git(&["add", "guide.txt", "helper.py"]);
    repo.git(&["commit", "-qm", "dependencies"]);
    repo.write("item [1].py", "def read():\n    return measure(3)\n");
    repo.git(&["commit", "-qm", "change", "--", ":(literal)item [1].py"]);
    let out = repo.run(
        &[
            "--verify",
            "--related",
            "--context",
            "guide.txt",
            "--base",
            "HEAD^",
        ],
        2,
    );
    assert_eq!(out["errors"], json!([]));
    assert_eq!(out["needs_test"][0]["trigger"], "pending");
    assert_eq!(out["coverage"]["context"][0]["origin"], "explicit");
    assert!(out["coverage"]["lookup"]["files"].as_u64().unwrap() > 0);
    assert!(!repo.0.path().join("final").exists());
}

fn related_prompt(repo: &Repo) -> Value {
    repo.answer(json!([]));
    repo.run(&["--base", "HEAD^", "--related"], 0);
    repo.prompt()
}

#[test]
fn related_finds_distinct_defaults_and_their_interpretation() {
    let repo = Repo::new();
    for i in 0..10 {
        repo.write(
            &format!("common{i}.go"),
            "func setup() {\n    config.ModeCode = \"rgb\"\n}\n",
        );
    }
    repo.write("a.go", "func init() {\n    config.ModeCode = \"raw\"\n}\n");
    repo.write(
        "rare.go",
        &format!(
            "func decode(value string) {{\n    if value == \"raw\" {{ preserve() }}\n}}\n{}func configure() {{\n    config.ModeCode = \"raw\"\n}}\n",
            "\n".repeat(30)
        ),
    );
    repo.write(
        "decoy.go",
        "func init() {\n    session.ModeCode = \"other\"\n}\n",
    );
    repo.commit();
    repo.write(
        "read.go",
        "func read() {\n    if config.ModeCode != \"\" { render() }\n}\n",
    );
    repo.commit();
    repo.write("rare.go", "uncommitted");
    let prompt = related_prompt(&repo);
    let entries = prompt["context"].as_array().unwrap();
    assert!(entries.len() <= 6);
    let text = entries
        .iter()
        .map(|e| e["text"].as_str().unwrap())
        .collect::<String>();
    assert!(
        text.contains("preserve()") && text.contains("\"raw\"") && text.contains("\"rgb\""),
        "{prompt}"
    );
    assert!(!text.contains("other") && !text.contains("uncommitted"));
}

#[test]
fn related_finds_an_alternate_copy_path_outside_the_changed_hunk() {
    let repo = Repo::new();
    let code = format!(
        "class Image:\n    def build(self):\n        self.pixels = []\n        self.width = 0\n{}\nclass Preview(Image):\n    def copy(self, source):\n        self.pixels = source.pixels\n        self.width = source.width\n        return self\n",
        "\n".repeat(32)
    );
    repo.write("image.py", &code);
    repo.commit();
    repo.write(
        "image.py",
        &code.replace(
            "self.width = 0",
            "self.width = 0\n        self.profile = None",
        ),
    );
    repo.commit();
    let prompt = related_prompt(&repo);
    let e = &prompt["context"][0];
    assert_eq!(e["contract_hint"], "initialization", "{prompt}");
    assert!(e["text"].as_str().unwrap().contains("class Preview(Image)"));
    assert!(
        e["text"]
            .as_str()
            .unwrap()
            .contains("self.width = source.width")
    );
}

#[test]
fn related_compares_specialized_methods_with_stateful_peers() {
    let repo = Repo::new();
    let base = format!(
        "impl Decoder {{\n    fn step(&mut self) {{\n        while self.pending.ready() {{\n            self.output.push(self.pending.take());\n        }}\n    }}\n{}\n}}\n",
        "\n".repeat(35)
    );
    repo.write("decode.rs", &base);
    repo.commit();
    let batch = base.replace(
        "\n}",
        "\n    fn batch(&mut self) {\n        self.output.extend(self.pending.drain());\n    }\n}",
    );
    repo.write("decode.rs", &batch);
    repo.commit();
    let prompt = related_prompt(&repo);
    assert_eq!(
        prompt["context"][0]["contract_hint"], "shared_state",
        "{prompt}"
    );
    assert!(
        prompt["context"][0]["text"]
            .as_str()
            .unwrap()
            .contains("fn step")
    );
    assert!(
        !prompt["context"][0]["text"]
            .as_str()
            .unwrap()
            .contains("fn batch")
    );
}

#[test]
fn related_pairs_implementations_by_contract_and_operation() {
    let repo = Repo::new();
    repo.write(
        "other.rs",
        "impl<T> Render for Canvas<T>\nwhere\n    T: Clone,\n{\n    fn paint(&self) { draw(); }\n}\n",
    );
    repo.write(
        "unrelated.rs",
        "impl Preview for Plot {\n    fn paint(&self) { wrong(); }\n}\n",
    );
    repo.commit();
    repo.write(
        "sink.rs",
        "impl Render for Scene {\n    fn paint(&self) { rasterize(); }\n}\n",
    );
    repo.commit();
    let prompt = related_prompt(&repo);
    assert!(prompt.to_string().contains("draw()"), "{prompt}");
    assert!(!prompt.to_string().contains("wrong()"));
}

#[test]
fn related_keeps_the_handler_when_an_ordinary_match_already_shows_the_default() {
    let repo = Repo::new();
    let code = format!(
        "func decode(value string) {{\n    if value == \"raw\" {{ preserve() }}\n}}\n{}func configure() {{\n    config.ModeCode = \"raw\"\n    renderImage()\n}}\n",
        "\n".repeat(30)
    );
    repo.write("rare.go", &code);
    repo.commit();
    repo.write(
        "read.go",
        "func read() {\n    if config.ModeCode != \"\" { renderImage() }\n}\n",
    );
    repo.commit();
    let prompt = related_prompt(&repo);
    let entries = prompt["context"].as_array().unwrap();
    assert!(
        entries[0]["text"]
            .as_str()
            .unwrap()
            .contains("renderImage()")
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry["text"].as_str().unwrap().contains("preserve()"))
    );
}

#[test]
fn related_does_not_repeat_a_method_already_visible_in_the_patch() {
    let repo = Repo::new();
    let base =
        "class Buffer:\n    def step(self):\n        self.output.append(self.pending.pop())\n";
    repo.write("buffer.py", base);
    repo.commit();
    repo.write(
        "buffer.py",
        &format!("{base}    def batch(self):\n        self.output.extend(self.pending)\n"),
    );
    repo.commit();
    let prompt = related_prompt(&repo);
    assert!(
        prompt["patches"]["buffer.py"]
            .as_str()
            .unwrap()
            .contains("def step")
    );
    assert!(prompt.get("context").is_none(), "{prompt}");
}

#[test]
fn related_keeps_state_local_to_one_receiver_and_one_operation() {
    let repo = Repo::new();
    let base = format!(
        "class Buffer:\n    def step(self):\n        self.output.append(self.pending.pop())\n{}",
        "\n".repeat(24)
    );
    repo.write("buffer.py", &base);
    repo.commit();
    let change = format!(
        "{base}    def batch(self, source):\n        self.output.extend(source.pending)\n    def pop(self):\n        return self.pending.pop()\n"
    );
    repo.write("buffer.py", &change);
    repo.commit();
    assert!(related_prompt(&repo).get("context").is_none());
}

#[test]
fn related_requires_the_same_receiver_for_shared_reads_and_honors_explicit_context() {
    let repo = Repo::new();
    let base = format!(
        "class Buffer:\n    def copy(self, other):\n        other.output.extend(other.pending)\n{}",
        "\n".repeat(24)
    );
    repo.write("buffer.py", &base);
    repo.commit();
    let batch = "    def batch(self):\n        self.output.extend(self.pending)\n";
    repo.write("buffer.py", &format!("{base}{batch}"));
    repo.commit();
    assert!(related_prompt(&repo).get("context").is_none());
    let repo = Repo::new();
    let matching = base.replace("other.", "self.");
    repo.write("buffer.py", &matching);
    repo.commit();
    repo.write("buffer.py", &format!("{matching}{batch}"));
    repo.commit();
    assert_eq!(
        related_prompt(&repo)["context"][0]["contract_hint"],
        "shared_state"
    );
    repo.run(
        &["--base", "HEAD^", "--related", "--context", "buffer.py"],
        0,
    );
    let prompt = repo.prompt();
    let entries = prompt["context"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert!(entries[0].get("contract_hint").is_none());
}

#[test]
fn related_follows_recursive_arguments_through_a_dispatch_helper() {
    let repo = Repo::new();
    let code = format!(
        "func Decode(items []int) int {{\n    if len(items) < 3 {{ return slow(items) }}\n{}    return fast(items)\n}}\nfunc fast(items []int) int {{\n    return walk(items, 0)\n}}\nfunc walk(items []int, offset int) int {{\n    if offset > 64 {{ return 0 }}\n{}    width := len(items) - offset\n    if width == 0 {{ return 0 }}\n{}    return walk(items, offset + width)\n}}\n",
        "\n".repeat(22),
        "\n".repeat(30),
        "\n".repeat(30)
    );
    repo.write("stream.go", &code);
    repo.commit();
    repo.write("stream.go", &code.replace("width == 0", "len(items) == 0"));
    repo.commit();
    let prompt = related_prompt(&repo);
    let entries = prompt["context"].as_array().unwrap();
    let text = entries
        .iter()
        .map(|e| e["text"].as_str().unwrap())
        .collect::<String>();
    for expected in [
        "if len(items) < 3",
        "walk(items, 0)",
        "walk(items, offset + width)",
        "offset > 64",
    ] {
        assert!(text.contains(expected), "{prompt}");
    }
    assert!(entries.len() <= 6);
}

#[test]
fn related_pairs_a_tagged_read_with_the_writer_of_the_same_slot() {
    let repo = Repo::new();
    repo.write(
        "producer.rb",
        "def emit(tokens)\n  kind = nil\n  tokens << :sample\n  tokens << kind\nend\n",
    );
    repo.write(
        "unrelated.rb",
        "def other(tokens)\n  kind = wrong()\n  tokens << :metadata\n  tokens << kind\nend\n",
    );
    let base = "case tag\nwhen :sample\n  kind = input.shift\n  return if kind.nil?\nend\n";
    repo.write("decode.rb", base);
    repo.commit();
    repo.write("decode.rb", &base.replace("kind.nil?", "kind.empty?"));
    repo.commit();
    let prompt = related_prompt(&repo);
    assert!(
        prompt["context"].to_string().contains("kind = nil"),
        "{prompt}"
    );
    assert!(!prompt["context"].to_string().contains("wrong()"));
}

#[test]
fn related_preserves_a_value_builder_and_an_assertion_among_peer_methods() {
    let repo = Repo::new();
    repo.write(
        "a.js",
        "expect(typeof config.displayText).toBe('number');\n",
    );
    repo.write(
        "bridge.js",
        "function buildRow(source) {\n  const result = source.readCell();\n  return {\n    displayText: result.amount,\n  };\n}\n",
    );
    repo.write(
        "check.js",
        "expect(typeof row.displayText).toBe('string');\n",
    );
    for i in 0..8 {
        repo.write(
            &format!("peer{i}.js"),
            &format!("class Plot{i} extends View {{\n  readCell() {{\n    return {{amount: 0}};\n  }}\n}}\n"),
        );
    }
    let scene = "class Scene extends View {\n  readCell() {\n    return {amount: 1};\n  }\n  render(row) {\n    return row.displayText;\n  }\n}\n";
    repo.write(
        "scene.js",
        &scene
            .replace("amount: 1", "amount: '1'")
            .replace("displayText", "oldText"),
    );
    repo.commit();
    repo.write("scene.js", scene);
    repo.commit();
    let prompt = related_prompt(&repo);
    let text = prompt["context"].to_string();
    assert!(
        text.contains("buildRow") && text.contains("typeof row.displayText"),
        "{prompt}"
    );
    assert!(text.contains("extends View"), "{prompt}");
    assert!(prompt["context"].as_array().unwrap().len() <= 6);
}

#[test]
fn lookup_prefers_source_to_a_documented_signature() {
    let repo = lookup_repo(
        json!([{"file":"","symbol":"measure"}]),
        check(0, "supported"),
    );
    repo.write("README.md", "def measure(value):\n    pass\n");
    repo.git(&["add", "README.md"]);
    repo.git(&["commit", "-qm", "document"]);
    repo.write("item [1].py", "def read():\n    return measure(3)\n");
    repo.git(&["commit", "-qm", "change", "--", ":(literal)item [1].py"]);
    let out = repo.run(&["--verify", "--related", "--base", "HEAD^"], 1);
    assert!(
        out["coverage"]["context"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["origin"] == "verification" && e["file"] == "helper.py")
    );
}

#[test]
fn related_finds_a_guard_on_a_parameter_used_in_a_distant_edit() {
    let repo = Repo::new();
    let code = format!(
        "def sample(values, limit):\n    if limit < 1:\n        return []\n{}    return values[:limit]\n",
        "\n".repeat(26)
    );
    repo.write("sample.py", &code);
    repo.commit();
    repo.write(
        "sample.py",
        &code.replace(
            "return values[:limit]",
            "result = values\n    return result[:limit+1]",
        ),
    );
    repo.commit();
    let prompt = related_prompt(&repo);
    assert!(
        prompt["context"].to_string().contains("if limit < 1"),
        "{prompt}"
    );
}

#[test]
fn related_keeps_a_recursive_call_just_outside_the_entry_excerpt() {
    let repo = Repo::new();
    let code = format!(
        "def collect(nodes, depth):\n    if depth > 12:\n        return []\n{}    rest = collect(nodes[1:], depth + 1)\n{}    return nodes + rest\n",
        "\n".repeat(17),
        "\n".repeat(26)
    );
    repo.write("walk.py", &code);
    repo.commit();
    repo.write("walk.py", &code.replace("nodes + rest", "nodes[:1] + rest"));
    repo.commit();
    let prompt = related_prompt(&repo);
    let text = prompt["context"].to_string();
    assert!(
        text.contains("depth > 12") && text.contains("depth + 1"),
        "{prompt}"
    );
}

#[test]
fn related_does_not_confuse_callbacks_or_qualified_calls_with_recursion() {
    for (file, head, call, tail) in [
        (
            "tree.js",
            "describe('plot', () => {",
            "  describe('axes', () => {});",
            "});",
        ),
        ("grid.rs", "fn new() {", "    let _ = Grid::new();", "}"),
        (
            "grid.py",
            "def grid(\n    length,\n):",
            "    return length\n\nclass Matrix:\n    def build(self):\n        return grid(5)",
            "",
        ),
    ] {
        let repo = Repo::new();
        let base = format!("{head}\n    setup(0);\n{}{call}\n{tail}\n", "\n".repeat(26));
        repo.write(file, &base);
        repo.commit();
        repo.write(file, &base.replace("setup(0)", "setup(1)"));
        repo.commit();
        let prompt = related_prompt(&repo);
        assert!(prompt.get("context").is_none(), "{prompt}");
    }
}

#[test]
fn skips_generated_files_by_default_and_supports_include_generated() {
    let repo = Repo::new();
    repo.answer(json!([]));
    fs::create_dir_all(repo.0.path().join("src")).unwrap();
    fs::create_dir_all(repo.0.path().join("frontend")).unwrap();
    repo.write("src/app.rs", "fn run() -> u32 { 1 }\n");
    repo.write("frontend/openapi.json", "{}\n");
    repo.write("Cargo.lock", "version = 1\n");
    repo.commit();

    repo.write("src/app.rs", "fn run() -> u32 { 2 }\n");
    repo.write("frontend/openapi.json", &"x".repeat(270_000));
    repo.write("Cargo.lock", "version = 2\n");
    repo.commit();

    let out = repo.run(&["--base", "HEAD^"], 0);
    assert_eq!(out["status"], "complete");
    assert_eq!(out["coverage"]["reviewed"], json!(["src/app.rs"]));
    assert_eq!(
        out["coverage"]["skipped"]["frontend/openapi.json"],
        "generated file"
    );
    assert_eq!(out["coverage"]["skipped"]["Cargo.lock"], "generated file");
    let patches = repo.prompt()["patches"].as_object().unwrap().clone();
    assert_eq!(patches.len(), 1);
    assert!(patches.contains_key("src/app.rs"));

    let oversized = repo.run(&["--base", "HEAD^", "--include-generated"], 2);
    assert_eq!(oversized["status"], "error");
    assert!(
        oversized["error"]
            .as_str()
            .unwrap()
            .contains("--path or --exclude")
    );
}

#[test]
fn path_and_exclude_slice_a_multi_directory_diff() {
    let repo = Repo::new();
    repo.answer(json!([]));
    fs::create_dir_all(repo.0.path().join("backend")).unwrap();
    fs::create_dir_all(repo.0.path().join("frontend")).unwrap();
    repo.write("backend/a.rs", "fn a() -> u32 { 1 }\n");
    repo.write("frontend/b.ts", "export const b = 1;\n");
    repo.commit();

    repo.write("backend/a.rs", "fn a() -> u32 { 2 }\n");
    repo.write("frontend/b.ts", "export const b = 2;\n");
    repo.commit();

    let only_backend = repo.run(&["--base", "HEAD^", "--path", "backend/"], 0);
    assert_eq!(only_backend["status"], "complete");
    assert_eq!(
        only_backend["coverage"]["reviewed"],
        json!(["backend/a.rs"])
    );
    assert_eq!(
        only_backend["coverage"]["skipped"]["frontend/b.ts"],
        "outside --path"
    );

    let without_frontend = repo.run(&["--base", "HEAD^", "--exclude", "./frontend"], 0);
    assert_eq!(without_frontend["status"], "complete");
    assert_eq!(
        without_frontend["coverage"]["reviewed"],
        json!(["backend/a.rs"])
    );
    assert_eq!(
        without_frontend["coverage"]["skipped"]["frontend/b.ts"],
        "excluded by --exclude"
    );

    let root_path = repo.run(&["--base", "HEAD^", "--path", "./"], 0);
    assert_eq!(root_path["status"], "complete");
    assert_eq!(
        root_path["coverage"]["reviewed"],
        json!(["backend/a.rs", "frontend/b.ts"])
    );

    let root_dot = repo.run(&["--base", "HEAD^", "--path", "."], 0);
    assert_eq!(
        root_dot["coverage"]["reviewed"],
        json!(["backend/a.rs", "frontend/b.ts"])
    );

    let root_exclude = repo.run(&["--base", "HEAD^", "--exclude", "./"], 0);
    assert_eq!(root_exclude["coverage"]["reviewed"], json!([]));
    assert_eq!(
        root_exclude["coverage"]["skipped"]["backend/a.rs"],
        "excluded by --exclude"
    );
}

#[test]
fn generated_filename_symlink_stays_an_incomplete_exclusion() {
    let repo = Repo::new();
    repo.answer(json!([]));
    fs::create_dir_all(repo.0.path().join("src")).unwrap();
    fs::create_dir_all(repo.0.path().join("frontend")).unwrap();
    repo.write("src/app.rs", "fn run() -> u32 { 1 }\n");
    repo.commit();

    repo.write("src/app.rs", "fn run() -> u32 { 2 }\n");
    std::os::unix::fs::symlink("../src/app.rs", repo.0.path().join("frontend/openapi.json"))
        .unwrap();
    repo.commit();

    let out = repo.run(&["--base", "HEAD^"], 2);
    assert_eq!(out["status"], "incomplete");
    assert_eq!(out["coverage"]["reviewed"], json!(["src/app.rs"]));
    assert_eq!(
        out["coverage"]["excluded"]["frontend/openapi.json"],
        "symbolic link"
    );
    assert!(out["coverage"].get("skipped").is_none());
}
