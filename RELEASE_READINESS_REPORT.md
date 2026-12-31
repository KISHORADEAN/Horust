# Horust 0.3.1 — Release Readiness Report

**Audit date:** 2026-12-31 (WIB)
**Audited commit:** `0f583d054737c7cb3d9e405fbf2737b1bd22fbcb` (`feat/complete-distribution`)
**Repository:** `https://github.com/KISHORADEAN/Horust`
**Target release:** `v0.3.1`
**CI run:** `https://github.com/KISHORADEAN/Horust/actions/runs/52973551384`
**Audit scope:** independent repository/artifact/CI/publishing audit; no rebuild of the packaging system; no publication, tag creation/push, merge, or production-publishing activation.
**Working tree:** `/Users/pradikta/Software-Project/Horust-distribution` on `feat/complete-distribution`, clean before audit edits. This report and the CLI report were added locally; docs were corrected for accuracy. Nothing was pushed.

---

## 1. Executive summary

The 0.3.1 core artifacts and CI pipeline are in good shape. The 11 expected release assets are internally consistent: every checksum matches, every build reports version 0.3.1, the generated metadata matches the CI `verified-release` artifact, and the native platform tests passed in CI for the Linux, Windows, and macOS arm64 paths. The release scripts and fixture tests pass when run with Python 3.11+.

However, **complete public distribution is not ready**:

- `Homebrew`, `Scoop`, and `APT` public repositories are README-only placeholders; no Cask, manifest, APT repository metadata, or signatures have been published.
- WinGet manifests are generated and pass `winget validate`, but they have not been submitted to `microsoft/winget-pkgs`.
- The production publishing path has not been live-tested: `HORUST_PUBLISH` is unset, there are no tags/releases, and the repository/environment secret stores are empty. The `release` and `packages` jobs are configured and fixture-tested, but they did not execute.
- macOS is ad-hoc signed only; Windows is unsigned; notarization/Developer ID/Authenticode signing is not done.
- Intel Mac runtime execution is not tested (no Intel Mac/VM or Rosetta); only the x86_64 architecture slice is verified.
- The two Android integration tests are `#[ignore]` and were not executed; the brief's claim that they ran with `--include-ignored` is not supported by the workflow or logs.
- The actual publish path (GitHub release draft → publish → package repositories) is NOT TESTED because publishing is not activated.

**Core v0.3.1 release status: READY FOR OWNER APPROVAL** for the GitHub artifacts, subject to the owner's review and acceptance of the documented unsigned/ad-hoc/Intel limitations. **Complete public distribution: NOT READY** until the owner actions in sections 8–10 are completed.

**Final recommendation:** **NOT READY for complete public distribution.** The core artifacts are ready for owner approval, but the audit's gate table has blocked package-manager publication, signing, and a live publish-path test. The owner should not treat the public package-manager commands in the docs as currently available.

---

## 2. Source audit

### 2.1 Branch, commit, and working tree

| Item | Result |
|---|---|
| Worktree | `/Users/pradikta/Software-Project/Horust-distribution` |
| Branch | `feat/complete-distribution` |
| Commit inspected | `0f583d054737c7cb3d9e405fbf2737b1bd22fbcb` |
| Upstream | in sync with `origin/feat/complete-distribution` |
| Working tree before audit | clean (no modified/untracked source) |
| `main` | `8bdc8a95152e09435ecd78f93128f12b2726684e` (merge of PR #4) |
| Branch relationship | branch contains `main` plus distribution work; no conflicting/divergent `main` changes; the audit did not merge or modify `main` |
| Recent commits | At the audited commit `0f583d0`: 7 commits ahead of `main` — `0f583d0` scoped Homebrew Cask trust; `bfe05d8` merge current main; `f1bcc92` Scoop metadata/GUI executable; `0d4871a` verify complete matrix/document publishers; `73569b2` initialize isolated Scoop core; `2d1be88` document release/signing requirements/validate Windows managers; `9aa2704` build verified packages and gate metadata on release validation |
| Diff `main..HEAD` | At the audited commit `0f583d0`: 21 files, +1099/−199; distribution-related only; no unrelated source modifications. The audit docs commit `68b3884` adds the two reports and doc corrections (4 files), not part of the audited source. |
| Build outputs | `dist/`, `metadata/`, `release-assets/`, `target/` are gitignored |
| Authoritative release set | `release-assets/` (23 files: 11 assets + 11 sidecars + `SHA256SUMS.txt`) |
| Stale `dist/` | ignored worktree `dist/` contains an older partial 14-file set (including a `Horust.app` directory, dated 2026-12-31 17:29/20:23) with sizes that differ from `release-assets/`; it is not the 0.3.1 release set and was not used for publication |
| `metadata/` | 5 generated files (Cask, Scoop manifest, 3 WinGet manifests); identical to the CI `verified-release/metadata` |

The audit did not overwrite unrelated work. Other worktrees/repos checked were clean: `Horust` @ `8bdc8a9`, `Horust-mcp-automation` @ `3bdba78`, `Horust-volume-epub` @ `538a378`. The `Horust-distribution` worktree is the only one with distribution work.

### 2.2 Path note: `dist/` vs `release-assets/`

This is a pipeline-stage distinction, not a broken path:

- The `build` job packages into `dist/` and runs `scripts/linux_test.sh`, `scripts/windows_test.py`, and `scripts/scoop_test.ps1` against those `dist/` artifacts.
- The `prepare` job downloads the per-platform artifacts into `release-assets/` and runs `release.py check/generate/validate` against the merged set.
- The `release`/`packages` jobs consume `release-assets/`/`verified-release`.

The local worktree `dist/` is an older partial 14-file set with different sizes and is ignored; the audit uses `release-assets/` and the CI artifact. The test scripts' `dist/` assumption is correct for the build job, not a release-path bug.

### 2.3 Generated metadata

`metadata/` contains:

- `tap/Casks/horust.rb` — Cask `0.3.1`, DMG SHA-256, universal DMG URL, `depends_on macos: :big_sur`, `Horust.app`, both binaries, ad-hoc/notarization caveat.
- `scoop/bucket/horust.json` — `0.3.1`, portable ZIP URL/hash, `extract_dir` `Horust-0.3.1-windows-x64`, both `bin` entries, start-menu shortcut; no `persist` because Horust user data lives outside the Scoop installation.
- `winget/.../0.3.1/KISHORADEAN.Horust.yaml`, `.locale.en-US.yaml`, `.installer.yaml` — Inno user-scope installer, silent/upgrade switches, product code `{8E9A7B2C-4F1D-4C6A-9E3B-1A5D7F8C2E40}_is1`, setup EXE URL/hash.

`release.py generate` reproduces the metadata byte-for-byte; `diff -ru metadata /tmp/horust-verified/metadata` is empty. `release.py validate` checks version, URLs, archive paths, and digests. Ruby syntax and YAML loading pass in the `prepare` job.

### 2.4 Documentation changes made by the audit (low-risk, source-only)

The audit corrected four documentation inaccuracies/ambiguities; no packaging logic was changed:

1. `README.md`: replaced "Both support Apple Silicon and Intel" with "Builds include both Apple Silicon and Intel slices; Intel runtime execution is not verified here."
2. `README.md`: APT note now says the repository is not published yet; when available, it requires a published key/verified fingerprint.
3. `docs/DISTRIBUTION.md`: public repositories are described as README-only placeholders with no published metadata.
4. `docs/DISTRIBUTION.md`: APT landing page is described as a placeholder README, not a populated repository; local verification notes Python 3.11+ for the metadata scripts (CI uses 3.13).

The diff was inspected before/after. These are documentation-only edits; they do not change artifacts or workflows.

---

## 3. Artifact verification

Reference: `/Users/pradikta/Software-Project/Horust-distribution/release-assets` and the CI `verified-release` artifact downloaded from run `52973551384` (`/tmp/horust-verified`). The two sets are identical (23 files each). `sha256sum -c SHA256SUMS.txt` reports all 11 assets OK. Every artifact reports version `0.3.1`; no duplicate filenames or missing checksums.

| # | Artifact | Size (bytes) | SHA-256 | Verification | Status |
|---|---|---|---:|---|---|
| 1 | `Horust-macos-universal.dmg` | 17,751,845 | `cf229c676af4cdcf49ed79d3f7545f8c4346fb7c00c24d41563353f09fc42711` | Mounts with `Applications` symlink + `Horust.app`; universal `x86_64 arm64`; `Info.plist` identifier `community.horust.desktop`, version/build 0.3.1, min OS 11.0; `codesign --verify --deep --strict` valid on disk; ad-hoc signature; `spctl` rejected (not notarized); CI native smoke | PASS for validation; notarization/Intel execution NOT DONE/NOT TESTED |
| 2 | `Horust-macos-universal.zip` | 16,421,110 | `255d62ee52a285f8b9f1b5b48c3b65beba57f9e95ef8fdcdf93b6f80dafa2e85` | Extract; same app; universal; ad-hoc valid; CI native smoke | PASS for validation; Intel execution NOT TESTED |
| 3 | `Horust-windows-x64-portable.zip` | 8,149,024 | `070d995c1300a0f74ef9b05c7aabbf698a7362f5c09312dfb3723b6457c3bae9` | Contains `Horust-0.3.1-windows-x64/horust.exe`, `horust-mcp.exe`, docs; both PE32+ x64; unsigned; CI installer/Scoop/MCP smoke | PASS; unsigned/SmartScreen documented |
| 4 | `Horust-windows-x64-setup.exe` | 6,992,883 | `e1cd455f7b94b71f6a02caf334dff428ca3812cc0579c6fc63ead50eb8934a95` | Inno Setup PE32 launcher with x64 payload; unsigned (no Authenticode certificate directory); CI install/reinstall/uninstall passed; WinGet manifest product code/silent switches | PASS for lifecycle; signing BLOCKED/NOT DONE |
| 5 | `horust-linux-x64.AppImage` | 10,889,720 | `591e8a654f72a8576794c28723eb496efa47388e7ec801daf864b3d6b7eb4dc5` | CI Linux `--version` and MCP smoke; executable bit set; AppImage runtime pinned/hashes verified in workflow | PASS |
| 6 | `horust-linux-x64.deb` | 7,471,946 | `fa696170a3ed1c08178098943cef0b19b0d922edaf0ac93a6f7cbb25454574f8` | amd64, version 0.3.1, dependencies, both binaries, desktop file/icon/docs; CI signed APT install/upgrade/downgrade/remove with data preservation | PASS |
| 7 | `horust-linux-x64.tar.gz` | 10,734,985 | `02e4c3027aee727eb30b60b3f31458bd29996b989656d123d32336219bcf0c9d` | Portable folder with both binaries + docs; ELF x64; CI extracted/run `--version` and MCP smoke | PASS |
| 8 | `horust-mcp-linux-x64.tar.gz` | 1,897,995 | `e0bb344149e82d6e208568c742264c9888b3ec602b3a08ed9add50a34c0e45b1` | Standalone MCP + docs; ELF x64 executable; CI MCP smoke (30 tools/list_library) | PASS |
| 9 | `horust-mcp-macos-arm64.zip` | 1,520,569 | `fe8ebf43ee9073e451340d98925e27e08ba04bfc779f653c0fff6b9c03082cd7` | Standalone MCP + docs; Mach-O arm64; native `--version`/`--help`/MCP handshake; CI smoke | PASS |
| 10 | `horust-mcp-macos-x86_64.zip` | 1,657,673 | `4bfb7dd32a5819e831cd479baeeeef488344f26c0aa740dd728b384470595b2b` | Standalone MCP + docs; Mach-O x86_64; static architecture/contents only; not executed (no Rosetta/Intel VM) | ARCHIVE PASS; EXECUTION NOT TESTED |
| 11 | `horust-mcp-windows-x64.zip` | 1,721,686 | `e275de98bb47b81756e1b505f63f3e1e54523b40e6b366742a6acc4ccf5e2166` | Standalone MCP + docs; PE32+ x64; CI MCP smoke | PASS |

Additional checks:

- `SHA256SUMS.txt` has exactly the 11 asset lines; each has a matching `.sha256` sidecar; no extra release files.
- The Cask uses the DMG digest; the Scoop manifest uses the portable ZIP digest; the WinGet installer manifest uses the setup EXE digest; all match `SHA256SUMS.txt`.
- `release.py check/generate/validate` passes with Python 3.11; regenerated metadata is identical to the CI artifact.
- `test_release.py` passes 4/4 with Python 3.11: manifest identity, missing/tampered assets, draft/mismatched release rejection, and single non-forced ref update.
- Local Python 3.9 cannot run `release.py` because it imports `tomllib` (Python 3.11+); the docs now state the requirement. CI uses Python 3.13. This is an environment/tooling note, not an artifact defect.
- The stale ignored `dist/` directory is not the release set; it was not used for checksums or publication.

**Not verified:** macOS Intel runtime; notarization/Developer ID; Windows Authenticode; interactive GUI windows/display on headless CI; Linux distributions other than Ubuntu 24.04; ARM64 Windows/Linux; Android/Suwayomi fixtures; every MCP tool individually.

---

## 4. CI verification

### 4.1 Run and jobs

Run `52973551384` on `feat/complete-distribution` @ `0f583d0`, created 2026-12-31T13:31:14Z, completed 2026-12-31T13:40:21Z, conclusion **success**.

| Job | Result | Notes |
|---|---|---|
| `build` (matrix ubuntu-24.04/windows-2025/macos-15) | success | fmt, clippy `-D warnings`, `cargo test --locked`, release build, packaging, platform lifecycle tests, `check_package.py`, metadata generation, Scoop, WinGet validate, fixture tests |
| `prepare` | success | downloads all platform artifacts into `release-assets/`, runs `release.py check/generate/validate`, Ruby `ruby -c`, YAML load, uploads `verified-release` |
| `winget` | skipped | tag-only; on this branch push the build job's native Windows `winget validate` passed |
| `release` | skipped | requires tag + `vars.HORUST_PUBLISH == 'true'` + repository match + `environment: release`; not activated |
| `packages` | skipped | needs `release`; not activated |
| `status` | skipped | tag-only; reports publisher results on a tag |

No required job was skipped unexpectedly: the build/prepare jobs ran on the branch push; the tag-only/publish-gated jobs are correctly skipped for a branch push. The `winget` job is tag-only, but its validation is also covered by the build job on Windows.

### 4.2 Test evidence

- CI reports **133 normal Rust tests per platform** (plus per-crate passes in the log).
- **Two Android integration tests are `#[ignore]`** — one in `tests/repository.rs`, one in `tests/suwayomi.rs` — and the workflow does **not** pass `--include-ignored`. The logs show `1 ignored` in each Android test binary per platform. They were **not executed**. They require local test APKs/the official Suwayomi release and are documented in the test code.
- **Brief claim correction:** the brief says "2 ignored Android integration tests executed with `--include-ignored`." The workflow and log do not support that. The audit did not run them. This is a **NOT TESTED** item, not a passing item.
- Formatting and clippy: `cargo fmt --all -- --check` and `cargo clippy --locked --all-targets -- -D warnings` passed on all three platforms; no clippy warnings/errors in the logs.
- Release-script fixtures: `python3 scripts/test_release.py` — 4 tests pass locally with Python 3.11 and in the Linux CI job. The mocked publish test prints "Published tap metadata..." from a mocked API; it is not a real publication. The public package repos' HEAD commits are unchanged.
- Package validation: the build jobs run `check_package.py` natively on each OS; the `prepare` job re-runs it on the merged `release-assets/`. The output includes:
  - macOS: DMG/ZIP/MCP arm64 "includes MCP smoke test"; x86_64 MCP "static checks only".
  - Windows: portable ZIP/MCP Windows zip "includes MCP smoke test"; setup EXE "static PE header checks only" (installer lifecycle separately passed).
  - Linux: AppImage/DEB/tar.gz/MCP Linux tar "includes MCP smoke test".
- Checksums: all 11 assets pass `sha256sum -c`; the local and CI `verified-release` sets are identical.
- Installer lifecycle: Windows `0.3.1 installation, reinstall and removal passed`; Scoop local bucket install 0.0.0 → upgrade 0.3.1 → uninstall with shims/shortcut removal; Linux signed APT install/upgrade/downgrade/remove with data preservation; AppImage/portable/MCP smoke pass.
- Metadata: the `prepare` job generated metadata from 11 verified assets, checked version/URLs/archive paths/digests, and validated Ruby/YAML. The local `release.py` run with 3.11 reproduced the metadata byte-for-byte.

### 4.3 Workflow security/permissions

- Top-level `permissions: contents: read`; `release` is the only job with `contents: write`, and only on a `v*` tag with `HORUST_PUBLISH=true` and the owner repository; `packages` inherits read and uses a repository-specific `GH_TOKEN` PAT for ref updates; build/prepare/winget/status do not write.
- Actions are pinned by commit SHA; the AppImage tool/runtime are pinned and SHA-256 verified; the workflow has a concurrency group (`cancel-in-progress: false`) and a 45-minute build timeout.
- The `release` job validates the tag/version, fetches `main`, checks the tagged commit is an ancestor of `main`, creates a **draft**, downloads it, validates the downloaded bytes, publishes, and runs `publish.py check` against the published release. The `packages` job rechecks metadata, signs APT with an ephemeral keyring, and publishes one non-forced ref update per target; APT preserves earlier `pool/` blobs.
- `publish.py` rejects unexpected `.key`/`.pem`/`.asc` metadata entries and non-forced ref updates; `test_release.py` covers draft/mismatch rejection and the single non-forced update.
- **Not live-tested:** the actual GitHub release creation/publish and package repository updates. `HORUST_PUBLISH` is unset; there are no tags/releases; repo/environment secret stores are empty. The release/packages jobs are configured and fixture-tested, but the end-to-end publish path is **NOT TESTED**.

### 4.4 Brief claim vs evidence

| Brief claim | Evidence |
|---|---|
| 133 normal Rust tests | CI per-platform logs/report show 133 normal tests per platform; not re-run locally in full. |
| 2 ignored Android integration tests executed with `--include-ignored` | Not supported: the workflow does not pass `--include-ignored`; logs show the two tests ignored; they require fixtures. NOT TESTED. |
| Distribution implementation passed cross-platform CI | Build/prepare jobs passed on Linux/Windows/macOS arm64; the publish jobs did not run (branch push/publish gate). |
| All required jobs completed | Build/prepare completed; winget/release/packages/status are correctly skipped for a branch push or gated by `HORUST_PUBLISH`/tags. |

---

## 5. Package manager audit

| Package | Public repository / branch | Actual public content | Generated metadata | Publication status / gate |
|---|---|---|---|---|
| Homebrew | `KISHORADEAN/homebrew-tap`, `main` @ `abe768c1` | `README.md` only; no `Casks/horust.rb` | Cask `0.3.1`, DMG SHA-256, URL, `big_sur`, app + both binaries, ad-hoc caveat | **BLOCKED / OWNER ACTION** — path ready via `packages` job; public Cask not committed/published; no token; no live `brew install` against the public tap |
| Scoop | `KISHORADEAN/scoop-bucket`, `main` @ `e086ebd1` | `README.md` only; no `bucket/horust.json` | Scoop `0.3.1`, portable ZIP URL/hash, extract dir, both bins, shortcut | **BLOCKED / OWNER ACTION** — path ready; public manifest not committed/published; no token. CI local Scoop install/upgrade/uninstall passes; public bucket install not possible |
| APT | `KISHORADEAN/horust-apt`, `main`/`gh-pages` @ `eb6a03ad` | `README.md` only; Pages site is 200 but serves only the placeholder README; no `dists/`, `pool/`, `Release`, `InRelease`, `Packages`, or signatures | APT metadata generated by `scripts/apt_repo.py` in CI; production key/fingerprint not provisioned | **BLOCKED / OWNER ACTION** — path ready; public repository metadata/signatures not published; no `HORUST_APT_SIGNING_KEY`/`HORUST_APT_FINGERPRINT`; CI local signed APT repo lifecycle passes; production trust chain not tested |
| WinGet | `microsoft/winget-pkgs` manifest path `manifests/k/KISHORADEAN/Horust` | 404; no `KISHORADEAN.Horust` manifests found | 3 valid manifests; `winget validate` passed in CI/build | **NOT PUBLISHED / OWNER ACTION** — generated/validated, not submitted; no public index entry; no public install/uninstall test |

Details:

- **Homebrew:** the Cask uses the universal DMG and links both `horust` and `horust-mcp`; Homebrew handles install/upgrade/uninstall. The public tap has no Cask, so the documented `brew` commands are conditional ("for use after the tap publishes"). The scoped `brew trust --cask` instruction is included for Homebrew 6+.
- **Scoop:** the manifest uses the portable ZIP and extracts `Horust-0.3.1-windows-x64`, exposing both executables and a shortcut. Horust user data is outside the Scoop installation, so upgrades/removals preserve it; the CI local Scoop test verifies install/upgrade/uninstall and profile preservation. The public bucket has no manifest, so the documented `scoop` commands are conditional.
- **APT:** the CI local APT repo is signed and apt-installable; the workflow can build/sign/publish with the environment key/fingerprint. The public repo/ Pages site are placeholders. The docs document keyring installation, `signed-by`, fingerprint verification, and `apt update/install/upgrade/remove`. The public APT site's meta description says "Signed Horust APT repository for amd64" even though only a README is served; that is misleading and should be corrected when the repository is published.
- **WinGet:** the generated installer manifest uses Inno, user scope, silent/upgrade switches, the setup EXE URL/digest, and the product code; `winget validate` passes. The submission procedure is documented; no PR/public index entry exists, so `winget install` is not currently available.
- Upgrade/uninstall: the generated manifests/configs and the CI local tests cover the expected upgrade/uninstall paths. Actual public package-manager behavior cannot be tested until the metadata is published; the audit did not publish.

---

## 6. Security review

### 6.1 Secrets and publication state

- No secret values were requested, displayed, or reproduced. `gh secret list` and the environment secret lists are empty; `HORUST_PUBLISH` is unset; there are no tags/releases; `HORUST_APT_FINGERPRINT` is unset.
- The workflow references environment secrets `HORUST_APT_SIGNING_KEY` and `HORUST_REPOSITORY_TOKEN`; these are not provisioned. The `release` job uses the automatic `GITHUB_TOKEN`; the `packages` job uses a repository-specific PAT.
- The public package repos are README-only placeholders; the APT Pages site is a placeholder. No release/tag/package metadata has been published.
- No fake credentials or placeholder signing keys were created.

### 6.2 Required credentials (exact names/purposes)

| Credential | Location | Purpose / required scope |
|---|---|---|
| `HORUST_REPOSITORY_TOKEN` | `tap`, `scoop`, `apt` environments (separate tokens) | Fine-grained PAT with contents:write on the target repository (`homebrew-tap`, `scoop-bucket`, `horust-apt`) and contents:read on `KISHORADEAN/Horust` releases; no broad classic PAT; separate per target |
| `HORUST_APT_SIGNING_KEY` | `apt` environment | ASCII-armored private **signing subkey** export usable unattended (no passphrase); primary private key kept offline |
| `HORUST_APT_FINGERPRINT` | `apt` environment variable | Full uppercase primary key fingerprint, published independently through a trusted channel; not a secret |
| `HORUST_PUBLISH` | Repository variable | Set to `true` only after credentials/repository verification; currently unset |

The `release` job uses the automatic `GITHUB_TOKEN` for the draft/publish; the `packages` job uses the environment-specific `HORUST_REPOSITORY_TOKEN`. The audit did not provision any of these.

### 6.3 Least privilege and protections observed

- GITHUB_TOKEN read-only except the release job's `contents: write`; package updates use a scoped PAT; build/prepare/winget/status no write.
- Actions pinned by commit SHA; AppImage tool/runtime SHA-256 verified; no third-party unpinned actions in the audited workflow.
- Secrets handled in memory/temp keyrings; `APT_KEY` is unset after import; metadata publication rejects `.key`/`.pem`/`.asc` files; APT preserves prior `pool/` blobs; one non-forced ref update per target.
- Publishing guards: tag/version match, `HORUST_PUBLISH`, repository match, tag ancestor of `main`, draft creation + downloaded-byte validation, post-publish digest check, fixture tests for draft/mismatch and single ref update.
- Environments `release`/`tap`/`scoop`/`apt` require reviewer approval and allow only `v*` tags; deployment branch policies are tag-only.

### 6.4 Findings / limitations

1. **No branch/tag protection rulesets**; `main` is not protected, and no tag ruleset was found. The workflow/environment still require a `v*` tag and an ancestor-of-`main` check, but enabling branch/tag protection/rulesets is recommended.
2. **`prevent_self_review: false`** on the environments; the owner can self-approve. If independent approval is required, add a second reviewer or enable prevention. The owner must still give explicit approval before publication.
3. **Draft-before-validation:** the release job creates a draft before downloading/validating it. A failed validation leaves a draft (not public); add cleanup/documentation or accept operational cleanup. The draft is not a public release.
4. **Post-publish check:** `publish.py check` runs after publication. If it fails, the release is already public; the pre-publish validation is the gate. Document partial-failure/rerun behavior.
5. **Independent package repositories:** GitHub cannot update tap/scoop/apt atomically. If one package target fails after the release is public, the release is complete but one index may be partial; rerun the failed job and verify all three.
6. **Production APT trust not tested:** the CI uses an ephemeral local key; the production key/fingerprint/repository metadata are not provisioned. The public site's meta description is misleading until populated.
7. **Publish path not live-tested:** no tag/release/`HORUST_PUBLISH`; the actual release/package jobs did not execute. The fixture tests and code review are not a substitute for an owner-approved live run.
8. **No secrets exposed** in this audit; the `gh` token was present only in the environment and was not included in this report or any file.

---

## 7. Platform compatibility and signing

### 7.1 Tested / not tested

| Platform | Architecture | Evidence | Notes |
|---|---|---|---|
| Ubuntu 24.04 | amd64 | CI Linux: DEB/AppImage/tar/MCP lifecycle, signed APT local repo, data preservation, `ldd`, `--version`, MCP smoke | GUI window/display not exercised (headless); other distros not tested |
| Windows 11/2025 | x64 | CI Windows: installer/reinstall/uninstall, Scoop install/upgrade/uninstall, WinGet validate, portable/MCP smoke | GUI window not exercised; only windows-2025 runner; unsigned/SmartScreen |
| macOS 15 | arm64 | CI macOS: DMG/ZIP/MCP arm64 smoke; local mount/extract/signature/spctl | GUI window not exercised; notarization not done |
| macOS | x86_64 | Architecture inspection: universal slices present | **Runtime NOT TESTED**; no Intel Mac/VM or Rosetta; README now says not verified |
| Windows/Linux ARM64 | — | Not built/not tested | Not claimed |
| Intel Mac runtime | x86_64 | Architecture only | **NOT TESTED**; outstanding test or documented limitation |

### 7.2 macOS bundle/dependencies

- Universal app: `lipo` reports `x86_64 arm64` for both `horust` and `horust-mcp`; `LC_BUILD_VERSION` minos 11.0, SDK 15.5.
- Bundle: `Contents/MacOS/horust`, `Contents/MacOS/horust-mcp`, `Contents/Resources/Horust.icns`, `Info.plist`, `_CodeSignature/CodeResources`; no bundled frameworks directory.
- Load commands link system frameworks (AppKit, Foundation, CoreGraphics, etc.); no separate `libsqlite3.dylib` dependency appears, so SQLite is not an external dynamic dependency in the inspected bundle (static/embedded or system-internal). The arm64/Linux MCP/library smoke exercises SQLite through `list_library`; Intel runtime is not tested.
- DMG mounts with `Applications` symlink + `Horust.app`; ZIP extracts the app + docs; ad-hoc signature valid on disk; `spctl` rejects (not notarized); no notarization/stapling.
- Intel: architecture slice present; no Intel execution; Rosetta not installed (`arch -x86_64 /bin/true` failed). The safest additional test is an Intel Mac/VM; Rosetta is supplemental only and not equivalent. Documented as outstanding/limitation.

### 7.3 Windows

- Inno Setup per-user installer (`PrivilegesRequired=lowest`, `{localappdata}\Programs\Horust`), x64 allowed, optional desktop shortcut, required PATH integration, `ChangesEnvironment=yes`, uninstaller removes the PATH entry with a guard; no `SignTool`/Authenticode.
- Setup EXE is a PE32 Inno launcher; payload/portable/MCP binaries are PE32+ x64. The portable ZIP contains both executables + docs.
- CI install/reinstall/uninstall passed; single PATH entry; profile preserved; uninstall leaves nothing and does not remove user data. Scoop local install/upgrade/uninstall passed. WinGet validate passed. The installer is unsigned; SmartScreen may warn; no Authenticode claim.
- No ARM64 Windows build; no Windows on-arm/other runner tested.

### 7.4 Linux

- DEB: amd64, version 0.3.1, `Depends: libgl1, libxkbcommon0, libx11-6, libwayland-client0, xdg-desktop-portal, libgcc-s1, libc6 (>= 2.39)`, both binaries, desktop file/icon/docs; CI signed APT install/upgrade/downgrade/remove with data preservation.
- AppImage: CI run/smoke; executable bit; workflow pins/verifies appimagetool/runtime.
- Portable tar.gz: ELF x64, extracted/run/smoke; `ldd` clean on the CI Ubuntu runner.
- No RPM/Flatpak; no other distros/glibc versions tested; AppImage host graphics/desktop services assumptions documented.

### 7.5 Signing status

| Platform | Current | Required for public trust | Status |
|---|---|---|---|
| macOS | ad-hoc; not notarized | Developer ID Application, hardened runtime, secure timestamp, notarization/stapling; verify slices/bundle/DMG | NOT DONE; documented; `spctl` rejects |
| Windows | unsigned; no Authenticode | Sign both executables and installer with Authenticode + timestamp; verify before hashing | NOT DONE; documented; SmartScreen |
| Linux | SHA-256 sidecars; APT repository GPG (path/code) | Release checksums + APT repo/InRelease signatures; key trust instructions | Checksums PASS; production APT signing/keys NOT PROVISIONED; CI local signature test passes |

Do not claim unsigned binaries are signed, ad-hoc macOS is notarized, or Intel execution is verified.

---

## 8. Remaining blockers and exact owner actions

The audit did not perform these actions. They are owner-approved release/publishing steps.

1. **Merge the feature branch to `main` through the owner's normal review/merge process.** The branch is clean and ahead of `main` @ `8bdc8a9`; the release job requires the tagged commit to be an ancestor of `main`. The audit did not merge or modify `main`.
2. **Provision environment credentials/variables:**
   - `HORUST_REPOSITORY_TOKEN` in `tap`, `scoop`, `apt` environments (separate fine-grained PATs; contents:write on each target repo, contents:read on Horust releases).
   - `HORUST_APT_SIGNING_KEY` in the `apt` environment (unattended signing subkey; primary key offline).
   - `HORUST_APT_FINGERPRINT` in the `apt` environment (full uppercase primary key fingerprint; publish independently).
   - `HORUST_PUBLISH` repository variable = `true` only after the above and after reviewing the release configuration. Keep it unset until then.
   - Ensure the `release`/`tap`/`scoop`/`apt` environments still require reviewer approval and allow only `v*` tags. Consider adding a second reviewer/enabling `prevent_self_review` if independent approval is required.
3. **Create and push the annotated `v0.3.1` tag on the approved commit** (after merging to `main`), e.g. `git tag -a v0.3.1 <commit> -m "Horust 0.3.1"` and `git push origin v0.3.1`. The audit did not create/push a tag. The tag must match `Cargo.toml` 0.3.1 and the workflow will verify the ancestor relationship.
4. **Trigger/review the release:** pushing the `v0.3.1` tag runs build/prepare/winget; with `HORUST_PUBLISH=true` and the `release` environment, the workflow creates a draft, validates downloaded bytes, publishes, and runs `publish.py check`. The owner must approve the `release` environment deployment and review/edit the draft release notes. The audit did not publish.
5. **Publish package metadata:** the `packages` job (tap/scoop/apt) publishes after the release; each environment requires approval. The owner must approve each target and verify:
   - `homebrew-tap` has `Casks/horust.rb`; `scoop-bucket` has `bucket/horust.json`; `horust-apt` has `dists/`, `pool/`, `Release`, `InRelease`, `Release.gpg`, `Horust.gpg`, and the signed DEB.
   - Install/upgrade/uninstall from the public repositories; verify the APT fingerprint independently; verify the Scoop profile preservation and Homebrew Cask install/upgrade/uninstall.
   - If a target fails, rerun only that job; do not assume atomicity across independent repositories.
6. **WinGet:** create a PR to `microsoft/winget-pkgs` with the three manifests for 0.3.1, test the silent installer/uninstaller/product code, and wait for acceptance. Only then should users run `winget install --id KISHORADEAN.Horust --exact`. The audit did not submit.
7. **Signing/notarization (owner decision):**
   - macOS: obtain/use a Developer ID Application certificate, hardened runtime, notarization/stapling, or explicitly accept ad-hoc/Gatekeeper workarounds. Re-run `codesign`/`spctl`, update the Cask caveat/README, and re-run `release.py`/CI.
   - Windows: obtain an Authenticode certificate/timestamp, sign both executables and the installer, verify before hashing, update the README/iss, and re-run CI. Or explicitly accept unsigned/SmartScreen.
   - The audit did not sign or claim signatures.
8. **Intel Mac runtime:** test the x86_64 desktop/MCP on an Intel Mac or suitable VM (GUI/library/SQLite/MCP), or explicitly accept the limitation and label the build appropriately. Rosetta is supplemental, not a substitute. The audit did not test Intel execution.
9. **Android integration tests:** run the two `#[ignore]` tests with `--include-ignored` on a suitable machine with the required local APKs/official Suwayomi release, or document why they remain ignored. The audit did not run them; the brief's execution claim is not supported.
10. **Documentation/publication cleanup:** review/merge the audit's doc corrections and the two reports; update the APT Pages meta description/placeholder when publishing; review/edit the GitHub Release draft notes; include the CLI distribution report if desired. Clean up any failed draft/release on retry. Do not enable `HORUST_PUBLISH` until steps 2–5 are ready.
11. **Hardening (recommended, not blocking the audit):** enable branch/tag protection/rulesets, consider a second reviewer/`prevent_self_review`, add a failed-draft cleanup, and document partial package-repository failure/rerun behavior.

---

## 9. Release checklist

| Gate | Requirement | Status | Evidence / note |
|---|---|---|---|
| Source | Approved code and clean branch | **REQUIRES OWNER APPROVAL** | Clean branch @ `0f583d0`; 21-file diff; no unrelated changes; owner must merge/review; audit did not modify `main` |
| CI | Required checks pass | **PASS (partial)** | Build/prepare success; 133 normal tests/platform; fmt/clippy; lifecycle/checksum/metadata; Android integration NOT TESTED; publish path NOT TESTED |
| macOS | DMG and ZIP validated | **PASS** | Mount/extract, universal slices, bundle/metadata, signatures, CI smoke; notarization NOT DONE; Intel execution NOT TESTED |
| Windows | EXE and ZIP validated | **PASS** | Installer/reinstall/uninstall, Scoop, WinGet validate, portable/MCP smoke; unsigned/SmartScreen documented |
| Linux | DEB, AppImage and TAR.GZ validated | **PASS** | Signed APT local lifecycle/upgrade/downgrade/remove/data, AppImage/tar/MCP smoke; public APT repo empty |
| MCP CLI | All expected builds validated | **PASS (archives/checksums); partial execution** | 4/4 contents/architectures/checksums; arm64 native, Windows/Linux CI, macOS x86_64 static only |
| Checksums | All checksums match | **PASS** | 11/11 `sha256sum -c`; metadata digests match; no duplicates/missing |
| Homebrew | Production publishing path ready | **BLOCKED** | Public tap placeholder; no Cask committed; no token; path/job ready; owner must publish/verify |
| Scoop | Production publishing path ready | **BLOCKED** | Public bucket placeholder; no manifest committed; no token; path/job ready; owner must publish/verify |
| APT | Production signing and publishing ready | **BLOCKED** | Public repo/ Pages placeholder; no key/fingerprint/metadata; CI local signature test passes; owner must provision/sign/publish/verify |
| Security | No secrets exposed | **PASS with findings** | No secret values/empty stores; no tags/releases/`HORUST_PUBLISH`; no branch/tag protection; self-review; draft/post-publish notes; no live publish |
| Documentation | Installation guide complete | **PASS after fixes** | README/docs corrected; CLI report added; GitHub Release notes not created (workflow generates at publish); placeholders documented |
| Signing | Platform limitations documented | **PASS for documentation; signing NOT DONE** | Ad-hoc/unsigned/notarization/Authenticode gaps documented; actual signatures not performed |

---

## 10. Final recommendation and report path

**Final recommendation: NOT READY for complete public distribution.** The core v0.3.1 artifacts and CI are **READY FOR OWNER APPROVAL**, but the package-manager publication, production signing/notarization, live publish-path test, Intel runtime, Android integration, and WinGet submission remain owner actions/limitations. The owner should not treat the docs' package-manager commands as currently available or claim Intel execution/signing that was not verified.

- Core release: `0f583d054737c7cb3d9e405fbf2737b1bd22fbcb`; 11/11 checksums; CI build/prepare success; generated metadata identical to `verified-release`.
- Complete distribution: blocked on the public repository/credential/signing/publish-path items above.

**Reports:**
- `RELEASE_READINESS_REPORT.md` (this file)
- `CLI_DISTRIBUTION_REPORT.md`

Both are in `/Users/pradikta/Software-Project/Horust-distribution/` on `feat/complete-distribution`, added in local commits (first docs commit `68b3884`, plus follow-up clarification if applicable); they were not pushed. The audited source commit remains `0f583d054737c7cb3d9e405fbf2737b1bd22fbcb` (7 commits ahead of `main`); the audit docs/reports are additional local commits and are not part of the audited source.

**Bottom line:** the distribution implementation is sound and the core artifacts are ready for owner review, but this is not a complete public distribution yet. The exact next gate is owner approval, credential provisioning, a merge/tag, an approved live release/package run, and the signing/Intel/Android/WinGet decisions documented above.