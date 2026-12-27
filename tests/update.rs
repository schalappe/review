#![cfg(all(
    unix,
    any(
        all(target_arch = "aarch64", target_os = "macos"),
        all(target_arch = "x86_64", target_os = "linux")
    )
))]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output};
use tempfile::TempDir;

struct Install(TempDir);

impl Install {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::copy(env!("CARGO_BIN_EXE_review"), dir.path().join("review")).unwrap();
        let gh = dir.path().join("gh");
        fs::write(&gh, r#"#!/bin/sh
set -eu
case "$1" in
  api)
    case "$(uname -s)" in
      Darwin) name=review-aarch64-apple-darwin; hash=$(shasum -a 256 "$ROOT/next") ;;
      Linux) name=review-x86_64-unknown-linux-musl; hash=$(sha256sum "$ROOT/next") ;;
    esac
    if [ "$MODE" = corrupt ]; then hash=0; fi
    printf '{"tag_name":"%s","draft":false,"prerelease":false,"assets":[{"name":"%s","digest":"sha256:%s"}]}' "$TAG" "$name" "${hash%% *}"
    ;;
  release)
    test "$2" = download
    test "$3" = "$TAG"
    test "$5" = schalappe/review
    cp "$ROOT/next" "$9/$7"
    ;;
  attestation)
    test "$2" = verify
    test "$5" = schalappe/review
    test "$7" = schalappe/review/.github/workflows/release.yml
    test "$9" = refs/heads/main
    test "${10}" = --deny-self-hosted-runners
    test "$MODE" != untrusted
    ;;
  *) exit 1 ;;
esac
"#).unwrap();
        fs::set_permissions(gh, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(dir.path().join("next"), "#!/bin/sh\necho review 99.0.0\n").unwrap();
        Self(dir)
    }

    fn run(&self, args: &[&str], tag: &str, mode: &str) -> Output {
        let root = self.0.path();
        Command::new(root.join("review"))
            .args(args)
            .env("ROOT", root)
            .env("MODE", mode)
            .env("TAG", tag)
            .env("PATH", format!("{}:/usr/bin:/bin", root.display()))
            .output()
            .unwrap()
    }
}

#[test]
fn check_and_older_releases_leave_the_install_untouched() {
    let install = Install::new();
    let result = install.run(&["update", "--check"], "v99.0.0", "");
    assert!(result.status.success(), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stdout).contains("99.0.0 is available"));
    assert!(install.run(&["update"], "v0.0.1", "").status.success());
    assert!(!install.0.path().join("review.previous").exists());
}

#[test]
fn only_a_verified_matching_binary_can_replace_review() {
    let install = Install::new();
    let path = install.0.path().join("review");
    let previous = path.with_extension("previous");
    let original = fs::read(&path).unwrap();
    for (tag, mode, reason) in [
        ("v99.0.0", "corrupt", "checksum"),
        ("v99.0.0", "untrusted", "attestation"),
        ("v99.0.1", "", "does not match"),
        ("v99.0.0-beta", "", "invalid digit"),
    ] {
        let result = install.run(&["update"], tag, mode);
        assert_eq!(result.status.code(), Some(2), "{result:?}");
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(reason),
            "{result:?}"
        );
        assert!(!previous.exists());
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    let result = install.run(&["update"], "v99.0.0", "");
    assert!(result.status.success(), "{result:?}");
    assert_eq!(fs::read(previous).unwrap(), original);
    assert_eq!(
        install.run(&["--version"], "", "").stdout,
        b"review 99.0.0\n"
    );
}
