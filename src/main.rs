use anyhow::{bail, Context, Result};
use cargo_metadata::{MetadataCommand, Package};
use clap::{ArgGroup, Parser};
use std::{
    env,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

/// Install Rust binaries from SHA-1 or SHA-256 Git repositories.
#[derive(Debug, Parser)]
#[command(name = "cargo install-git", version, group(
    ArgGroup::new("revision").args(["branch", "tag", "rev"]).multiple(false)
))]
struct Args {
    /// Git repository URL or local repository path.
    url: OsString,
    /// Workspace package name (required if the selection is ambiguous).
    package: Option<String>,
    /// Check out a remote branch.
    #[arg(long)]
    branch: Option<String>,
    /// Check out a tag.
    #[arg(long)]
    tag: Option<String>,
    /// Check out a commit or other Git revision.
    #[arg(long)]
    rev: Option<String>,
    /// Package directory relative to the repository root.
    #[arg(long)]
    path: Option<PathBuf>,
    /// Require the existing Cargo.lock.
    #[arg(long)]
    locked: bool,
    /// Reinstall even if the package is already installed.
    #[arg(long, short)]
    force: bool,
    /// Features to enable (repeatable).
    #[arg(long, short = 'F')]
    features: Vec<String>,
    /// Enable all features.
    #[arg(long)]
    all_features: bool,
    /// Disable default features.
    #[arg(long)]
    no_default_features: bool,
    /// Installation root.
    #[arg(long)]
    root: Option<PathBuf>,
    /// Target triple.
    #[arg(long)]
    target: Option<String>,
    /// Additional cargo install arguments, after --.
    #[arg(last = true)]
    cargo_args: Vec<OsString>,
}

fn main() -> ExitCode {
    let mut argv: Vec<_> = env::args_os().collect();
    // Cargo passes the subcommand name as argv[1]. Also support direct invocation.
    if argv.get(1).is_some_and(|arg| arg == "install-git") {
        argv.remove(1);
    }
    match run(Args::parse_from(argv)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args) -> Result<()> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let temp = tempfile::tempdir().context("create temporary checkout directory")?;
    let repo = temp.path().join("repo");

    checked(
        Command::new("git")
            .args(["clone", "--no-local", "--no-checkout", "--"])
            .arg(&args.url)
            .arg(&repo),
        "clone Git repository",
    )?;

    let reference = if let Some(branch) = &args.branch {
        format!("refs/remotes/origin/{branch}")
    } else if let Some(tag) = &args.tag {
        format!("refs/tags/{tag}")
    } else {
        args.rev.clone().unwrap_or_else(|| "HEAD".into())
    };
    let commit = resolve_commit(&repo, &reference)?;
    checked(
        git(&repo).args(["checkout", "--detach", &commit, "--"]),
        "check out requested revision",
    )?;
    checked(
        git(&repo).args(["submodule", "update", "--init", "--recursive"]),
        "initialize Git submodules",
    )?;

    let source = package_directory(&cargo, &repo, args.path.as_deref(), args.package.as_deref())?;
    let mut command = Command::new(cargo);
    command.args(["install", "--path"]).arg(source);
    for (enabled, flag) in [
        (args.locked, "--locked"),
        (args.force, "--force"),
        (args.all_features, "--all-features"),
        (args.no_default_features, "--no-default-features"),
    ] {
        if enabled {
            command.arg(flag);
        }
    }
    for features in &args.features {
        command.arg("--features").arg(features);
    }
    if let Some(root) = &args.root {
        command.arg("--root").arg(root);
    }
    if let Some(target) = &args.target {
        command.arg("--target").arg(target);
    }
    command.args(&args.cargo_args);
    checked(&mut command, "install package with Cargo")
}

fn git(repo: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(repo);
    command
}

fn checked(command: &mut Command, operation: &str) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("{operation}: could not start process"))?;
    if !status.success() {
        bail!("{operation} failed ({status})");
    }
    Ok(())
}

fn resolve_commit(repo: &Path, revision: &str) -> Result<String> {
    let output = git(repo)
        .args(["rev-parse", "--verify", "--end-of-options"])
        .arg(format!("{revision}^{{commit}}"))
        .output()
        .context("resolve Git revision")?;
    if !output.status.success() {
        bail!(
            "could not resolve revision {revision:?}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let commit = String::from_utf8(output.stdout)
        .context("Git returned a non-UTF-8 object ID")?
        .trim()
        .to_owned();
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("Git returned an invalid commit object ID");
    }
    Ok(commit)
}

fn package_directory(
    cargo: &OsStr,
    repo: &Path,
    relative_path: Option<&Path>,
    name: Option<&str>,
) -> Result<PathBuf> {
    let root = repo.canonicalize().context("resolve checkout directory")?;
    let directory = match relative_path {
        Some(path) if path.is_absolute() => bail!("--path must be relative to the repository"),
        Some(path) => root.join(path).canonicalize().context("resolve --path")?,
        None => root.clone(),
    };
    if !directory.starts_with(&root) {
        bail!("--path must stay inside the repository");
    }

    let manifest = directory.join("Cargo.toml");
    let metadata = MetadataCommand::new()
        .cargo_path(cargo)
        .current_dir(&directory)
        .manifest_path(&manifest)
        .no_deps()
        .exec()
        .with_context(|| format!("read Cargo metadata from {}", manifest.display()))?;
    let packages = metadata.workspace_packages();
    let package = if let Some(name) = name {
        packages
            .iter()
            .copied()
            .find(|package| package.name.as_str() == name)
            .with_context(|| format!("workspace package {name:?} not found"))?
    } else if let Some(package) = packages.iter().copied().find(|package| {
        package
            .manifest_path
            .as_std_path()
            .canonicalize()
            .ok()
            .as_deref()
            == Some(manifest.as_path())
    }) {
        package
    } else {
        let candidates: Vec<&Package> = packages
            .into_iter()
            .filter(|package| {
                package
                    .targets
                    .iter()
                    .any(|target| target.is_bin() || target.is_example())
            })
            .collect();
        match candidates.as_slice() {
            [package] => *package,
            [] => bail!("no installable workspace package found; specify a package or --path"),
            _ => {
                let names: Vec<_> = candidates
                    .iter()
                    .map(|package| package.name.as_str())
                    .collect();
                bail!(
                    "multiple installable workspace packages: {}; specify a package",
                    names.join(", ")
                );
            }
        }
    };
    let path = package
        .manifest_path
        .parent()
        .context("package has no manifest directory")?
        .as_std_path()
        .canonicalize()
        .context("resolve package directory")?;
    if !path.starts_with(&root) {
        bail!("selected package is outside the checkout");
    }
    Ok(path)
}
