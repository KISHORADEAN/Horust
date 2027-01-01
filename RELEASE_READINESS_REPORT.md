# Horust 0.3.1 — Release Readiness and Hardening Report

**Audit date:** 2027-01-01 (WIB)
**Audited source:** `0f583d054737c7cb3d9e405fbf2737b1bd22fbcb` (`feat/complete-distribution`)
**Branch head before hardening:** `10ef155e4e395222149ab991cb89749a22f96da5` (docs commits `68b3884`, `10ef155`)
**Hardening commit:** `4a92930` (pipeline changes/report); the report/docs cleanup commit is the final branch head and its SHA is recorded in the handoff.
**Repository:** `https://github.com/KISHORADEAN/Horust`
**Target release:** `v0.3.1`
**CI evidence:** run `52973551384` on the audited source (build/prepare success; release/packages/status skipped) and new run `53081962684` on hardening commit `4a92930` (build/prepare success; release/packages/verify skipped; status success). The new run is the final build/prepare evidence.
**Audit scope:** independent repository/artifact/CI/publishing audit and pipeline hardening; no rebuild of the packaging system; no publication, tag creation/push, merge, production-publishing activation, or production package-metadata push.

---

> **Audited snapshot (2027-01-01):** `main` @ `24312f200de4d6151347f56ebba444f3f3a48a3c`; Python **39/39**; CI run `53134392313` green. Sections 1–13 include earlier historical audits/counts (20/20, 33/33); section 12 is the current completion pass. Use the current status/CI above.

---

## 1. Executive summary

The 0.3.1 core artifacts and CI pipeline are in good shape. The 11 expected release assets are internally consistent: every checksum matches, every build reports version 0.3.1, the generated metadata matches the CI `verified-release` artifact, and the native platform tests passed in CI for the Linux, Windows, and macOS arm64 paths. The release scripts, fixture tests, package validation, metadata regeneration, and the new hardening fixtures pass with Python 3.11+.

**Verdict: READY FOR A HUMAN-REVIEWED PR — NOT READY FOR PUBLICATION.**

Hardening completed in this pass:

- Replaced the inline release steps with `scripts/release_flow.py`: an existing matching draft is reused, a matching published release is verified and left alone, a created draft is cleaned up on failure, and a pre-existing invalid draft/published release is never modified.
- Added a post-publish re-download and byte validation in the release flow, plus a separate `verify` job that checks all three package repositories after the matrix.
- Added ref verification after every non-forced ref update and a bounded retry for a rejected PATCH (concurrent move), with the commit/ref consistency rechecked.
- Added APT `--seed` support so the `Packages`/`InRelease` index is rebuilt from the full pool, preserving older versions; the workflow now clones the previous `gh-pages` and passes the seed when available.
- Added stale WinGet version pruning/ rejection in `release.py generate/validate`, LF sidecar writing in `package.py`, and a CRLF sidecar guard in the workflow.
- Added 20 release-script tests covering the flow, ref retry/verification, stale metadata, APT seed/index, and verify mismatches.

Still unresolved or owner-required:

- The actual live publish path (draft → publish → all three package repositories) has not been executed: `HORUST_PUBLISH` is unset, there are no tags/releases, and repository/environment secret stores are empty. The new jobs are configured and fixture-tested, but an owner-approved tag run is required.
- Public Homebrew/Scoop/APT repositories are README-only placeholders; the APT Pages site serves only a README and its meta description falsely advertises a signed repository. No Cask/manifest/APT metadata/signatures are published.
- WinGet manifests are generated and schema-validated but not submitted to `microsoft/winget-pkgs`.
- macOS is ad-hoc signed only; Windows is unsigned; notarization/Developer ID/Authenticode are not done. Intel Mac runtime is not tested.
- No branch/tag protection rulesets; `prevent_self_review` is false and environments allow admins to bypass; the environments require one reviewer (`KISHORADEAN`) and tag-only branch policies. There is a single environment approval before the draft; the workflow does not provide a separate reviewer-visible draft/publish gate.
- The public APT repository/ Pages metadata, production APT key/fingerprint, and live package installs are not provisioned/tested.

**Core v0.3.1 GitHub artifacts: READY FOR OWNER APPROVAL**, subject to the documented unsigned/ad-hoc/Intel limitations. **Complete public distribution: NOT READY** until the owner actions in sections 8–10 are completed.

**Final recommendation:** **READY FOR A HUMAN-REVIEWED PR; NOT READY FOR PUBLICATION.** The distribution implementation and hardening are sound and tested in fixtures; the owner should not treat the public package-manager commands as currently available, and should not claim Intel execution, signing, or live publication that was not verified.

---

## 2. Source audit

### 2.1 Branch, commit, and working tree

| Item | Result |
|---|---|
| Worktree | the distribution worktree on `feat/complete-distribution` |
| Audited source | `0f583d054737c7cb3d9e405fbf2737b1bd22fbcb` |
| Branch head before hardening | `10ef155e4e395222149ab991cb89749a22f96da5` (2 docs commits on top of the audited source) |
| Hardening commit | `4a92930` (pipeline changes/report); the report/docs cleanup commit is the final branch head (SHA in the handoff) |
| Upstream | `origin/feat/complete-distribution` was at `0f583d0` before the docs commits; the docs/hardening commits were not pushed at audit time and are pushed only after the final safety checks |
| `main` | `8bdc8a95152e09435ecd78f93128f12b2726684e` (merge of PR #4); untouched |
| Branch relationship | the branch contains `main` plus distribution work; no conflicting/divergent `main` changes; the audit did not merge or modify `main` |
| Recent commits | audited source `0f583d0` (7 commits ahead of `main`): scoped Homebrew Cask trust; merge current main; Scoop metadata/GUI executable; full matrix/publisher docs; isolated Scoop core; release/signing docs + Windows managers on native runners; verified packages/metadata gate. Docs commits `68b3884`/`10ef155` added the reports/doc corrections. Hardening commit `4a92930` adds `release_flow.py`, the workflow/pipeline changes, and this report; the report/docs cleanup commit is the final branch head. |
| Diff `main..HEAD` | at `0f583d0`: 21 files, +1099/−199, distribution-related only. The docs commits add the reports/doc corrections. The hardening commit adds the pipeline scripts/tests/workflow changes and this report. |
| Build outputs | `dist/`, `metadata/`, `release-assets/`, `target/` are gitignored |
| Authoritative release set | `release-assets/` (23 files: 11 assets + 11 sidecars + `SHA256SUMS.txt`) |
| Stale `dist/` | ignored worktree `dist/` contains an older partial 16-file set (including a `Horust.app` directory) with sizes that differ from `release-assets/`; it is not the 0.3.1 release set and was not used for publication |
| `metadata/` | 5 generated files (Cask, Scoop manifest, 3 WinGet manifests); identical to the CI `verified-release/metadata`; `generate` now prunes stale WinGet versions and `validate` rejects them |

The audit did not overwrite unrelated work. Other worktrees/repos checked were clean: `Horust` @ `8bdc8a9`, `Horust-mcp-automation` @ `3bdba78`, `Horust-volume-epub` @ `538a378`. The distribution worktree is the only one with distribution work.

### 2.2 Path note: `dist/` vs `release-assets/`

This is a pipeline-stage distinction, not a broken path:

- The `build` job packages into `dist/` and runs `scripts/linux_test.sh`, `scripts/windows_test.py`, and `scripts/scoop_test.ps1` against those `dist/` artifacts.
- The `prepare` job downloads the per-platform artifacts into `release-assets/`, rejects CRLF sidecars, and runs `release.py check/generate/validate` against the merged set.
- The `release`/`packages` jobs consume `release-assets/`/`verified-release`.

The local worktree `dist/` is an older partial 16-file set with different sizes and is ignored; the audit uses `release-assets/` and the CI artifact. The test scripts' `dist/` assumption is correct for the build job, not a release-path bug. The `prepare` job does not re-run the full content-level `check_package.py`; the build jobs do that natively per OS, and `prepare` re-runs the checksum/metadata checks on the merged set.

### 2.3 Generated metadata

`metadata/` contains:

- `tap/Casks/horust.rb` — Cask `0.3.1`, DMG SHA-256, universal DMG URL, `depends_on macos: :big_sur`, `Horust.app`, both binaries, ad-hoc/notarization caveat.
- `scoop/bucket/horust.json` — `0.3.1`, portable ZIP URL/hash, `extract_dir` `Horust-0.3.1-windows-x64`, both `bin` entries, start-menu shortcut; no `persist` because Horust user data lives outside the Scoop installation.
- `winget/.../0.3.1/KISHORADEAN.Horust.yaml`, `.locale.en-US.yaml`, `.installer.yaml` — Inno user-scope installer, silent/upgrade switches, product code `{8E9A7B2C-4F1D-4C6A-9E3B-1A5D7F8C2E40}_is1`, setup EXE URL/hash.

`release.py generate` reproduces the metadata byte-for-byte and prunes any stale `winget/.../Horust/<old-version>` directory; `validate` requires exactly the current version directory. `diff -r` against the CI metadata is clean. Ruby syntax and YAML loading pass in the `prepare` job.

### 2.4 Documentation changes made by the audit/hardening

Documentation-only corrections, no packaging logic changes:

1. `README.md`: Intel runtime is not verified; builds include both slices.
2. `README.md`: APT repository is not published yet; a published key/verified fingerprint is required when available.
3. `docs/DISTRIBUTION.md`: public repositories are README-only placeholders; the APT Pages site is a placeholder, not a populated repository; Python 3.11+ is required for the metadata scripts (CI uses 3.13).
4. This report and `CLI_DISTRIBUTION_REPORT.md`: corrected the 133/132 Windows test-count ambiguity, the macOS per-slice minimum versions, `/usr/bin/true` (not `/bin/true`), the stale 16-file `dist/`, the `prepare`/content-check scope, the Windows app EXE VERSION-resource/synthetic-upgrade limitations, the WinGet schema-only status, and the stale absolute paths/not-pushed claims.
5. The hardening changes are source/workflow changes, not documentation-only; see section 8.

---

## 3. Artifact verification

Reference: `release-assets/` in the worktree and the CI `verified-release` artifacts from runs `52973551384` (audited) and `53081962684` (hardened). The two sets were identical (23 files each) before the sidecar fix; the hardened run regenerated the LF sidecars. `sha256sum -c SHA256SUMS.txt` reports all 11 assets OK; every artifact reports version `0.3.1`; no duplicate filenames or missing checksums.

**Sidecar CRLF finding (fixed):** the pre-fix CI artifact had 3 Windows `.sha256` sidecars with CRLF line endings; `sha256sum -c` per sidecar passed 8/11. `scripts/package.py` now writes sidecars with `newline="\n"`, and the `prepare` job rejects any CRLF sidecar. The three local sidecars were normalized and all 11 sidecar checks pass locally; the pre-fix CI artifact still shows 8/11 until a rebuild. The 11 artifact hashes and `SHA256SUMS.txt` are unchanged; the source fix plus rebuild is what replaces the sidecars. The new run `53081962684` on `4a92930` passed the CRLF guard and metadata/verify steps; it is the final build/prepare evidence.

| # | Artifact | Size (bytes) | SHA-256 | Verification | Status |
|---|---|---|---:|---|---|
| 1 | `Horust-macos-universal.dmg` | 17,751,845 | `cf229c676af4cdcf49ed79d3f7545f8c4346fb7c0c24d41563353f09fc42711` | Mounts with `Applications` symlink + `Horust.app`; universal `x86_64 arm64`; `Info.plist` identifier `community.horust.desktop`, version/build 0.3.1, min OS 11.0 (per-slice: arm64 11.0, x86_64 10.12); `codesign --verify --deep --strict` valid; ad-hoc; `spctl` rejected; CI native smoke | PASS for validation; notarization/Intel execution NOT DONE/NOT TESTED |
| 2 | `Horust-macos-universal.zip` | 16,421,110 | `255d62ee52a285f8b9f1b5b48c3b65beba57f9e95ef8fdcdf93b6f80dafa2e85` | Extract; same app; universal; ad-hoc valid; CI native smoke | PASS for validation; Intel execution NOT TESTED |
| 3 | `Horust-windows-x64-portable.zip` | 8,149,024 | `070d995c1300a0f74ef9b05c7aabbf698a7362f5c09312dfb3723b6457c3bae9` | Contains `Horust-0.3.1-windows-x64/horust.exe`, `horust-mcp.exe`, docs; both PE32+ x64; unsigned; CI installer/Scoop/MCP smoke; app EXEs have no VERSION resource | PASS; unsigned/SmartScreen documented; VERSION metadata absent |
| 4 | `Horust-windows-x64-setup.exe` | 6,992,883 | `e1cd455f7b94b71f6a02caf334dff428ca3812cc0579c6fc63ead50eb8934a95` | Inno Setup PE32 launcher with x64 payload; unsigned (no Authenticode certificate directory); CI install/reinstall/uninstall passed; WinGet manifest product code/silent switches; upgrade test uses a synthetic 0.0.0 installer | PASS for lifecycle; signing BLOCKED/NOT DONE; synthetic upgrade |
| 5 | `horust-linux-x64.AppImage` | 10,889,720 | `591e8a654f72a8576794c28723eb496efa47388e7ec801daf864b3d6b7eb4dc5` | CI Linux `--version` and MCP smoke; executable bit; AppImage runtime pinned/hashes verified | PASS |
| 6 | `horust-linux-x64.deb` | 7,471,946 | `fa696170a3ed1c08178098943cef0b19b0d922edaf0ac93a6f7cbb25454574f8` | amd64, 0.3.1, dependencies, both binaries, desktop/icon/docs; CI signed APT install/upgrade/downgrade/remove with data preservation | PASS |
| 7 | `horust-linux-x64.tar.gz` | 10,734,985 | `02e4c3027aee727eb30b60b3f31458bd29996b989656d123d32336219bcf0c9d` | Portable folder with both binaries + docs; ELF x64; CI extracted/run/smoke | PASS |
| 8 | `horust-mcp-linux-x64.tar.gz` | 1,897,995 | `e0bb344149e82d6e208568c742264c9888b3ec602b3a08ed9add50a34c0e45b1` | Standalone MCP + docs; ELF x64; CI MCP smoke (30 tools/list_library) | PASS |
| 9 | `horust-mcp-macos-arm64.zip` | 1,520,569 | `fe8ebf43ee9073e451340d98925e27e08ba04bfc779f653c0fff6b9c03082cd7` | Standalone MCP + docs; Mach-O arm64; native `--version`/`--help`/MCP handshake; CI smoke | PASS |
| 10 | `horust-mcp-macos-x86_64.zip` | 1,657,673 | `4bfb7dd32a5819e831cd479baeeeef488344f26c0aa740dd728b384470595b2b` | Standalone MCP + docs; Mach-O x86_64; static architecture/contents only; not executed (no Rosetta/Intel VM) | ARCHIVE PASS; EXECUTION NOT TESTED |
| 11 | `horust-mcp-windows-x64.zip` | 1,721,686 | `e275de98bb47b81756e1b505f63f3e1e54523b40e6b366742a6acc4ccf5e2166` | Standalone MCP + docs; PE32+ x64; CI MCP smoke | PASS |

Additional checks:

- `SHA256SUMS.txt` has exactly the 11 asset lines; each has a matching `.sha256` sidecar; no extra release files.
- The Cask uses the DMG digest; the Scoop manifest uses the portable ZIP digest; the WinGet installer manifest uses the setup EXE digest; all match `SHA256SUMS.txt`.
- `release.py check/generate/validate` passes with Python 3.11; regenerated metadata is identical to the CI artifact; stale WinGet versions are pruned/rejected.
- `test_release.py` passes 20/20 with Python 3.11: manifest identity, missing/tampered assets, draft/mismatch rejection, single non-forced ref update, rejected-PATCH retry/ref verification, stale WinGet prune/rejection, APT seed/full index, release-flow prepare/publish/cleanup, and verify mismatches.
- Local Python 3.9 cannot run `release.py` because it imports `tomllib` (Python 3.11+); the docs state the requirement. CI uses Python 3.13.
- The stale ignored `dist/` directory (16 files) is not the release set; it was not used for checksums or publication.

**Not verified:** macOS Intel runtime; notarization/Developer ID; Windows Authenticode; interactive GUI windows/display on headless CI; Linux distributions other than Ubuntu 24.04; ARM64 Windows/Linux; Android/Suwayomi fixtures (executed locally with the fixture, not in CI); every MCP tool individually.

---

## 4. CI and test verification

### 4.1 Audited run and jobs

Run `52973551384` on `feat/complete-distribution` @ `0f583d0`, created 2026-12-31T13:31:14Z, completed 2026-12-31T13:40:21Z, conclusion **success**.

| Job | Result | Notes |
|---|---|---|
| `build` (ubuntu-24.04/windows-2025/macos-15) | success | fmt, clippy `-D warnings`, `cargo test --locked`, release build, packaging, platform lifecycle tests, `check_package.py`, metadata generation, Scoop, WinGet validate, fixture tests |
| `prepare` | success | downloads artifacts into `release-assets/`, runs `release.py check/generate/validate`, Ruby `ruby -c`, YAML load, uploads `verified-release` (pre-hardening; no CRLF guard/verify job yet) |
| `winget` | skipped | tag-only; the build job's native Windows `winget validate` passed |
| `release` | skipped | tag + `HORUST_PUBLISH=true` + repository match + `environment: release`; not activated |
| `packages` | skipped | needs `release`; not activated |
| `status` | skipped | tag-only in the audited run; reports publisher results on a tag |

The hardening commit adds the CRLF guard, the `release_flow` steps, the `verify` job, job timeouts/concurrency, `persist-credentials: false`, and the APT seed. New CI run `53081962684` on `4a92930` passed build/prepare (builds, prepare, status); release/packages/verify were skipped (verify is tag-only). The publish jobs remain skipped until a `v*` tag with `HORUST_PUBLISH=true` and environment approval.

### 4.2 Test evidence

- **Rust:** CI reports 133 normal tests on Linux/macOS and 132 on Windows (the difference is a platform-gated test; the old report's single 133 was imprecise). The full local suite with `--include-ignored` is **135 passed, 0 failed, 0 ignored**, including the two Android integration tests. One earlier full run showed a transient flake in `mcp_automation::approval_required_mode_gates_every_writing_workflow_action_from_other_modes`; a clean full rerun passed 135/135. The flake was not reproduced in the final run; the test is timing-sensitive under load.
- **Android integration tests:** both `#[ignore]` tests are env-gated and were executed locally with the fixture: `HORUST_TEST_APK=target/android-fixture/demo.apk`, the extracted Suwayomi v2.4.2373 archive, and the pinned ECJ/android.jar/aapt2/toolchain. `tests/repository.rs` and `tests/suwayomi.rs` each passed; the full suite 135/135. The workflow still does not pass `--include-ignored` (the fixtures/toolchain are not available in CI); the tests remain `#[ignore]` for CI, but they are no longer “not executed” for this audit. The commands are documented in the report/owner actions.
- **Release-script tests:** `python3.11 scripts/test_release.py` — **20/20 pass** locally with Python 3.11. Coverage includes manifest identity, missing/tampered assets, draft/mismatch rejection, single non-forced ref update, rejected-PATCH retry + ref verification, stale WinGet prune/rejection, APT seed/full index, release-flow prepare/publish/cleanup, and verify mismatches. The mocked publish tests are fixtures, not real publication.
- **Package validation:** the build jobs run `check_package.py` natively per OS. The output includes macOS DMG/ZIP/MCP arm64 smoke, Windows portable/setup static/lifecycle, Linux AppImage/DEB/tar/MCP smoke, and the MCP static-only cases. The merged `release.py check` passes 11/11; after sidecar normalization all 11 sidecar checks pass locally. The pre-fix CI artifact had 8/11 sidecars; the source fix and rebuild address it.
- **Metadata:** `release.py generate/validate` reproduces the CI metadata byte-for-byte; stale WinGet versions are pruned/rejected; Ruby/YAML pass.
- **Formatting/clippy:** CI build/prepare passed `cargo fmt --all -- --check` and `cargo clippy --locked --all-targets -- -D warnings` on all three platforms. The hardening changes are Python/YAML; the Rust code was not re-run in this pass beyond the full suite above.
- **Workflow lint:** `actionlint` passes on the hardened workflow; Python `py_compile` passes; the workflow's CRLF guard and new jobs are syntactically valid.
- **APT fixture:** the APT seed test builds a repository from a seed pool plus the new deb and asserts both old and new packages are in the regenerated `Packages` and that `InRelease` exists. The stubs are test-only; no production key was used.

### 4.3 Workflow security/permissions (hardened)

- Top-level `permissions: contents: read`; `release` is the only job with `contents: write`, only on a `v*` tag with `HORUST_PUBLISH=true` and the owner repository; `packages` inherits read and uses a repository-specific PAT for ref updates; build/prepare/winget/verify/status do not write. The `verify` job uses the default `GITHUB_TOKEN` read-only to check public package repositories.
- Actions are pinned by commit SHA; AppImage tool/runtime are pinned/SHA-256 verified. The workflow has a per-ref build concurrency group, a 45-minute build timeout, and job-level `horust-publish` concurrency (release/packages/verify serialize publication) plus 10/20/30-minute timeouts. `persist-credentials: false` is set on the release/packages/verify checkouts.
- The `release` job now uses `release_flow.py prepare` (reuse/create draft, validate downloaded bytes), `publish` (publish, re-download the public release, validate bytes, check API digests), and a failure-only `cleanup` that deletes only a draft created by this run (never a published release). The release job verifies the tagged commit is an ancestor of `main`, has a 30-minute timeout, and runs in the `release` environment.
- The `packages` job rechecks metadata, signs APT with an ephemeral keyring, clones the previous `gh-pages` and passes `--seed` when a pool exists so the index includes all versions, refuses to overwrite a different digest for the same version, and publishes one non-forced ref update per target with retry/ref verification. A new `verify` job (always on tags, after release/packages) checks all three repositories; `status` always runs and reports all needs.
- `publish.py` rejects `.key`/`.pem`/`.asc` metadata entries, enforces non-forced ref updates, verifies the ref after PATCH, retries a rejected PATCH up to 3 times, and has a `verify` subcommand. `release.py` prunes/rejects stale WinGet versions. `apt_repo.py` supports a seed pool and refuses a same-version different digest. `package.py` writes LF sidecars. The workflow rejects CRLF sidecars.
- **Not live-tested:** the actual GitHub release creation/publish, package repository updates, APT signing/publishing, and the `verify` job against live repositories. `HORUST_PUBLISH` is unset; no tags/releases; repository/environment secret stores are empty. The release/packages jobs are configured and fixture-tested; the end-to-end publish path is **NOT TESTED**.

### 4.4 Brief claim vs evidence

| Brief claim | Evidence |
|---|---|
| 133 normal Rust tests | CI shows 133 on Linux/macOS and 132 on Windows (platform-gated); full local suite with Android is 135/135. |
| 2 ignored Android integration tests executed with `--include-ignored` | Executed locally with the fixture: 135/135, both Android tests pass. The workflow still does not pass `--include-ignored`; the tests remain ignored for CI because the fixtures/toolchain are not available there. |
| Distribution implementation passed cross-platform CI | Build/prepare passed on Linux/Windows/macOS arm64 in run 52973551384 and new run 53081962684 on 4a92930; publish jobs did not run. |
| All required jobs completed | Build/prepare completed; winget/release/packages/status are correctly skipped for a branch push or gated by `HORUST_PUBLISH`/tags; the new `verify` job is tag-only. |
| Release-script tests | 20/20 pass locally with Python 3.11, including the new flow/ref/APT/stale/verify fixtures. |

---

## 5. Package manager audit

| Package | Public repository / branch | Actual public content | Generated metadata | Publication status / gate |
|---|---|---|---|---|
| Homebrew | `KISHORADEAN/homebrew-tap`, `main` @ `abe768c1` | `README.md` only; no `Casks/horust.rb` | Cask `0.3.1`, DMG SHA-256, URL, `big_sur`, app + both binaries, ad-hoc caveat | **BLOCKED / OWNER ACTION** — path ready via `packages`; public Cask not committed/published; no token; no live `brew install` |
| Scoop | `KISHORADEAN/scoop-bucket`, `main` @ `e086ebd1` | `README.md` only; no `bucket/horust.json` | Scoop `0.3.1`, portable ZIP URL/hash, extract dir, both bins, shortcut | **BLOCKED / OWNER ACTION** — path ready; public manifest not committed/published; no token; CI local Scoop install/upgrade/uninstall passes |
| APT | `KISHORADEAN/horust-apt`, `main`/`gh-pages` @ `eb6a03ad` | `README.md` only; Pages 200 but serves only the placeholder README; no `dists/`, `pool/`, `Release`, `InRelease`, `Packages`, or signatures | APT metadata generated by `scripts/apt_repo.py`; production key/fingerprint not provisioned; `--seed` preserves the full pool | **BLOCKED / OWNER ACTION** — path/job ready; public metadata/signatures not published; no `HORUST_APT_SIGNING_KEY`/`HORUST_APT_FINGERPRINT`; CI local signed repo lifecycle passes; production trust not tested |
| WinGet | `microsoft/winget-pkgs` path `manifests/k/KISHORADEAN/Horust` | 404; no `KISHORADEAN.Horust` manifests found | 3 schema-valid manifests; `winget validate` passed in CI/build; app EXEs have no VERSION resource; upgrade uses a synthetic 0.0.0 installer | **NOT PUBLISHED / OWNER ACTION** — generated/validated, not submitted; no public index entry/install test; schema-only Windows metadata |

Details:

- **Homebrew:** the Cask uses the universal DMG and links both `horust` and `horust-mcp`; Homebrew handles install/upgrade/uninstall. The public tap has no Cask, so the documented `brew` commands are conditional. The scoped `brew trust --cask` instruction is included for Homebrew 6+.
- **Scoop:** the manifest uses the portable ZIP and extracts `Horust-0.3.1-windows-x64`, exposing both executables and a shortcut. User data is outside the Scoop installation, so upgrades/removals preserve it; the CI local Scoop test verifies install/upgrade/uninstall and profile preservation. The public bucket has no manifest, so the documented `scoop` commands are conditional.
- **APT:** the CI local APT repo is signed and apt-installable; the hardened workflow builds from the full previous pool via `--seed` when available, so old versions remain in the regenerated `Packages`/`InRelease`. The public repo/Pages are placeholders. The docs document keyring installation, `signed-by`, fingerprint verification, and `apt update/install/upgrade/remove`. The public APT site's meta description says “Signed Horust APT repository for amd64” even though only a README is served; that is misleading and must be corrected when the repository is populated. The APT seed/ref/stale fixes are code/fixtures; live APT publication is not tested.
- **WinGet:** the generated installer manifest uses Inno, user scope, silent/upgrade switches, the setup EXE URL/digest, and the product code; `winget validate` passes. The app executables do not embed a VERSION resource, and the upgrade test uses a synthetic 0.0.0 installer; the manifests are schema-valid but not a full behavioral submission. No PR/public index entry exists, so `winget install` is not currently available.
- **Upgrade/uninstall:** the generated manifests/configs and CI local tests cover the expected paths. Actual public package-manager behavior cannot be tested until the metadata is published; the audit did not publish.

---

## 6. Security review

### 6.1 Secrets and publication state

- No secret values were requested, displayed, or reproduced. `gh secret list`/environment secret lists are empty; `HORUST_PUBLISH` is unset; there are no tags/releases; `HORUST_APT_FINGERPRINT` is unset.
- The workflow references environment secrets `HORUST_APT_SIGNING_KEY` and `HORUST_REPOSITORY_TOKEN`; these are not provisioned. The `release` job uses the automatic `GITHUB_TOKEN`; the `packages` job uses a repository-specific PAT. The new `verify` job uses the default read-only token.
- The public package repos are README-only placeholders; the APT Pages site is a placeholder. No release/tag/package metadata has been published.
- No fake credentials or placeholder signing keys were created. The APT fixture uses test-only stubs and no production key.

### 6.2 Required credentials (exact names/purposes)

| Credential | Location | Purpose / required scope |
|---|---|---|
| `HORUST_REPOSITORY_TOKEN` | `tap`, `scoop`, `apt` environments (separate tokens) | Fine-grained PAT with contents:write on the target repository and contents:read on `KISHORADEAN/Horust` releases; no broad classic PAT; separate per target |
| `HORUST_APT_SIGNING_KEY` | `apt` environment | ASCII-armored private **signing subkey** export usable unattended (no passphrase); primary private key offline |
| `HORUST_APT_FINGERPRINT` | `apt` environment variable | Full uppercase primary key fingerprint, published independently through a trusted channel; not a secret |
| `HORUST_PUBLISH` | Repository variable | Set to `true` only after credentials/repository verification; currently unset |

The `release` job uses the automatic `GITHUB_TOKEN` for the draft/publish; the `packages` job uses the environment-specific `HORUST_REPOSITORY_TOKEN`. The audit did not provision any of these.

### 6.3 Least privilege and protections observed

- GITHUB_TOKEN read-only except the release job's `contents: write`; package updates use a scoped PAT; build/prepare/winget/verify/status no write. The `verify` job uses the default read-only token.
- Actions pinned by commit SHA; AppImage tool/runtime SHA-256 verified; no third-party unpinned actions in the audited workflow.
- Secrets handled in memory/temp keyrings; `APT_KEY` is unset after import; metadata publication rejects `.key`/`.pem`/`.asc` entries; APT full-pool seed preserves old packages; one non-forced ref update per target with ref verification/retry; stale WinGet versions are pruned/rejected; LF sidecars and a CRLF guard; the release flow cleans only a draft it created and never deletes a published release.
- Publishing guards: tag/version match, `HORUST_PUBLISH`, repository match, tag ancestor of `main`, draft reuse/create with downloaded-byte validation, post-publish re-download/byte validation, package verify job, fixture tests for draft/mismatch, ref retry/verification, stale metadata, and APT seed/full index.
- Environments `release`/`tap`/`scoop`/`apt` require one reviewer (`KISHORADEAN`), allow only `v*` tags, and have tag-only deployment policies. `prevent_self_review` is false and `can_admins_bypass` is true; there are no branch/tag protection rulesets. The workflow cannot enforce `prevent_self_review`/branch protection; those are owner/repo settings.

### 6.4 Findings / limitations

1. **No branch/tag protection rulesets**; `main` is not protected, and no tag ruleset was found. The workflow/environment require a `v*` tag and an ancestor-of-`main` check, but enabling branch/tag protection/rulesets is an owner action.
2. **`prevent_self_review: false`** and admins can bypass; the owner can self-approve. If independent approval is required, add a second reviewer or enable prevention. The owner must still give explicit approval before publication.
3. **Single approval gate before the draft:** the environment approval covers the job that creates and publishes the draft; there is no separate reviewer-visible draft/publish gate. The runbook's “review/edit the draft notes” is not achievable through this workflow. A separate publish job/manual dispatch after draft review would be needed; the current flow is idempotent but not a two-person draft review.
4. **Draft cleanup/rerun:** the new flow reuses a valid draft, creates/cleans only its own draft, and never modifies an invalid pre-existing draft or published release. A job cancellation before the cleanup step can leave a draft; manual cleanup may be needed. The post-publish re-download/byte validation and `publish.py check` are in place; a failure after publication leaves a public release (no destructive rollback), and the `verify` job/rerun is the recovery path.
5. **Independent package repositories:** GitHub cannot update tap/scoop/apt atomically. The new `verify` job checks all three after the matrix; if one fails, rerun that target and re-run verify. The APT seed preserves old packages; no automatic deletion/overwrite. Partial publication is detected/recoverable, not atomic.
6. **Production APT trust not tested:** the CI uses an ephemeral local key; the production key/fingerprint/repository metadata are not provisioned. The public site's meta description is misleading until populated. The APT seed/index fix is fixture-tested, not live-published.
7. **Publish path not live-tested:** no tag/release/`HORUST_PUBLISH`; the actual release/package jobs did not execute. Fixture tests/code review are not a substitute for an owner-approved live run, including the new `verify` job against live repositories.
8. **No secrets exposed** in this audit; the `gh` token was present only in the environment and was not included in this report or any file.

---

## 7. Platform compatibility and signing

### 7.1 Tested / not tested

| Platform | Architecture | Evidence | Notes |
|---|---|---|---|
| Ubuntu 24.04 | amd64 | CI Linux: DEB/AppImage/tar/MCP lifecycle, signed APT local repo, data preservation, `ldd`, `--version`, MCP smoke | GUI window/display not exercised (headless); other distros not tested |
| Windows 11/2025 | x64 | CI Windows: installer/reinstall/uninstall, Scoop install/upgrade/uninstall, WinGet validate, portable/MCP smoke | GUI window not exercised; only windows-2025 runner; unsigned/SmartScreen; app EXEs no VERSION resource; synthetic 0.0.0 upgrade |
| macOS 15 | arm64 | CI macOS: DMG/ZIP/MCP arm64 smoke; local mount/extract/signature/spctl | GUI window not exercised; notarization not done; arm64 slice minos 11.0 |
| macOS | x86_64 | Architecture inspection: universal slices present | **Runtime NOT TESTED**; no Intel Mac/VM or Rosetta; x86_64 slice minos 10.12; README says not verified |
| Windows/Linux ARM64 | — | Not built/not tested | Not claimed |
| Intel Mac runtime | x86_64 | Architecture only | **NOT TESTED**; outstanding test or documented limitation |

### 7.2 macOS bundle/dependencies

- Universal app: `lipo` reports `x86_64 arm64` for both `horust` and `horust-mcp`; the arm64 slice `LC_BUILD_VERSION` minos is 11.0, the x86_64 slice is 10.12, SDK 15.5. The bundle `Info.plist` says `LSMinimumSystemVersion=11.0`, so the documented bundle minimum is 11.0; the Intel slice's lower deployment target is a per-slice detail, not a uniform 10.12 claim for the bundle.
- Bundle: `Contents/MacOS/horust`, `Contents/MacOS/horust-mcp`, `Contents/Resources/Horust.icns`, `Info.plist`, `_CodeSignature/CodeResources`; no bundled frameworks directory.
- Load commands link system frameworks; no separate `libsqlite3.dylib` dependency appears; the arm64/Linux MCP/library smoke exercises SQLite through `list_library`; Intel runtime is not tested.
- DMG mounts with `Applications` symlink + `Horust.app`; ZIP extracts the app + docs; ad-hoc signature valid; `spctl` rejects (not notarized); no notarization/stapling.
- Intel: architecture slice present; no Intel execution; Rosetta is not installed (`arch -x86_64 /usr/bin/true` failed). The safest additional test is an Intel Mac/VM; Rosetta is supplemental, not equivalent. Documented as outstanding/limitation.

### 7.3 Windows

- Inno Setup per-user installer (`PrivilegesRequired=lowest`, `{localappdata}\Programs\Horust`), x64 allowed, optional desktop shortcut, required PATH integration, `ChangesEnvironment=yes`, uninstaller removes the PATH entry with a guard; no `SignTool`/Authenticode.
- Setup EXE is a PE32 Inno launcher; payload/portable/MCP binaries are PE32+ x64. The portable ZIP contains both executables + docs. The app EXEs do not embed a VERSION resource; the upgrade test uses a synthetic 0.0.0 installer, so the generated WinGet installer metadata is schema-valid but not a full behavioral upgrade test.
- CI install/reinstall/uninstall passed; single PATH entry; profile preserved; uninstall leaves nothing and does not remove user data. Scoop local install/upgrade/uninstall passed. WinGet validate passed. The installer is unsigned; SmartScreen may warn; no Authenticode claim.
- No ARM64 Windows build; no Windows on-arm/other runner tested.

### 7.4 Linux

- DEB: amd64, 0.3.1, `Depends: libgl1, libxkbcommon0, libx11-6, libwayland-client0, xdg-desktop-portal, libgcc-s1, libc6 (>= 2.39)`, both binaries, desktop/icon/docs; CI signed APT install/upgrade/downgrade/remove with data preservation. The hardened APT seed/fixture preserves old versions in the regenerated index; live publication is not tested.
- AppImage: CI run/smoke; executable bit; workflow pins/verifies appimagetool/runtime.
- Portable tar.gz: ELF x64, extracted/run/smoke; `ldd` clean on the CI Ubuntu runner.
- No RPM/Flatpak; no other distros/glibc versions tested; AppImage host graphics/desktop services assumptions documented.

### 7.5 Signing status

| Platform | Current | Required for public trust | Status |
|---|---|---|---|
| macOS | ad-hoc; not notarized | Developer ID Application, hardened runtime, secure timestamp, notarization/stapling; verify slices/bundle/DMG | NOT DONE; documented; `spctl` rejects |
| Windows | unsigned; no Authenticode | Sign both executables and installer with Authenticode + timestamp; verify before hashing | NOT DONE; documented; SmartScreen |
| Linux | SHA-256 sidecars; APT repository GPG (path/code) | Release checksums + APT repo/InRelease signatures; key trust instructions | Checksums PASS; production APT signing/keys NOT PROVISIONED; CI local signature test passes |

Do not claim unsigned binaries are signed, ad-hoc macOS is notarized, Intel execution is verified, or the app EXEs carry VERSION resources.

---

## 8. Hardening changes (this task)

| File | Change | Verification |
|---|---|---|
| `scripts/release_flow.py` (new) | Idempotent prepare/publish/cleanup: reuse valid draft, verify/publish published release, re-download/validate public bytes, clean only a draft this run created, never modify invalid pre-existing drafts/published releases | 10 flow tests; `actionlint`; CLI help |
| `scripts/publish.py` | Ref verification after every non-forced PATCH; bounded retry (3) on rejected PATCH; `verify` subcommand for tap/scoop/apt (metadata/content/index/digest checks) | retry/verify tests; single non-forced update test; APT seed test |
| `scripts/release.py` | Prune stale WinGet version directories on generate; validate rejects stale version directories | 2 stale tests; metadata regeneration identical |
| `scripts/apt_repo.py` | `--seed` full-pool rebuild; refuse same-version different digest; old pool preserved; index regenerated from all debs | APT seed fixture asserts old+new in `Packages` and `InRelease` |
| `scripts/package.py` | LF sidecars (`newline="\n"`) | Sidecars normalized locally; 11/11; workflow CRLF guard |
| `.github/workflows/desktop.yml` | CRLF guard; `release_flow` prepare/publish/cleanup; post-publish re-download/validate; APT `--seed`/previous `gh-pages`; `verify` job; job timeouts/concurrency; `persist-credentials: false`; `status` always; GNUPGHOME assignment fix | `actionlint`; Python compile; 20/20 script tests; build/prepare success in runs 52973551384 and 53081962684 (4a92930); publish/verify live NOT TESTED |
| `scripts/test_release.py` | 20 tests covering the above | 20/20 pass with Python 3.11 |

**Recovery strategy:** rerun the failed package target; the `verify` job re-checks all three; the APT seed preserves old packages; the release flow never deletes a published release and only cleans a draft it created. There is no automatic destructive rollback. A cancelled job before the cleanup step can leave a draft; manual cleanup is the documented fallback.

---

## 9. Remaining blockers and exact owner actions

The audit/hardening did not perform these actions. They are owner-approved release/publishing steps.

1. **Merge the feature branch to `main` through the owner's normal review/merge process.** The branch is clean and ahead of `main` @ `8bdc8a9`; the release job requires the tagged commit to be an ancestor of `main`. The hardening commit `4a92930` is the code/pipeline commit; the report/docs cleanup commit is the final branch head (SHA in the handoff); the audit did not merge or modify `main`.
2. **CI:** New CI run `53081962684` on hardening commit `4a92930` passed build/prepare (builds, prepare, status); release/packages/verify were skipped (verify is tag-only). The publish jobs remain skipped until a tag; no further code CI is required. If the owner makes further changes, rerun CI and confirm the CRLF guard and 11/11 sidecars.
3. **Provision environment credentials/variables:**
   - `HORUST_REPOSITORY_TOKEN` in `tap`, `scoop`, `apt` environments (separate fine-grained PATs; contents:write on each target repo, contents:read on Horust releases).
   - `HORUST_APT_SIGNING_KEY` in the `apt` environment (unattended signing subkey; primary key offline).
   - `HORUST_APT_FINGERPRINT` in the `apt` environment (full uppercase primary key fingerprint; publish independently).
   - `HORUST_PUBLISH` repository variable = `true` only after the above and after reviewing the release configuration. Keep it unset until then.
   - Ensure the `release`/`tap`/`scoop`/`apt` environments still require reviewer approval and allow only `v*` tags. Consider a second reviewer/enabling `prevent_self_review`; add branch/tag protection/rulesets if required.
4. **Create and push the annotated `v0.3.1` tag on the approved commit** (after merging to `main`), e.g. `git tag -a v0.3.1 <commit> -m "Horust 0.3.1"` and `git push origin v0.3.1`. The audit did not create/push a tag. The tag must match `Cargo.toml` 0.3.1; the workflow verifies the ancestor relationship.
5. **Trigger/review the live release:** pushing the `v0.3.1` tag runs build/prepare/winget; with `HORUST_PUBLISH=true` and the `release` environment, the workflow reuses/creates the draft, validates downloaded bytes, publishes, re-downloads/validates public bytes, and the separate `verify` job checks all repositories after `packages`. The owner must approve the `release` environment and review/edit the draft notes. The audit did not publish.
6. **Publish package metadata:** the `packages` job (tap/scoop/apt) publishes after the release; each environment requires approval. The owner must approve each target and verify:
   - `homebrew-tap` has `Casks/horust.rb`; `scoop-bucket` has `bucket/horust.json`; `horust-apt` has `dists/`, `pool/`, `Release`, `InRelease`, `Release.gpg`, `Horust.gpg`, the signed DEB, and the full index.
   - Install/upgrade/uninstall from the public repositories; verify the APT fingerprint independently; verify Scoop profile preservation and Homebrew Cask install/upgrade/uninstall.
   - If a target fails, rerun only that job and re-run the `verify` job; do not assume atomicity. The APT seed preserves old versions; no automatic deletion/overwrite.
7. **WinGet:** create a PR to `microsoft/winget-pkgs` with the three manifests for 0.3.1, test the silent installer/uninstaller/product code (and, if possible, a real upgrade with a versioned installer), and wait for acceptance. Only then should users run `winget install --id KISHORADEAN.Horust --exact`. The audit did not submit.
8. **Signing/notarization (owner decision):**
   - macOS: Developer ID Application certificate, hardened runtime, notarization/stapling, or explicitly accept ad-hoc/Gatekeeper workarounds. Re-run `codesign`/`spctl`, update the Cask caveat/README, and re-run `release.py`/CI.
   - Windows: Authenticode certificate/timestamp, sign both executables and the installer, verify before hashing, update the README/iss, and re-run CI. Or explicitly accept unsigned/SmartScreen.
   - The audit did not sign or claim signatures.
9. **Intel Mac runtime:** test the x86_64 desktop/MCP on an Intel Mac or suitable VM (GUI/library/SQLite/MCP), or explicitly accept the limitation and label the build appropriately. Rosetta is supplemental, not a substitute. The audit did not test Intel execution.
10. **APT Pages metadata/publication:** correct the APT Pages meta description/placeholder when the repository is populated; verify the public `Packages`/`InRelease`/signatures and the full old+new index; provision the production key/fingerprint; do not publish production metadata from the audit.
11. **Documentation/publication cleanup:** review/merge the doc corrections and the two reports; update the APT Pages meta when publishing; review/edit the GitHub Release draft notes; include the CLI distribution report if desired. Clean up any failed draft/release on retry (manual if the job was cancelled). Do not enable `HORUST_PUBLISH` until steps 2–6 are ready.
12. **Optional hardening:** enable branch/tag protection/rulesets, consider a second reviewer/`prevent_self_review`, and consider a separate draft-review/publish job if two-person review is required. The current flow is idempotent and has a verify/rerun recovery path, but no automatic destructive rollback.

---

## 10. Release checklist

| Gate | Requirement | Status | Evidence / note |
|---|---|---|---|
| Source | Approved code and clean branch | **READY FOR HUMAN-REVIEWED PR** | Clean branch; audited source `0f583d0`; docs/hardening commits; 21-file source diff + hardening; owner must merge/review; `main` untouched |
| CI | Required checks pass | **PASS (build/prepare); live publish NOT TESTED** | Build/prepare success in run 52973551384 and new run 53081962684 on 4a92930; 135/135 full Rust suite incl. Android; 20/20 script tests; 11/11 assets/sidecars locally; fmt/clippy in CI; publish/verify live NOT TESTED |
| macOS | DMG and ZIP validated | **PASS** | Mount/extract, universal slices, bundle/metadata, signatures, CI smoke; per-slice minos 11.0/10.12; notarization NOT DONE; Intel execution NOT TESTED |
| Windows | EXE and ZIP validated | **PASS** | Installer/reinstall/uninstall, Scoop, WinGet validate, portable/MCP smoke; app EXEs no VERSION resource; synthetic 0.0.0 upgrade; unsigned/SmartScreen documented |
| Linux | DEB, AppImage and TAR.GZ validated | **PASS** | Signed APT local lifecycle/upgrade/downgrade/remove/data, AppImage/tar/MCP smoke; APT seed fixture; public APT repo empty |
| MCP CLI | All expected builds validated | **PASS (archives/checksums); partial execution** | 4/4 contents/architectures/checksums; arm64 native, Windows/Linux CI, macOS x86_64 static only |
| Checksums | All checksums match | **PASS (local and hardened CI); pre-fix artifact had CRLF sidecars** | 11/11 assets via `SHA256SUMS.txt`; 11/11 sidecars after local normalization and hardened build/prepare run 53081962684; old pre-fix artifact 8/11 until rebuild; publish/verify live NOT TESTED |
| Homebrew | Production publishing path ready | **BLOCKED** | Public tap placeholder; no Cask committed; no token; path/job ready; owner must publish/verify |
| Scoop | Production publishing path ready | **BLOCKED** | Public bucket placeholder; no manifest committed; no token; path/job ready; owner must publish/verify |
| APT | Production signing and publishing ready | **BLOCKED** | Public repo/Pages placeholder; no key/fingerprint/metadata; APT seed fixture passes; CI local signature test passes; owner must provision/sign/publish/verify |
| Security | No secrets exposed; hardening implemented | **PASS with findings** | No secret values/empty stores; no tags/releases/`HORUST_PUBLISH`; new flow/ref/APT/stale/LF fixes; no branch/tag protection; `prevent_self_review` false; single approval gate; no live publish |
| Documentation | Installation guide complete | **PASS after fixes** | README/docs corrected; reports updated; CLI report; APT Pages placeholder documented; absolute paths removed |
| Signing | Platform limitations documented | **PASS for documentation; signing NOT DONE** | Ad-hoc/unsigned/notarization/Authenticode gaps documented; actual signatures not performed; app EXEs no VERSION resource |

---

## 11. Final recommendation and report path

**Final recommendation: READY FOR A HUMAN-REVIEWED PR; NOT READY FOR PUBLICATION.** The distribution implementation and hardening are sound: 20/20 release-script tests, 135/135 full Rust tests including Android, 11/11 assets/sidecars locally, identical regenerated metadata, passing `actionlint`, and a clean branch. The core GitHub artifacts are ready for owner approval. Complete public distribution is blocked on the public repository/credential/signing/publish-path items above, plus the live `verify`/publish run after the owner provisions credentials and merges/tags.

- Audited source: `0f583d054737c7cb3d9e405fbf2737b1bd22fbcb`; 11/11 checksums; CI build/prepare success in runs `52973551384` and new `53081962684` on hardening commit `4a92930`; generated metadata identical to `verified-release`.
- Hardening: commit `4a92930` adds the pipeline changes and this report; the report/docs cleanup commit is the final branch head (SHA recorded in the handoff). New CI run `53081962684` passed build/prepare; publish/verify live NOT TESTED.
- Complete distribution: blocked on the public repository/credential/signing/publish-path/live-verify items above.

**Reports:**

- `RELEASE_READINESS_REPORT.md` (this file)
- `CLI_DISTRIBUTION_REPORT.md`

Both are in the distribution worktree on `feat/complete-distribution`, added in local commits (docs commits `68b3884`/`10ef155`, hardening commit after). The audited source remains `0f583d0` (7 commits ahead of `main`); the docs/reports/hardening are additional commits and are not part of the audited source. The branch was not merged to `main`; no tags/releases/`HORUST_PUBLISH`/production metadata were created or pushed.

**Bottom line:** the distribution implementation is sound, the hardening is implemented and fixture-tested, and the branch is ready for a human-reviewed PR. It is not a complete public distribution: the owner must merge/review, enable the repository protections/credentials, run the new CI, create/tag, approve the live release/package run, and complete the signing/Intel/WinGet/APT Pages decisions documented above.

---

## 12. Final completion pass (v0.3.1 documentation and APT hardening)

This section supersedes the pre-merge status in sections 1–11. The distribution implementation was merged through PR #5 at merge commit `b6325ee` (`ce8257f` feature head). The completion pass adds the v0.3.1 README/docs/release notes, GitHub templates/SECURITY, APT signature/fingerprint/missing/extra/modified/secret/full-tree regression tests, clearer signature-error handling, the Windows uninstaller PATH cleanup/marker validation, and the automation test timeout. Content/docs head: `f74a8da2087856d8ae8623fa01198d53c4b256ce`; report-only corrections followed in `24312f2` (status/CI evidence), `0ef9b41` (verify gating), and this release-status correction; the final main HEAD is the commit containing this correction.

### Classification

| Item | Status | Evidence / note |
| --- | --- | --- |
| Main/merged state | COMPLETE | `main` @ `b6325ee` includes PR #5 (feature head `ce8257f`); local main fast-forwarded; no force-push/history rewrite. New docs/APT commits follow and are pushed normally. |
| README | COMPLETE (content); preview outstanding | 18 required sections (branding/logo, intro, features, platforms, screenshots/preview, installation, quick start, local library, OPDS, Suwayomi, MCP, MCP automation, build, development setup, troubleshooting, contributing, license, acknowledgements); CI/license/platform/status badges; explicit no-screenshot note; no real preview images exist and none were fabricated; no invented features/downloads/compatibility claims. |
| Documentation | COMPLETE | `docs/INSTALLATION.md`, `BUILDING.md`, `CONFIGURATION.md`, `TROUBLESHOOTING.md`, `CONTRIBUTING.md`, `RELEASE.md` plus existing `DISTRIBUTION.md`, `MCP.md`, `KINDLE.md`, `VERIFICATION.md`; real commands/status labels. |
| Release notes | PREPARED | `RELEASE_NOTES_v0.3.1.md` built from merged history/areas, asset names, installation/upgrade, limitations, verification evidence, owner actions; explicitly not published, no fabricated checksums/URLs. |
| Distribution artifacts | TESTED | 11/11 assets, 11 sidecars, `SHA256SUMS.txt`, `build-info.json` from the CI `verified-release` artifact; `release.py check/validate` and `check_package.py` pass; exact set/no extras. |
| Python tests | TESTED | 39/39 pass, including APT symlink/missing/extra/modified, invalid signature, wrong fingerprint, missing manifest/release metadata, secret files, full-tree mismatch, build-info mismatch, and publish allowlists. |
| Rust tests | TESTED | All test binaries pass; 133/133 normal (132 Windows), 135/135 with Android fixtures; fixture-gated ignored tests documented. |
| Formatting/lint/compile | TESTED | `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, py_compile, actionlint clean. |
| CI | TESTED/PASS | Final run `53133317695` green on `f74a8da` (build/prepare/status); tag-gated release/packages/verify/winget skipped (not a tag/`HORUST_PUBLISH`). Earlier green runs: `53123685499`, `53122611374`, `53115597805`. The Windows uninstall/PATH regression and automation timeout fixes are included; the report-only commit will run CI again (docs-only). |
| APT security | PREPARED/TESTED (fixtures) | Signed manifest/signature/fingerprint, symlink/non-regular rejection, allowlist, full tree equality, DEB blob equality, InRelease/Release.gpg/Release verification, missing/extra/modified/secret cases. Live publish/verify NOT RUN; first publish needs a bootstrapped signed manifest and key/fingerprint/token. |
| Homebrew | PREPARED/BLOCKED | Tap is README-only; Cask generation/validation ready; no publication/token/verified Cask. |
| Scoop | PREPARED/BLOCKED | Bucket is README-only; manifest generation/validation ready; no publication/token/verified manifest. |
| APT | PREPARED/BLOCKED | Signed manifest/signature code and regression tests; live repo is README-only; no key/fingerprint/token/publication/live verify. Bootstrap required before first publish. |
| WinGet | PREPARED/TESTED validation | Three manifests per version validate in Windows CI; not submitted/accepted. |
| Signing | DOCUMENTED/NOT DONE | macOS ad hoc, Windows unsigned; no production signing/notarization/Authenticode; no claims. |
| Notarization | BLOCKED/NOT DONE | Developer ID/notarization/stapling preparation documented; not performed. |
| Intel runtime | NOT TESTED/BLOCKED | Universal x86_64 slice included; runtime verification not performed. |
| Workflow hardening | TESTED/PASS | Release gate: tag + `HORUST_PUBLISH=true` + repo; main merge does not publish; build-info commit/tag; exact assets; allowlists/full tree; APT signatures/fingerprint; least privilege/timeouts/concurrency; retry/fast-forward/verify. Live publish NOT TESTED. |
| GitHub repository quality | COMPLETE (files) | Issue forms, PR template, SECURITY.md added; description/topics/settings may still need owner update (not claimed). |
| Release readiness | PREPARED / READY WITH DOCUMENTED LIMITATIONS | Safe code/docs/artifact/test preparation is complete; public release publication is blocked on owner approval/credentials/signing/live verification. |
| Remaining blockers | BLOCKED | APT bootstrap/fingerprint/token; `HORUST_PUBLISH`/tag/release; signing/notarization/Authenticode; WinGet submission; Intel runtime; live verify; screenshots/metadata; no force-push. Final CI is green on `f74a8da`; the report-only commit runs CI again (docs-only). |

### Exact owner actions before public release

1. Bootstrap the APT signed pool manifest; provision `HORUST_APT_SIGNING_KEY`, `HORUST_APT_FINGERPRINT`, and a dedicated repository token; run live APT publish/verify.
2. Set `HORUST_PUBLISH=true`, create/push `v0.3.1` on the approved main commit, approve the `release`/`tap`/`scoop`/`apt` environments, and publish in the documented order; verify release/assets/repositories.
3. Complete macOS notarization/stapling, Windows Authenticode/timestamp, Intel runtime testing, and WinGet submission/index acceptance if required for the announcement.
4. Add screenshots, update repository description/topics/live URLs, and review the draft release notes; record final results in this report.
5. Do not perform prohibited publication/signing/credential steps without explicit approval. No tag/release/`HORUST_PUBLISH`/public metadata/production signing has been performed.

**Final verdict: READY WITH DOCUMENTED LIMITATIONS.** Code, documentation, artifact/test preparation, and hardening are complete; public release approval/publication remains an owner gate with the blockers above.

## 13. Final pre-merge audit and updates (head 6b21dd3)

This is a historical pre-merge section; the current count is 39/39 in section 12. It retains the 20/20/33/33 counts from that point for audit traceability. The security/fix commit is `6b21dd394a310e8ae0c11eb30a245c8572729ed9` on `feat/complete-distribution`; a documentation-only commit follows. CI run `53122611374` is green on `6b21dd3` (build macos/linux/windows, prepare, status; release/packages/verify skipped, tag-gated). `python3.11 scripts/test_release.py` is **33/33** (historical; current 39/39); actionlint, py_compile, cargo fmt/clippy are clean; `cargo test --locked` is 133/133 normal (132 Windows) with one parallel-suite flake in `approval_required_mode_gates_every_writing_workflow_action_from_other_modes` that passed in isolation and on a full rerun (unrelated to the Python/workflow changes); 135/135 only with the Android fixtures.

### APT pool poisoning and signatures
- `scripts/apt_repo.py` now writes `pool-manifest.sha256` and detached `pool-manifest.sha256.asc` covering every pool file (old + new), signs them with the same key as `InRelease`/`Release`, and verifies the manifest after signing.
- Before copying a seed, the build verifies the seed manifest signature with `gpgv` and the expected fingerprint (`gpg --show-keys`), then verifies every manifest entry; missing, extra, or changed pool files are rejected. A seed without a signed manifest is refused. The first live publish requires a one-time bootstrap: review the seed pool, then create/sign/commit `pool-manifest.sha256`/`.asc` with the APT key (or publish a controlled initial snapshot). The build will not silently trust an unsigned pool.
- `scripts/publish.py` now has an explicit per-target publish allowlist (tap/scoop exactly one file; APT only `dists/`, `pool/`, and fixed root files, and requires the manifest/signature), rejects symlinks, and `verify_target` compares the full remote tree to the local metadata tree. APT verification also checks the pool `.deb` blob equals the release asset, verifies the manifest signature/entries, and verifies `InRelease`/`Release.gpg`/`Release` signatures with the expected fingerprint; `APT_FINGERPRINT` is required.

### Release integrity and GitHub Actions
- `prepare` writes `build-info.json` (commit/tag) into the `verified-release` artifact; the `release` job verifies it against the checked-out tag commit before `prepare`/`publish`. This binds the published bytes to the tagged commit (still not cryptographic provenance/attestation; add `actions/attest-build-provenance` or a signed build manifest if that is required).
- `check_release`/`verify_release` use the tag endpoint and require the exact asset set (11 assets + 11 sidecars + `SHA256SUMS.txt`, no extras/missing); `verify_all` calls `verify_release`.
- Workflow hardening: `persist-credentials: false` on build/prepare; `APT_FINGERPRINT` on verify; job timeouts; `contents: read` at workflow level with job-level write only for release/packages; environment-scoped tokens; no `pull_request_target`; tags constrained; APT key via stdin/temp `GNUPGHOME` and unset.

### Remaining blockers / owner actions
1. Bootstrap a signed APT manifest before the first live APT publish (or approve a controlled initial snapshot); the build refuses an unsigned/missing manifest.
2. Provision `HORUST_APT_FINGERPRINT` and the APT public key/manifest; run the live `verify` job against the real repos. Live publish/verify remains NOT TESTED.
3. Add cryptographic build provenance/attestation if the tagged-commit binding via `build-info.json` is not sufficient.
4. Live `HORUST_PUBLISH`, tags, releases, and public package metadata remain disabled; public repos are README-only placeholders. No secrets were provisioned or exposed.
5. History-only commit hygiene (bundling/merge message/net-zero hunks) remains un-rewritten; no force-push was used. The net diff vs `main` is distribution-scoped and clean.