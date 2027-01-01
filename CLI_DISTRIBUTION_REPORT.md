# CLI Distribution Report — Horust 0.3.1

**Scope:** standalone `horust-mcp` CLI distributions for Horust 0.3.1.
**Audited source:** `feat/complete-distribution` @ `0f583d054737c7cb3d9e405fbf2737b1bd22fbcb`.
**Reference assets:** `release-assets/` in the audited worktree; identical to the `verified-release` artifact from CI run `52973551384`.
**Status:** 4/4 archives have expected contents, architectures and checksums; 3/4 have native or CI execution evidence; the macOS x86_64 build is static-architecture-only because no Intel Mac/VM or Rosetta is available. This report does not claim Intel runtime compatibility.

## 1. Expected builds and verification

| Build | Archive | Size (bytes) | SHA-256 | Contents | Architecture check | Execution evidence | Status |
|---|---|---|---:|---|---|---|---|
| macOS arm64 | `horust-mcp-macos-arm64.zip` | 1,520,569 | `fe8ebf43ee9073e451340d98925e27e08ba04bfc779f653c0fff6b9c03082cd7` | `horust-mcp` (3,162,976), `LICENSE`, `MCP.md`, `NOTICE` | Mach-O arm64 | Native run on this Apple Silicon host: `--version`, `--help`, JSON-RPC initialize/`tools/list`/`tools/call list_library`; CI `check_package.py` smoke | PASS (native + CI) |
| macOS x86_64 | `horust-mcp-macos-x86_64.zip` | 1,657,673 | `4bfb7dd32a5819e831cd479baeeeef488344f26c0aa740dd728b384470595b2b` | `horust-mcp` (3,369,696), `LICENSE`, `MCP.md`, `NOTICE` | Mach-O x86_64 | Static archive/architecture/contents only; not executed (`arch -x86_64 /usr/bin/true` failed; Rosetta not installed, no Intel Mac/VM) | ARCHIVE PASS; EXECUTION NOT TESTED |
| Windows x64 | `horust-mcp-windows-x64.zip` | 1,721,686 | `e275de98bb47b81756e1b505f63f3e1e54523b40e6b366742a6acc4ccf5e2166` | `horust-mcp.exe` (3,511,808), `LICENSE`, `MCP.md`, `NOTICE` | PE32+ x86-64 | CI Windows `check_package.py` MCP smoke; Windows installer/Scoop tests use the desktop/MCP binaries | PASS (CI) |
| Linux x64 | `horust-mcp-linux-x64.tar.gz` | 1,897,995 | `e0bb344149e82d6e208568c742264c9888b3ec602b3a08ed9add50a34c0e45b1` | `horust-mcp` (3,934,976, mode `0755`), `LICENSE`, `MCP.md`, `NOTICE` | ELF 64-bit x86-64 | CI Linux `check_package.py` MCP smoke; extracted binary executable | PASS (CI) |

All four archives contain no desktop GUI binary and no GUI-only assets. The MCP server is the only executable in each archive, plus its license/notice documentation. The archives are independent of the desktop app and do not require the GUI.

## 2. Standalone behavior

The local native arm64 run used an isolated `HORUST_HOME` and the JSON-RPC methods:

- `initialize` — protocol initialization accepted.
- `notifications/initialized` — accepted.
- `tools/list` — 30 tools in the default controlled-write mode.
- `tools/call` `list_library` with empty arguments — returned an empty series list in the isolated home; no error.

The CI package checker additionally exercises the other permission modes: default 30 tools, `--read-only` 13 tools, and `--approval-required` 30 tools, with the same `list_library` smoke. The tool counts and the `list_library` call are the verified smoke surface; this audit did not exercise every one of the 30 tools individually.

The standalone MCP does not open a network port, launch the desktop GUI, or require a desktop session for the stdio transport. Its archives contain only the MCP binary and documentation.

## 3. Checksums and duplicates

All four MCP archives are listed in `release-assets/SHA256SUMS.txt` and have matching `.sha256` sidecars. `sha256sum -c SHA256SUMS.txt` reports all 11 release assets OK (including these four). There are no duplicate filenames, no missing MCP checksums, and no checksum for a different build under the MCP name. Every archive and embedded binary reports version `0.3.1` (the archives are named for 0.3.1; the binaries are the 0.3.1 release build).

## 4. What is not claimed

- **Intel execution is not claimed.** The macOS x86_64 build has an x86_64 slice, but no Intel Mac, Intel VM, or working Rosetta was available. Architecture inspection is not runtime evidence.
- **No ARM64 Windows/Linux builds are claimed.** The expected MCP set is macOS arm64, macOS x86_64, Windows x64, and Linux x64 only.
- **Windows/Linux execution evidence is CI evidence**, not execution on this Apple Silicon host. The CI runner performed the native MCP smoke.
- **The audit did not exercise every MCP tool.** The verified smoke is tool-count initialization and `list_library`; individual tool implementations were not all invoked.
- **The standalone MCP is not a GUI replacement.** It is a stdio server for automation/integration; it does not provide the desktop reader UI.

## 5. Reproduction

From the release directory:

```sh
sha256sum -c SHA256SUMS.txt
MCP_DIR="$(mktemp -d)"
unzip -q horust-mcp-macos-arm64.zip -d "$MCP_DIR"
HORUST_HOME="$(mktemp -d)" "$MCP_DIR/horust-mcp-macos-arm64/horust-mcp" --version
HORUST_HOME="$(mktemp -d)" "$MCP_DIR/horust-mcp-macos-arm64/horust-mcp" --help
```

For the JSON-RPC smoke, pipe `initialize`, `notifications/initialized`, `tools/list`, and a `tools/call list_library` request to the binary with an isolated `HORUST_HOME`. The CI equivalent is `python3 scripts/check_package.py` on the native platform.

## 6. Conclusion

The standalone MCP distribution is complete for the four expected builds: contents, architectures, version, and checksums all match the release set. Native/CI execution is verified for arm64 macOS, Windows x64, and Linux x64; the macOS x86_64 build is verified structurally only. No Intel runtime or unsupported architecture is claimed.

---

## 7. Final audit addendum (security head 6b21dd3)

The standalone MCP archives themselves are unchanged by the pre-merge security work. The release-script hardening around them is now covered by 33/33 `scripts/test_release.py` tests, including:

- signed `pool-manifest.sha256`/`.asc` generation and verification in `scripts/apt_repo.py`, with seed manifest signature/entry checks and tamper/extra rejection;
- explicit publish allowlists and full remote/local tree equality in `scripts/publish.py`, plus APT pool `.deb` blob equality and `InRelease`/`Release.gpg`/`Release` signature/fingerprint verification;
- `build-info.json` commit/tag provenance checked against the tagged commit in the release workflow;
- workflow least-privilege/`persist-credentials: false`/timeouts and `APT_FINGERPRINT` on verify.

CI run `53122611374` is green on `6b21dd3` (build/prepare/status; tag-gated publish/verify skipped). Actionlint, py_compile, cargo fmt/clippy, and 33/33 script tests pass. The first live APT publish still requires bootstrapping a signed pool manifest, and live publish/verify remains NOT TESTED; see `RELEASE_READINESS_REPORT.md` section 12 for the exact remaining owner actions.