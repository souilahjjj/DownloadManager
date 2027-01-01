# Security Policy

## Supported versions
During initial development, only the latest source on the default branch is maintained. Supported release versions will be listed here once stable releases exist.

## Reporting
Do not publish exploitable details in a public issue. Report suspected vulnerabilities privately through GitHub Security Advisories for this repository. Include affected commit/version, impact, reproduction steps, and mitigation if known.

## Safeguards
- Accept only HTTP and HTTPS for ordinary downloads.
- Keep Tauri capabilities minimal; do not expose unrestricted shell or filesystem access to the frontend.
- Validate and constrain destination paths in the application layer.
- Never execute commands or scripts obtained from URLs or media metadata.
- Verify hashes/signatures for separately distributed helper binaries.
- Keep TLS certificate validation enabled.
- Review dependency advisories and licenses before releases.
- Sign release artifacts and update metadata before enabling in-app updates.

## Limitations
No software can be guaranteed vulnerability-free. This repository is an early development foundation and has not undergone a security audit. Do not use it for sensitive downloads until controls and release processes are implemented and reviewed.
