use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const CLI: &str = env!("CARGO_BIN_EXE_cargo-install-git");

fn success(output: Output) -> Output {
    assert!(
        output.status.success(),
        "command failed: {}\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn git(repo: &Path, args: &[&str]) -> String {
    let output = success(
        Command::new("git")
            .arg("-C")
            .arg(repo)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "tag.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap(),
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn fixture(format: &str, workspace: bool) -> (tempfile::TempDir, PathBuf, String) {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("source");
    fs::create_dir(&repo).unwrap();
    git(
        &repo,
        &["init", "--initial-branch=main", "--object-format", format],
    );
    let package = if workspace {
        fs::write(
            repo.join("Cargo.toml"),
            "[workspace]\nmembers = [\"cli\"]\nresolver = \"2\"\n",
        )
        .unwrap();
        repo.join("cli")
    } else {
        repo.clone()
    };
    fs::create_dir_all(package.join("src")).unwrap();
    fs::write(
        package.join("Cargo.toml"),
        "[package]\nname = \"fixture-cli\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[features]\nextra = []\n",
    )
    .unwrap();
    fs::write(
        package.join("src/main.rs"),
        "fn main() { println!(\"first\"); }\n",
    )
    .unwrap();
    fs::write(
        repo.join("Cargo.lock"),
        "version = 3\n\n[[package]]\nname = \"fixture-cli\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-m", "first"]);
    let first = git(&repo, &["rev-parse", "HEAD"]);
    git(&repo, &["tag", "v0.1.0"]);
    git(&repo, &["branch", "first"]);
    fs::write(
        package.join("src/main.rs"),
        "fn main() { println!(\"{}\", if cfg!(feature = \"extra\") { \"extra\" } else { \"second\" }); }\n",
    )
    .unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-m", "second"]);
    (temp, repo, first)
}

fn install(temp: &Path, repo: &Path, args: &[&str], expected: &str) {
    let root = temp.join(format!("install-{expected}"));
    success(
        Command::new(CLI)
            .arg("install-git")
            .arg(repo)
            .args(args)
            .args(["--locked", "--force", "--root"])
            .arg(&root)
            .args(["--", "--offline"])
            .env_remove("CARGO_TARGET_DIR")
            .output()
            .unwrap(),
    );
    let binary = root
        .join("bin")
        .join(format!("fixture-cli{}", std::env::consts::EXE_SUFFIX));
    let output = success(Command::new(binary).output().unwrap());
    assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), expected);
}

#[test]
fn sha1_tag_and_branch() {
    let (temp, repo, first) = fixture("sha1", false);
    assert_eq!(first.len(), 40);
    install(temp.path(), &repo, &["--tag", "v0.1.0"], "first");
    install(temp.path(), &repo, &["--branch", "first"], "first");
}

#[test]
fn sha256_revision_and_workspace() {
    let (temp, repo, first) = fixture("sha256", true);
    assert_eq!(first.len(), 64);
    install(
        temp.path(),
        &repo,
        &["fixture-cli", "--rev", &first],
        "first",
    );
    install(
        temp.path(),
        &repo,
        &["--path", "cli", "--features", "extra"],
        "extra",
    );
}

#[test]
fn sha256_default_head() {
    let (temp, repo, _) = fixture("sha256", false);
    install(temp.path(), &repo, &[], "second");
}

#[test]
fn rejects_conflicting_revision_selectors() {
    let output = Command::new(CLI)
        .args(["install-git", "unused", "--branch", "main", "--tag", "v1"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("cannot be used with"));
}

#[test]
fn rejects_invalid_revision_and_path_escape() {
    let (_temp, repo, _) = fixture("sha256", false);
    for (args, expected) in [
        (["--rev", "does-not-exist"], "could not resolve revision"),
        (["--path", ".."], "--path must stay inside the repository"),
    ] {
        let output = Command::new(CLI)
            .arg("install-git")
            .arg(&repo)
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains(expected));
    }
}
