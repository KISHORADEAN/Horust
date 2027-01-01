# Horust distribution

The package version comes from `Cargo.toml`. Release assets have stable names under a versioned GitHub tag. Each has a SHA-256 sidecar. The complete set is checked against `SHA256SUMS.txt` before publication.

## Release checklist

1. Build on a feature branch. Run `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` and `python3.11 scripts/test_release.py`. The native jobs in `desktop.yml` run on branch pushes. They build and exercise the packages on disposable hosts.
2. Check the resulting binaries and installer logs. Download the `verified-release` artifact from the branch run to inspect the full set and generated manifests before tagging. The macOS runner needs Xcode and both Rust targets. Windows needs MSVC and Inno Setup 6. Ubuntu 24.04 needs dpkg, apt-utils, GnuPG, desktop-file-utils, the pinned AppImage tool and its runtime. The workflow verifies the AppImage downloads by SHA-256.
3. Set up the publisher repositories and environments below. Keep `HORUST_PUBLISH` unset until this is complete. Restrict publishing environments to protected version tags and require reviewers. Protect tags and limit tag creation to maintainers. Use dedicated fine-grained tokens with repository contents write access for each target and read access to Horust releases.
4. Release an approved commit with a new `vMAJOR.MINOR.PATCH` tag matching Cargo.toml and Cargo.lock. Do not reuse an existing release tag. The workflow checks all eleven artifacts, generates manifests and validates WinGet before publishing. GitHub Release creation starts as a draft. The job downloads that draft and compares it against the locally validated hashes before publishing it.
5. Each package repository receives one non-forced ref update. The publisher checks the stable release and its asset digests again. The final job reports each publisher's status. If one fails, inspect the run, fix the credentials or repository configuration, and rerun only the failed jobs. Confirm that the release is still the latest before retrying. GitHub cannot update independent repositories as a single transaction.

### Local verification

Use a clean output directory. For a native release build use `cargo build --release --locked` followed by `python3.11 scripts/package.py PLATFORM --installer` with the appropriate platform name. For macOS add `--intel target/x86_64-apple-darwin/release` after building the Intel slice. For Linux, set `APPIMAGETOOL` and `APPIMAGE_RUNTIME` to the verified paths. Use `python3.11 scripts/check_package.py` to check all packages. Run `bash scripts/linux_test.sh` and `python scripts/windows_test.py` only on disposable native machines. Both install and remove software. The metadata scripts require Python 3.11+ (they use `tomllib`); CI uses Python 3.13.

For a full set of validated assets, place the archives and sidecars in `release-assets/`. Run the following from the project root with the actual tag.

```sh
python3.11 scripts/release.py check v0.3.1
python3.11 scripts/release.py generate v0.3.1
python3.11 scripts/release.py validate v0.3.1
```

The generator produces the Cask, Scoop manifest, and WinGet manifests under `metadata/`. The fixture tests exercise rejection of inconsistent versions, missing files, changed bytes, and draft releases. Fixture metadata is for tests only.

## Publisher setup

The three public repositories exist under KISHORADEAN as README-only placeholders; no package metadata has been published. The `release`, `tap`, `scoop`, and `apt` environments require owner review and allow only `v*` tags. Each package environment needs its own `HORUST_REPOSITORY_TOKEN`. The `release` environment uses the workflow token for the Horust release. Set the repository variable `HORUST_PUBLISH=true` only after provisioning credentials and verifying the release configuration. Pull requests and branch builds run without publisher credentials.

- **Homebrew** uses `homebrew-tap` on `main` with `Casks/horust.rb`. The Cask installs the universal DMG and links both programs. The standalone MCP downloads are for users who only need the server.
- **Scoop** uses `scoop-bucket` on `main` with `bucket/horust.json`. The ZIP root includes the version. Horust stores its user files outside the Scoop installation, so upgrades and removals preserve them.
- **APT** uses `horust-apt` with a dedicated `gh-pages` branch published from its root. The HTTPS landing page is live but currently serves only this placeholder README; no repository metadata has been published. Check the signing key, repository metadata and client installation before advertising the repository. The publisher retains earlier versioned packages for cached indexes.

Use a dedicated offline GPG signing identity for APT. Provision an export of the signing subkey in the `apt` environment secret `HORUST_APT_SIGNING_KEY`. The unattended job needs a signing subkey usable without a password prompt. Store the full uppercase primary key fingerprint in `HORUST_APT_FINGERPRINT` in that environment. Keep the primary private key offline. The script creates and verifies `InRelease` and `Release.gpg` using a temporary keyring. Publish the fingerprint independently through a trusted channel. Rotate the key before expiry and communicate the replacement fingerprint.

### APT client verification

The Pages URL is `https://kishoradean.github.io/horust-apt`. Wait for signed packages and an independently published fingerprint before using this procedure. It checks the key before installation.

```sh
set -eu
work=$(mktemp -d)
curl -fsSL https://kishoradean.github.io/horust-apt/Horust.gpg -o "$work/Horust.gpg"
gpg --show-keys --fingerprint "$work/Horust.gpg"
```

Compare the complete fingerprint against the independently published value. Stop on a mismatch. With the verified key, run these commands in the same shell.

```sh
sudo install -d -m 0755 /etc/apt/keyrings
gpg --dearmor -o "$work/horust.gpg" "$work/Horust.gpg"
sudo install -m 0644 "$work/horust.gpg" /etc/apt/keyrings/horust.gpg
echo 'deb [arch=amd64 signed-by=/etc/apt/keyrings/horust.gpg] https://kishoradean.github.io/horust-apt stable main' | sudo tee /etc/apt/sources.list.d/horust.list
sudo apt update
sudo apt install horust
sudo apt install --only-upgrade horust
sudo apt remove horust
```

Check the installed version with `horust-mcp --version` and compare the user profile before and after each operation. The signed metadata authenticates the index, which authenticates the package. SHA-256 sidecars alone only detect changes relative to a trusted checksum.

### WinGet submission

Download the verified metadata from the release workflow. Check `winget validate --manifest metadata/winget/manifests/k/KISHORADEAN/Horust/0.3.1` on Windows. Submit the three generated YAML files for the actual version in a pull request to [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs). Test the silent installer and uninstaller, confirm the Inno product code, and wait for acceptance. Only after the package is in the public index should users run `winget install --id KISHORADEAN.Horust --exact`.

## Signing and platform scope

macOS builds use ad hoc signing. Gatekeeper can block downloaded applications. Public releases should use a Developer ID Application certificate, hardened runtime, secure timestamp, Apple notarization and a stapled ticket. Verify both executable slices, the bundle and the final DMG before hashing.

The Windows installer is unsigned. SmartScreen can warn about an unknown publisher. Sign both executables before packaging, then sign the installer with Authenticode and a trusted timestamp. Verify signatures before calculating release hashes. Keep code-signing credentials separate from repository credentials.

The initial Linux target is Ubuntu 24.04 on amd64. Check the actual glibc version and shared libraries before supporting other distributions. The AppImage relies on host graphics and desktop services. Linux keychain access requires a running Secret Service session.

## Deferred formats

**RPM** would use a native Fedora build, a spec file, `rpmbuild`, `rpmlint` and signed repository metadata from `createrepo_c`. Map the OpenGL, X11, Wayland, portal and keychain packages to Fedora names. Test DNF upgrades and profile preservation. RPM would simplify Fedora installation but adds native builds, a signing key and a separate repository.

**Flatpak** would need a stable app ID, runtime and SDK, offline Cargo sources and a `flatpak-builder` manifest. Test file portal access, Secret Service, notifications, local Suwayomi networking and executable discovery. The sandbox complicates external KCC and MCP integration. A signed Flatpak remote would simplify runtime distribution after those paths work.
