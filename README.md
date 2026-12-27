# cargo-install-git

Install Rust binaries from Git repositories with SHA-1 and SHA-256 support.

Cargo's built-in Git source handling has historically rejected SHA-256 repositories
([rust-lang/cargo#14942](https://github.com/rust-lang/cargo/issues/14942)).
This external subcommand clones with the system Git CLI, then delegates compilation
and installation to `cargo install --path`. It works with SHA-1 repositories too.

## Installation

Requires Rust/Cargo and Git 2.29 or newer (with SHA-256 support).

```sh
cargo install --git https://github.com/mkusaka/cargo-install-git --locked
```

## Usage

```sh
cargo install-git https://example.com/project.git
cargo install-git https://example.com/project.git --branch main --locked
cargo install-git https://example.com/project.git --tag v1.0.0
cargo install-git https://example.com/project.git --rev <commit-id>
cargo install-git https://example.com/workspace.git my-cli --features extra
cargo install-git https://example.com/monorepo.git --path crates/my-cli
cargo install-git https://example.com/project.git -- --bin my-cli --jobs 4
```

The repository is cloned into a temporary directory, the requested revision
is checked out (including submodules), and Cargo installs the selected package.
Temporary sources are removed when the command finishes, including on errors.

For a virtual workspace with multiple installable members, specify the package by
name. Alternatively use `--path` for a nested Cargo project.
Use `cargo install-git --help` to see the options. Additional Cargo install options
can be passed after `--`.

## Limitations

- SHA-256 Git **dependencies** inside the selected package still require support
  from Cargo itself; this tool only handles the top-level repository.
- Cargo tracks the installation as a local path, not a Git URL. Explicitly run
  this command again to update an installation. It does not manage a persistent
  Git cache or a separate update database.
- Unlike `cargo install --git`, path installations use repository-local Cargo
  configuration. Only install code from repositories you trust.
- The standard Cargo installation options, target platform, and dependency
  resolution behavior are preserved by delegating to Cargo. Use `--locked` if
  reproducible dependency resolution is required.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo nextest run --locked --all-features
pinact run -u
```

The integration tests create local SHA-1 and SHA-256 repositories and exercise
real Git checkouts and Cargo installations without network access.

## License

MIT
