# Security Policy

## Supported versions

Security updates are applied to the current maintenance release and, where practical, the previous minor release. The project is preparing v0.3.1; no public release or package-manager publication has been completed yet.

## Reporting a vulnerability

Please report suspected vulnerabilities privately through GitHub's private vulnerability reporting / security advisory feature for this repository, or by contacting the maintainers through a channel you trust. Do not open a public issue or pull request with exploit details, proof-of-concept payloads, or sensitive data.

Include:

- Affected version/build/commit and platform/architecture.
- A description of the issue and its potential impact.
- Steps to reproduce or a minimal proof of concept, if available and safe to share.
- Suggested mitigation or remediation, if known.
- Whether you are willing to cooperate on disclosure.

Avoid including secrets, tokens, private library data, or full personal files. Redact logs and artifacts where possible.

## Response

Maintainers will acknowledge reports and assess severity/validity. We will coordinate a fix and a disclosure timeline with the reporter. Please give reporters a reasonable opportunity to disclose before a public advisory.

## Safe harbor

We will not pursue legal action against researchers who act in good faith, follow this policy, avoid privacy violations, data destruction, or service disruption, and limit testing to what is necessary to demonstrate the issue. Please coordinate with maintainers before testing systems you do not own or have permission to test.

## Scope

This policy covers the Horust desktop application, MCP server, distribution/release automation, and package metadata in this repository. Third-party dependencies, Suwayomi/Mihon/extension ecosystems, and hosted services have their own policies; report issues to those projects as appropriate.

No public release, signing, notarization, or package-manager publication has been performed; any production signing/notarization keys remain owner-controlled and are not committed.