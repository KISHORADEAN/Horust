# Contributing to Horust

Status: v0.3.1. Thanks for helping improve Horust. This guide covers development, testing, and pull requests. It does not authorize production publication.

## Before you start

- Read [README.md](../README.md), [docs/INSTALLATION.md](INSTALLATION.md), and [docs/BUILDING.md](BUILDING.md).
- Search existing issues/PRs to avoid duplicates. Use the issue templates in `.github/ISSUE_TEMPLATE/`.
- For security vulnerabilities, follow [.github/SECURITY.md](../.github/SECURITY.md); do not open a public issue with exploit details.
- Keep changes focused and avoid unrelated refactors, formatting churn, or generated build artifacts.

## Development setup

1. Clone and use Rust stable (the project uses 1.100.0) and Cargo.
2. Install OS dependencies: macOS Xcode CLT; Windows MSVC + Visual Studio Build Tools with C++ support; Linux `build-essential`, `pkg-config`, and the graphics/portal runtime dependencies for testing.
3. Build and run:

```sh
cargo build --locked --release
cargo run --locked --release --bin horust
cargo run --locked --release --bin horust-mcp
```

4. Run the checks:

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3.11 scripts/test_release.py
python3.11 -m py_compile scripts/*.py
```

5. Run native installer/package tests only on disposable machines:

```sh
bash scripts/linux_test.sh
python scripts/windows_test.py
```

They install and remove software. The Android fixture is fixture-gated; see `tests/android-fixture/README.md`.

## Tests and expectations

- Add regression tests for bug fixes and security-relevant changes. Python release tests live in `scripts/test_release.py`; Rust tests are in `tests/`.
- Verify the actual behavior on the relevant OS where the change is platform-specific. Do not claim a test passed without running it.
- Keep the release asset set exact: unexpected files are rejected, and checksums/sidecars must match.
- Do not commit `target/`, `dist/`, `metadata/`, `release-assets/`, `.DS_Store`, secrets, signing keys, or generated real-release metadata.

## Code and commit style

- Follow existing Rust formatting (`cargo fmt`) and clippy settings (`-D warnings`).
- Use clear, focused commits. Suggested prefixes: `feat:`, `fix:`, `docs:`, `test:`, `chore:`, `build:`, `ci:`.
- Describe the problem, reproduction, and fix in the PR; include test results and platform/OS evidence.
- Keep public documentation accurate: do not invent features, screenshots, download URLs, compatibility claims, or signing/publication status.

## Pull requests

- Use `.github/PULL_REQUEST_TEMPLATE.md`.
- Link the issue(s), summarize the change, and list tests/commands run.
- Confirm no secrets, credentials, or private data are included.
- Keep the diff reviewable; split large logical changes.
- Maintainers may request changes; re-run formatting/lint/tests after edits.
- Do not force-push shared history or rewrite commits after review unless explicitly instructed.

## Release process (maintainers)

Releases are owner-controlled and require explicit approval. See [RELEASE.md](RELEASE.md) for the workflow, tag validation, artifact/metadata checks, APT bootstrap, package-manager publication, signing/notarization, and live verification. The merge to `main` does not publish anything; tags and `HORUST_PUBLISH`/credentials gate the release jobs.