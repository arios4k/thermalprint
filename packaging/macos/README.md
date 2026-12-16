# macOS packaging

ThermalPrint for Mac ships outside the Mac App Store as one universal disk image
(`ThermalPrint-<version>-macOS-universal.dmg`) for Apple Silicon and Intel Macs, on
macOS 11 or later. The [macOS workflow](../../.github/workflows/macos.yml) builds it on
every pull request and attaches it to the GitHub release when a `v*` tag is pushed.

The bundle also carries the man pages in `Contents/Resources/man/man1`. The app's own executable, `Contents/MacOS/thermalprint`, runs terminal commands and the MCP server when given a command; the manual's command line page shows how to link it into `/usr/local/bin`.

## Build locally

On a Mac with Xcode's command line tools (`xcode-select --install`) and Rust:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
bash packaging/macos/build-app.sh
open target/macos
```

The script builds both architectures, joins them with `lipo`, bundles a universal
`libpdfium.dylib` (downloaded from pdfium-binaries and checked against a SHA-256) in
`Contents/Frameworks`, makes the icon from `icon-1024.png`, signs the app, and packs it
with a shortcut to Applications in a compressed disk image.

## Signing

Without signing settings the app is **ad-hoc signed** (`codesign --sign -`). Apple
Silicon requires every program to be signed, and an ad-hoc signature satisfies that, but
Gatekeeper does not know who made it. The first time someone opens a downloaded copy,
macOS refuses it once; they then click **Open Anyway** in **System Settings → Privacy &
Security**. The README and the manual's install page explain this.

To ship an app that opens with no warning, join the Apple Developer Program, create a
**Developer ID Application** certificate, and add these repository secrets. The workflow
signs with the hardened runtime and, with the Apple ID secrets too, notarizes and staples
the disk image:

| Secret | Value |
| --- | --- |
| `MACOS_CERTIFICATE` | The Developer ID Application certificate and key exported as `.p12`, base64-encoded (`base64 -i cert.p12`) |
| `MACOS_CERTIFICATE_PASSWORD` | The password chosen when exporting the `.p12` |
| `MACOS_SIGNING_IDENTITY` | The identity name, such as `Developer ID Application: Name (TEAMID)` |
| `APPLE_ID` | The Apple ID email of the developer account |
| `APPLE_TEAM_ID` | The 10-character team ID |
| `APPLE_APP_PASSWORD` | An app-specific password for that Apple ID |

The same variables work with the script on a Mac whose keychain holds the certificate.

## What the CI checks on macOS

- `cargo clippy` and `cargo test` on Apple Silicon, with the bundled PDFium.
- Both architectures are in the program and in PDFium, the signature verifies, and the
  disk image is valid.
- The app starts and draws its Label Designer window: the run saves a screenshot,
  uploaded as the `ThermalPrint-macOS-screenshots` artifact.

Printing itself needs a real printer and is not exercised in CI. ThermalPrint uses the
same CUPS commands (`lp`, `lpstat`, `lpoptions`) as on Linux; macOS ships them.
