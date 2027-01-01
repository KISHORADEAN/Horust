# Release process and preparation

Status: **v0.3.1 is prepared, not published.** Creating/pushing the tag, creating/publishing a GitHub Release, enabling `HORUST_PUBLISH`, publishing package-manager metadata, submitting WinGet, and production signing/notarization require explicit owner approval. This document records the safe preparation and the owner actions.

## Gates

- The release workflow runs only on tags matching `v*` when `vars.HORUST_PUBLISH == 'true'` and the repository is `KISHORADEAN/Horust`.
- A merge/push to `main` runs build/prepare/status but **not** release/packages/verify. Tagging and the publish variable/credentials are required for publication.
- The release job uses the `release` environment; package jobs use `tap`/`scoop`/`apt` environments with review/protected `v*` tags. Use least-privilege, environment-scoped tokens.

## Pre-release checks

1. Confirm the target commit is on `main` and the working tree is clean. The version comes from `Cargo.toml`; the tag must be `v<version>` and match `Cargo.lock`/the package.
2. Run:

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3.11 scripts/test_release.py
python3.11 -m py_compile scripts/*.py
/opt/homebrew/bin/actionlint .github/workflows/desktop.yml   # or your actionlint path
```

3. Build on the target OS and run package/installer tests on disposable machines (`scripts/linux_test.sh`, `scripts/windows_test.py`). macOS needs Xcode and both Rust targets; Windows needs MSVC/Inno Setup; Ubuntu 24.04 needs the pinned AppImage tooling/runtime.
4. Download/verify the full `verified-release` artifact: 11 assets, 11 sidecars, `SHA256SUMS.txt`, and `build-info.json` (commit/tag). Confirm the exact set and reject extras/missing.

```sh
python3.11 scripts/release.py check v0.3.1 --assets release-assets
python3.11 scripts/release.py generate v0.3.1 --metadata metadata
python3.11 scripts/release.py validate v0.3.1 --assets release-assets --metadata metadata
python3.11 scripts/check_package.py
```

5. Validate metadata: Homebrew Cask, Scoop manifest, WinGet manifests (3 YAML files per version), and the APT repository/index if applicable. Reject stale WinGet versions and unexpected metadata.

## Build provenance and exact assets

- The prepare job writes `build-info.json` with the commit/tag and uploads it with `verified-release`. The release job checks it against the checked-out tagged commit before publishing. This is a workflow-level binding, not a cryptographic attestation.
- The release asset set is exact: the 11 named assets, 11 `.sha256` sidecars, and `SHA256SUMS.txt`. `publish.py` also enforces per-target allowlists and full remote/local tree equality; APT verification checks the manifest signature/entries, `InRelease`/`Release.gpg`/`Release` signatures/fingerprint, and the pool `.deb` blob.
- Builds are not claimed bit-reproducible; CI builds/verifies each release from source. Use the verified artifact, not a local rebuild, for publication.

## Draft and publish order

1. Create/update the GitHub Release as a draft for the tag (the workflow does this via `release_flow.py prepare`).
2. Publish the release and package repositories through the gated jobs, one non-forced fast-forward ref update per repository, with post-publication verification.
3. If a job fails, inspect the run, fix credentials/config, and rerun only the failed jobs. A rejected ref update may be a concurrent move; the publisher retries from the current head (max 3) and verifies the final ref. Do not reuse a stale draft/asset set; confirm the release is still the latest.
4. After publishing, verify the release/assets and all repositories (`publish.py verify`, exact asset digests, APT manifest/signatures, tree equality). Report each publisher's status.

GitHub cannot update independent repositories as a single transaction; coordinate retries and avoid partial publication where possible.

## APT first-publish bootstrap (owner action)

The APT repository currently contains only a README. Before the first live APT publication:

1. Provision a dedicated offline APT signing identity/subkey usable by the unattended job (no password prompt) and keep the primary private key offline.
2. Set the environment secret `HORUST_APT_SIGNING_KEY` and the environment variable `HORUST_APT_FINGERPRINT` (full uppercase primary/subkey fingerprint). Use a dedicated `HORUST_REPOSITORY_TOKEN` for `horust-apt` with contents-write access. Do not expose/request values in this document or chat.
3. Review the seed pool and create/sign a `pool-manifest.sha256` plus detached `pool-manifest.sha256.asc` covering every pool file. The build verifies the seed signature/fingerprint and every entry before copying; an unsigned/missing manifest is refused. This is the one-time bootstrap; later releases update the manifest with the new DEB and preserve old packages.
4. Publish the manifest/signature/public key with the APT metadata, then run the gated APT publish and `verify` job. Verify the fingerprint through a trusted channel before clients add the repo.
5. Keep the signing key rotated/expiry plan; publish the replacement fingerprint before rotation.

The build refuses an unsigned/missing seed manifest, symlinks/non-regular files, and extra/missing/changed pool entries. Secret files/key material are rejected by the publish allowlist.

## Package managers

- **Homebrew:** publish `Casks/horust.rb` to `KISHORADEAN/homebrew-tap` after verifying the DMG checksum and Cask; the tap is README-only now.
- **Scoop:** publish `bucket/horust.json` to `KISHORADEAN/scoop-bucket` after verifying the portable ZIP; the bucket is README-only now.
- **WinGet:** validate the generated manifests with `winget validate`, then submit the three YAML files for the actual version to `microsoft/winget-pkgs`; wait for index acceptance before claiming availability.
- **APT:** publish the signed repository as above; verify `InRelease`/`Release.gpg`, the manifest, and the DEB blob before advertising.

Do not claim a package manager is publicly available until the actual repository/index is verified.

## Signing, notarization, and platform verification

- **macOS:** prepare Developer ID Application signing, hardened runtime, secure timestamp, notarization, and stapling; verify both slices, the bundle, and the DMG. Current builds are ad hoc signed; notarization is pending. Intel runtime testing is not verified.
- **Windows:** prepare Authenticode signing and a trusted timestamp for the installer/executables; verify signatures and SmartScreen behavior. Current installers are unsigned.
- **Linux:** verify DEB installation/upgrade/removal, AppImage execution, and TAR.GZ extraction on the target distro; the baseline is Ubuntu 24.04/amd64.
- Do not claim signing, notarization, or runtime verification without evidence.

## Owner configuration (names only)

- `HORUST_PUBLISH=true` repository variable (only after credentials/config are verified).
- `release` environment; `tap`, `scoop`, and `apt` environments with reviewers and protected `v*` tags.
- `HORUST_APT_SIGNING_KEY` (apt environment secret), `HORUST_APT_FINGERPRINT` (apt environment variable), and a dedicated `HORUST_REPOSITORY_TOKEN` per target (or environment-scoped tokens).
- Branch/tag protection, restricted tag creation, and `prevent_self_review` where available. Never commit private keys or tokens.

## Retry, rollback, and post-release

- Use non-forced ref updates and verify the final ref; retry only failed jobs after checking the release is still current.
- If a bad publication is detected, retract/unpublish the draft/release as appropriate, remove/flag the package metadata, and communicate through the official channels. GitHub/independent repositories cannot be rolled back as one transaction.
- Post-release: verify the tag/commit, release assets/digests, package metadata, APT signatures/manifest, and installation/upgrade/uninstall on clean machines where possible. Record results in `RELEASE_READINESS_REPORT.md`.

## Approval gate

Do not perform the prohibited publication steps without explicit approval: create/push `v0.3.1`, create/publish a GitHub Release, enable `HORUST_PUBLISH`, publish Homebrew/Scoop/APT metadata, submit WinGet, provision/expose credentials, or perform production signing/notarization. Prepare everything and report owner actions.