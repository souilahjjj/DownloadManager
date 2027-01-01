# Windows code signing

## Why Windows warns

The current GitHub Actions workflow produces unsigned MSI and NSIS installers. Windows SmartScreen may therefore show an unknown-publisher warning (often “Windows protected your PC”). This is not a download-engine error and cannot be reliably fixed by changing the installer name, icon, manifest, or application code.

## What is required for a trusted publisher identity

1. Obtain a valid code-signing certificate from a reputable certificate authority. Choose a certificate type appropriate for your distribution and follow the CA's identity-verification process.
2. Store the certificate and password as protected GitHub Actions secrets. Never commit a PFX, private key, or password to the repository.
3. Configure the Windows build job to import the certificate into the runner's certificate store and sign the application executable and both installer formats using SHA-256 and a trusted RFC 3161 timestamp service.
4. Verify the Authenticode signature and publisher on the resulting EXE and MSI before distributing them.
5. Keep using the same verified publisher identity for future releases. SmartScreen reputation can take time to develop; even a signed first release may still receive a reputation warning.

## Current status

Signing is not enabled because no certificate or signing secrets have been supplied to this repository's workflow. Builds are unsigned development artifacts. Do not disable Defender SmartScreen or instruct users to bypass warnings as a substitute for signing.
