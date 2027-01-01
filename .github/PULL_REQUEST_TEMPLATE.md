# Pull request

Thanks for contributing. Please keep the change focused and reviewable.

## Summary

<!-- What does this change, and why? Link the issue(s) if any. -->

Related issue: #

## Changes

- 
- 

## Type

- [ ] Bug fix
- [ ] Feature
- [ ] Documentation
- [ ] Tests / regression
- [ ] Packaging/release/CI
- [ ] Refactor (no behavior change)

## Testing

List the commands you ran and the results. Include platform/OS where relevant.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 scripts/test_release.py
# Platform-specific:
# bash scripts/linux_test.sh
# python scripts/windows_test.py
```

- [ ] Formatting/lint/tests pass locally.
- [ ] Added or updated regression tests for the fix/feature.
- [ ] Verified the relevant platform/package behavior (or explain why not).
- [ ] Did not commit secrets, signing keys, build artifacts, or generated real-release metadata.

## Security / release checklist

- [ ] No credentials, tokens, private keys, or personal data are included.
- [ ] No unexpected files, symlinks, or metadata were added to release/package paths.
- [ ] If this touches packaging/release automation, the exact asset set and checksum/signature behavior were checked.
- [ ] Documentation/status claims are accurate (no invented features, screenshots, downloads, or publication claims).

## Screenshots / demo

<!-- For UI changes, include before/after screenshots or a short description. Redact private data. -->

## Notes for reviewers

<!-- Design decisions, tradeoffs, migration/backward-compatibility notes, or remaining risks. -->