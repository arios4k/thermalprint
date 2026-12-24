<div align="center">

<img src="data/org.thermalprint.ThermalPrint.png" width="112" alt="ThermalPrint app icon">

# ThermalPrint

**Design, prepare, and print labels on Linux, Windows 11, and macOS.**

Design custom labels, prepare downloaded PDFs, and print on thermal stock—all in one local workspace. ThermalPrint uses CUPS on Linux and macOS and the Windows print spooler on Windows 11. It also works with regular laser and inkjet printers when you choose a supported paper size such as A4 or Letter.

[![Latest release](https://img.shields.io/github/v/release/arios4k/thermalprint?label=download&color=207568)](https://github.com/arios4k/thermalprint/releases/latest)
[![Rust CI](https://github.com/arios4k/thermalprint/actions/workflows/ci.yml/badge.svg)](https://github.com/arios4k/thermalprint/actions/workflows/ci.yml)
[![Fedora RPM](https://github.com/arios4k/thermalprint/actions/workflows/release-rpm.yml/badge.svg)](https://github.com/arios4k/thermalprint/actions/workflows/release-rpm.yml)
[![Install with APT](https://img.shields.io/badge/install-APT-ffb44d?logo=debian&logoColor=white)](#debian--ubuntu)
[![Fedora Copr](https://img.shields.io/badge/Fedora-Copr-51a2da?logo=fedora&logoColor=white)](https://copr.fedorainfracloud.org/coprs/arios/thermalprint/)
[![Manual](https://img.shields.io/badge/Manual-read-2ea44f)](https://arios4k.github.io/thermalprint/manual/)
[![Snap Store](https://snapcraft.io/thermalprint/badge.svg)](https://snapcraft.io/thermalprint)
[![License: MIT](https://img.shields.io/badge/license-MIT-3187e7)](LICENSE)

[User manual](https://arios4k.github.io/thermalprint/manual/) · [Make labels with AI](#make-labels-with-ai) · [AI assistant](#bring-your-own-ai-inside-the-app) · [Install on Mac](#macos) · [Install on Fedora](#fedora) · [Install on Debian / Ubuntu](#debian--ubuntu) · [Download packages](https://github.com/arios4k/thermalprint/releases/latest)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/designer-dark.png">
  <img src="docs/screenshots/designer-light.png" width="1000" alt="ThermalPrint Label Designer with a labeled tool strip, a grouped toolbar with Copies and Print at the right, an editable shipping label, and the properties panel grouped into sections">
</picture>

<sub>Actual app screenshots from the current source, with fictional sample data. The demo label is not postage. Light and dark images follow your GitHub theme.</sub>

</div>

## Make labels with AI

**Describe the label you want, and let AI make it.** Ask in plain words, right in the Label Designer or from your favorite AI app:

- *"Make shelf labels for A-01 to A-24 with a Code 128 barcode on each, on 4 × 2 inch labels."*
- *"Price tags from prices.xlsx: product name, the price large and bold, and the SKU as a barcode."*
- *"A 2 inch round sticker with a QR code to my shop. Show me a preview, then print 20."*
- *"Make the order number bold and turn the bottom line into a FRAGILE warning in a box."*

### Bring your own AI, inside the app

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/ai-assistant-dark.png">
  <img src="docs/screenshots/ai-assistant-light.png" width="1000" alt="The AI assistant beside the Label Designer canvas: the person asked for a bold order number and a FRAGILE box, the AI answered and listed its changes, and the label already shows them">
</picture>

New in 1.4: press **Ask AI** in the Label Designer and chat with the AI service you already use. Every change appears on the label as the AI works.

- **Your AI, your account:** Claude, ChatGPT / OpenAI, Gemini, Grok, a local model in Ollama or LM Studio, OpenRouter and other OpenAI-compatible services, or an AI command line tool you are already signed in to (Claude Code, Codex, Antigravity CLI, GitHub Copilot). Requests go straight from your computer to that service, billed to your account; nothing goes to ThermalPrint.
- **Use the plan you already pay for:** with Claude Pro or Max, a ChatGPT plan, a Google account, or GitHub Copilot, connect its command line app on your computer (the first choice: no API key and nothing extra to pay), or paste an API key instead. Keep several AIs set up and switch between them from the AI panel.
- **Set up in a minute:** pick your AI by name, open its key page, paste the key, and press Connect. Keys are kept in the system password store (Windows Credential Manager, macOS Keychain, or the Secret Service on Linux).
- **Works like the AI chats you know:** answers appear as they are written and formatted, with bold text, lists, headings, tables and links (new in 1.5.4), Enter sends, Stop, New chat, and Copy. Paste pictures, copied files, or long text into the message box, with a preview of each that you can remove (new in 1.5.6). Attach pictures, PDFs, spreadsheets, CSV, or ZPL for context, or press the microphone and dictate: speech is recognized on your computer, works with every AI, and needs a one-time 57 MB download.
- **Safe to try:** each request is one undo step, **Revert all AI changes** takes the label back, and nothing prints until you press Print.

[Set up the AI assistant, step by step](https://arios4k.github.io/thermalprint/manual/ai-assistant.html) · [Set up Claude Code, Codex, Antigravity, or Copilot on your computer](https://arios4k.github.io/thermalprint/manual/ai-app-setup.html)

#### Connected services: Canva, Shippo, Shopify, Square, and Airtable

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/ai-services-dark.png">
  <img src="docs/screenshots/ai-services-light.png" width="1000" alt="AI settings on the Connected services tab: Canva and Shippo are connected and turned on for the AI; Shopify, Square, and Airtable wait for Connect. Each card shows the service's logo and whether a free account is enough">
</picture>

The AI assistant can use your other apps while it designs and prints. Open **AI settings → Connected services**, press **Connect** next to a service, and sign in. Then ask in your own words:

| Service | Ask, for example | Plan you need with the service |
|---|---|---|
| **Canva** (1.5) | “Put my Canva logo in the top left corner” | A free account works |
| **Shippo** (1.5.1) | “Buy the cheapest USPS label for this address”, “Find the label I bought for Jane last week” | A free account works; you pay Shippo only for the labels you buy |
| **Shopify** (new in 1.5.1) | “Make a packing slip for order #1001” | Any Shopify plan, including the free trial; connect with a small app you make once in your store |
| **Square** (new in 1.5.1) | “Shelf labels for every item in the Coffee category” | A free account works |
| **Airtable** (new in 1.5.1) | “A name badge for everyone in my Event guests table” | A free account works |

- **ThermalPrint is free.** It never charges you or asks for a subscription; if a service needs a paid plan, you pay that service directly.
- **Labels you buy are kept (new in 1.5.3):** a shipping label the AI buys is saved in *Documents › ThermalPrint › Shipping labels* and opened in Import & Convert, ready to check and print. The AI can bring back an earlier Shippo label by recipient, date, or tracking number, even after it is gone from your computer, and finished files from other services (such as a Canva PDF) are saved and opened the same way.
- **You stay in control:** the AI asks before it buys a shipping label, ThermalPrint asks before anything prints, and Shopify and Square are read only.
- **Works with every AI you set up**, both AI apps on your computer and API keys, with nothing to configure inside each app. **Add your own:** any MCP server on the web, by its address.
- **Private by default:** services are reached straight from your computer under your own account, only while connected; sign-ins stay in the system password store. Without a connected service, ThermalPrint works fully offline as before.

[Connected services: Canva, Shippo, Shopify, Square, Airtable](https://arios4k.github.io/thermalprint/manual/connected-services.html)

### From Claude and other AI apps

ThermalPrint also includes a local [MCP](https://modelcontextprotocol.io) server, so Claude and other AI apps can design, preview, and print any label for you on Linux, Windows 11, and macOS. The AI picks the size from your printer, label stock, or a template, lays out text, barcodes, and QR codes, shows a preview in the chat, and prints only when you allow it. Every design is saved as a `.thermalprint` file you can finish in the Label Designer. Everything runs on your computer; ThermalPrint opens no network port.

- **Works with Claude:** Claude Desktop and Claude Code (`claude mcp add --scope user thermalprint -- thermalprint mcp`).
- **Should work with** other apps that run local MCP servers, such as the ChatGPT desktop app and Codex, GitHub Copilot in VS Code, Cursor, Windsurf, Cline, Zed, JetBrains AI Assistant, LM Studio, Goose, and Continue (not yet tested with each).

[Make labels with AI: setup and ideas](https://arios4k.github.io/thermalprint/manual/ai-labels.html)

## A workspace for everyday labels

ThermalPrint keeps three jobs in one clean window: **design** your own labels, **prepare** the labels carriers and marketplaces send you, and **print** them on thermal or regular printers.

### Design your own

- **Templates and real codes.** Text, addresses, logos, shapes, shipping symbols, real barcodes (including GS1) and QR codes, with six built-in fonts chosen for labels, or any font on your computer.
- **Precise layout.** Alignment and distribution tools, smart guides, a grid, exact millimeter fields, free rotation, and saved templates.
- **A tidy workspace.** A tool strip that names every tool, a grouped toolbar with **Print** always at the right and a **Copies** box beside it, and a properties panel with **Object**, **Label**, and **Footer** tabs, grouped into sections you can collapse. Objects are listed by what they say, such as *Barcode: TP-1048*.
- **Return an item to Amazon (new in 1.6.0).** Click **Returns** (with the Amazon logo) at the top of the Label Designer, open your Amazon orders in your browser, then print the return label fitted to your paper, or place Amazon's QR code on a label of any size with the RMA number and product name. Click **Take a screenshot** and select the return on the page (or paste a picture), and ThermalPrint reads the QR code and, with Tesseract installed, the RMA number and product name; check them and click Print. A PDF return label opens in Import & Convert and prints unchanged. The code is copied exactly, with all of its data. On Linux with WebKitGTK installed, **Open Amazon in ThermalPrint** shows Amazon in a window of its own instead: sign in, open the return and click **Use this return**. That window keeps its sign-in on your computer until you click **Sign out and forget**; ThermalPrint does not read your password, and reads only the page that is open, and only when you click. In your browser, ThermalPrint never sees your Amazon account. ThermalPrint is not affiliated with Amazon.
- **Safe barcodes.** A warning appears as soon as a barcode or QR code overlaps another object, and Print stays off until it is fixed, while the canvas stays editable.
- **Sign your designs.** An optional footer message, with or without a QR code, aligned left, center, or right. It uses only blank space inside the printable area and never changes the label size. Imported shipping labels never get one.

### Prepare existing labels

- **Open ZPL labels.** Carrier labels saved as `.zpl` open like PDFs: every label is drawn, barcodes and MaxiCode included, so you can check it and print it on any printer.
- **Smart cropping.** Import PDFs or images, crop away instructions and whitespace while keeping every part of the label that has a barcode, and review the result before printing.
- **Straighten crooked labels.** A label that sits crooked or sideways on a full Letter or A4 page is levelled and turned to fill a 4 × 6 in label by itself, and the cut line, instructions and receipt around it are left out (new in 1.5.5). In Manual, **Straighten automatically**, a fine angle slider, **Turn 90°**, and a crop box that keeps the label's shape make a clean 4 × 6 from any page size. [Instructions](https://arios4k.github.io/thermalprint/manual/import.html#straighten)
- **A focused side panel.** On the right, like the Designer's properties. The **Label** tab walks you through extract, paper, and print, one step at a time. The **Automation** tab holds the watch folder, automatic printing, and background printing.
- **Review imported labels.** Assist Crop suggests a shipping-label region using local Tesseract OCR. Check label compares barcode and QR values before and after preparing the label.
- **Save clicks.** Watch a folder such as Downloads so new labels join the queue, even ones saved while the app was closed, and optionally print them by themselves.
- **Find printed labels by name.** Printed labels can move to a `Processed` folder, and optionally be named by print date and recipient, such as `2026-12-14_Jane_Doe.pdf`. A label whose ship-to name can't be read keeps its own file name. [How it works](https://arios4k.github.io/thermalprint/manual/automation.html#name-by-recipient)

[Assist Crop instructions](https://arios4k.github.io/thermalprint/manual/import.html#assist-crop) · [Check label instructions](https://arios4k.github.io/thermalprint/manual/import.html#check-label)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/manual/img/label-check-dark.webp">
  <img src="docs/manual/img/label-check-light.webp" width="1000" alt="ThermalPrint Check label marks a missing QR code outside the crop">
</picture>

### Print with confidence

- **Get the size right.** Type the product number on the box, such as DYMO 30252, Brother DK-1201, or Avery 5160, and the label takes that size. Or start at **4 × 6 inches** or any size; ThermalPrint explains printer media and matches the output to it. Wide labels can be designed on their side and rotated 90° when they print.
- **Print Center in three tabs:** **Printer** with a step-by-step setup assistant, **Label stock** profiles you switch, update, and delete from an always-visible **Active profile** menu, and **Recent prints** with confirmed reprints.
- **Any paper your printer supports.** Label sizes on thermal printers, and Letter, Legal, A4, and more on office printers.
- **Round labels too.** Round die-cut stickers, such as 2 inch circle thermal labels, print as a circle inside the square stock: the corners stay white and print nothing, and the diameter is set in one step from 1 in to 4 in, in the sizes these rolls are sold in.
- **Lettering that follows the rim.** Any text can curve along an arc, with a radius and start and end angles, so words run around the edge of a round label.
- **Print many at once.** Numbered runs, several labels on one sheet of any paper size, and one label per row of an Excel, LibreOffice, or CSV spreadsheet, read directly with no export step.
- **Serial numbers that carry on.** Each print moves the design's serial number past the last one printed, so the next run starts where this one ended. One checkbox turns it off.
- **Print or export.** Print to a configured system printer, or save a PDF, PNG, SVG, or raster ZPL or TSPL. Zebra-compatible and TSPL shipping printers can also be sent ZPL or TSPL directly.

### Made for everyone

- **Its own look.** A teal accent, a clean interface font, an icon and a name on every button, and window controls that match Windows, Linux, or macOS. Light and dark mode follow your system, and a compact layout suits small screens.
- **Accessible.** Every text box has a right-click Cut, Copy, Paste and Select all menu (new in 1.5.4). Every control works from the keyboard with a visible focus ring, screen readers hear a name for every button and tab, and text meets WCAG AA contrast in light and dark mode.
- **In your language.** English, Spanish, German, French, Portuguese (Brazil), Italian and Indonesian: the interface, status and error messages, templates and sample label text, and a built-in guide to printing terms.

Document processing happens on your computer. ThermalPrint works with local files from carriers and marketplaces, including Vinted, eBay, Etsy, Shopify, USPS, UPS, and FedEx, without connecting to their accounts.

## Manual

**To learn how to use ThermalPrint, read the [ThermalPrint Manual](https://arios4k.github.io/thermalprint/manual/).** It explains every part of the app step by step: importing labels, the Label Designer, barcodes, batch printing, Print Center, automation, export, settings and troubleshooting. It also opens from the app with **F1** or the **?** button, in the same language as the app: English, Spanish, German, French, Portuguese (Brazil), Italian, and Indonesian.

## Install

### Windows 11

ThermalPrint is available for Windows 11 x64 in the Microsoft Store, and the **Windows version is free**: no price, no trial, and nothing to unlock, the same as on Linux. Install the latest Store version; updates appear after Microsoft certification. ThermalPrint’s source code is MIT-licensed on both platforms. If ThermalPrint has been useful to you, please consider [a donation through PayPal](https://paypal.me/AlexisRios). [Microsoft Store listing](https://apps.microsoft.com/detail/9NXDXRSQW0ZF) · [Windows setup guide](https://arios4k.github.io/thermalprint/manual/install.html#windows-11)

Add your printer in **Settings → Bluetooth & devices → Printers & scanners**. Then open **Print Center** in ThermalPrint, refresh the printer list, and select the media size that matches your stock. PDF rendering is bundled in the Windows package.

### macOS

ThermalPrint for Mac is free and is one app for Apple Silicon and Intel Macs, on macOS 11 or later. It is not in the Mac App Store: download `ThermalPrint-<version>-macOS-universal.dmg` from the [latest release](https://github.com/arios4k/thermalprint/releases/latest), open it, and drag **ThermalPrint** to **Applications**. PDF rendering is bundled.

The app is not yet signed with an Apple Developer ID, so the first time you open it macOS says it could not verify it. Click **Done**, then open **System Settings → Privacy & Security** and click **Open Anyway** next to the message about ThermalPrint, and confirm. You do this once. On macOS 14 and earlier you can instead Control-click the app and choose **Open**. [Mac setup guide](https://arios4k.github.io/thermalprint/manual/install.html#macos)

<img src="docs/screenshots/macos-home.jpg" width="700" alt="ThermalPrint on macOS, with the native red, yellow, and green window buttons in its title bar">

Add your printer in **System Settings → Printers & Scanners**; ThermalPrint prints through CUPS, built into macOS. Shortcuts use **⌘** where the manual says Ctrl. Assist Crop needs Tesseract (`brew install tesseract` with [Homebrew](https://brew.sh)).

To update, download the new disk image and drag ThermalPrint to Applications again; settings and designs stay. Once a day the Mac app looks on GitHub for a newer version and, when there is one, shows a **Version … is available** button in the title bar that opens the download page. It never installs anything by itself, and **☰ → Check for updates** turns the check off.

### Linux

Linux packages include the application, desktop launcher, icons, CUPS client tools, and Poppler PDF utilities. Configure your printer in your desktop's printer settings, then launch **ThermalPrint** from the applications menu.

### Fedora

For **Fedora 44 and 45, x86_64**, enable the community Copr repository once:

```sh
sudo dnf install dnf5-plugins
sudo dnf copr enable arios/thermalprint
sudo dnf install thermalprint
```

Updates arrive through normal DNF updates. [View the Copr repository](https://copr.fedorainfracloud.org/coprs/arios/thermalprint/). Copr is separate from Fedora's official package repositories.

### Debian / Ubuntu

The signed APT repository provides **amd64** packages:

```sh
sudo apt update
sudo apt install curl
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://arios4k.github.io/thermalprint/key.asc | sudo tee /etc/apt/keyrings/thermalprint.asc >/dev/null
echo 'deb [arch=amd64 signed-by=/etc/apt/keyrings/thermalprint.asc] https://arios4k.github.io/thermalprint/ stable main' | sudo tee /etc/apt/sources.list.d/thermalprint.list >/dev/null
sudo apt update
sudo apt install thermalprint
```

Updates arrive through normal APT updates.

### Snap

Install from the [Snap Store](https://snapcraft.io/thermalprint) (amd64). Tagged releases are published there automatically, and Snap updates itself:

```sh
sudo snap install thermalprint
```

Printing, removable drives and double-clicking `.thermalprint` files need a one-time connection step; see [Snap](https://arios4k.github.io/thermalprint/manual/snap.html) in the manual.

### Standalone packages and source builds

[GitHub Releases](https://github.com/arios4k/thermalprint/releases) contains the published packages. Tagged releases with the Fedora workflow produce a binary RPM for each supported Fedora version and a source RPM, alongside the Debian package.

Install a downloaded package using your distribution's package manager so its dependencies are installed too:

```sh
# Debian / Ubuntu
sudo apt install ./thermalprint_*.deb

# Fedora — choose the RPM matching your Fedora release
sudo dnf install ./thermalprint-*.x86_64.rpm
```

Run these from the download folder, keeping only the RPM matching your Fedora release there. Other Linux users can [build from source](#build-from-source).

## Command line and AI apps

ThermalPrint also runs from a terminal, from scripts, and from AI apps, on Linux, Windows 11, and macOS. Running `thermalprint` with no command still opens the app.

```sh
thermalprint printers                                   # printers and their media codes
thermalprint print label.pdf --printer Zebra --copies 2 # print a shipping label
thermalprint print badge.thermalprint --data guests.xlsx
thermalprint preview label.pdf -o check.png             # see it before printing
thermalprint process ~/Downloads/labels --move --rename # print a folder once
thermalprint help                                       # every command
```

Commands use the printer and settings chosen in the app, add every print to its history, and print nothing that would be cut off. Add `--json` to any command for scripts.

**AI apps.** `thermalprint mcp` is a local [MCP](https://modelcontextprotocol.io) server: AI apps such as Claude start it on your computer and can then list printers, preview labels in the chat, print, export, create designs, and reprint from history. It opens no network port. For Claude Code:

```sh
claude mcp add thermalprint -- thermalprint mcp
```

For Claude Desktop, quit it, then add this under `mcpServers` in `claude_desktop_config.json`, found in `%APPDATA%\Claude\` on Windows, `~/Library/Application Support/Claude/` on a Mac, and `~/.config/Claude/` on Linux (on a Mac, use `/Applications/ThermalPrint.app/Contents/MacOS/thermalprint` as the command):

```json
"thermalprint": { "command": "thermalprint", "args": ["mcp"] }
```

- **Linux:** the APT, Fedora, and Snap packages put `thermalprint` on your path and install `man thermalprint` and `man thermalprint-mcp`.
- **Windows 11:** the Microsoft Store version adds the `thermalprint` command to Windows Terminal, PowerShell, and Command Prompt.
- **macOS:** the command is `/Applications/ThermalPrint.app/Contents/MacOS/thermalprint`; the manual shows how to link it and its man pages into `/usr/local`.

The [command line and AI apps](https://arios4k.github.io/thermalprint/manual/command-line.html) page of the manual covers every command, option, and MCP tool, with setup for each platform. For what to ask and more AI apps, see [Make labels with AI](https://arios4k.github.io/thermalprint/manual/ai-labels.html). The man pages are in [`data/man`](data/man).

## Formats and compatibility

| Task | Supported formats or options |
| --- | --- |
| Import | PDF, PNG, JPEG, TIFF, BMP, WebP, and ZPL label files (drawn with their barcodes, including MaxiCode); multipage PDFs and multi-label ZPL files join the queue |
| Batch printing | Excel (XLSX, XLSM, XLSB, XLS) and LibreOffice (ODS) workbooks with a sheet picker; CSV, semicolon, or tab-separated tables |
| Label stock | Built-in DYMO LabelWriter, Brother DK, direct thermal, and Avery Letter and A4 sizes, found by the product number on the box |
| Editable designs | Versioned `.thermalprint` files with embedded images |
| Barcodes | Code 128, Code 39, Code 93, EAN-13, EAN-8, UPC-A, ITF, Codabar, Data Matrix, GS1-128, GS1 Data Matrix, QR |
| Output | PDF, PNG; design SVG with embedded raster output; raster ZPL and TSPL |
| Layout | Automatic/manual/full-page extraction, rotation, fit/actual/custom scale, margins |
| Print resolution | 203, 300, or 600 DPI |
| Desktop | Linux with X11 or Wayland and a configured CUPS printer, Windows 11 x64 and an installed Windows printer, or macOS 11+ (Apple Silicon or Intel) and a printer added in System Settings |

ThermalPrint prepares labels; it does not purchase postage or generate carrier tracking numbers. Raw ZPL and TSPL require a compatible printer and a deliberately configured raw queue. This is an early release: check a physical test print and scan before relying on a shipping workflow. Use Check label to compare codes in the original and prepared image. A physical test scan verifies print quality. See the [manual](https://arios4k.github.io/thermalprint/manual/) for processing limits and printer details, and [Troubleshooting](https://arios4k.github.io/thermalprint/manual/troubleshooting.html) when a print comes out wrong.

## Build from source

On Linux, you need **Rust 1.96+**, a C/C++ build toolchain, and the usual Linux development libraries. Install CUPS client tools and Poppler utilities for printing and PDF fallback support. On Windows, see the [Windows build and packaging instructions](packaging/windows/README.md). On a Mac, install Rust and Xcode's command line tools; `cargo run --release --locked` works, and the [macOS packaging instructions](packaging/macos/README.md) build the universal app and disk image.

```sh
git clone https://github.com/arios4k/thermalprint.git
cd thermalprint
cargo run --release --locked
```

PDFium is optional. To use a custom installation, set `THERMALPRINT_PDFIUM_DIR` to the directory containing `libpdfium.so`.

[User manual](https://arios4k.github.io/thermalprint/manual/) · [Snap packaging](docs/SNAP.md) · [Development and tests](docs/DEVELOPMENT.md) · [Fedora packaging / Copr setup](packaging/rpm/README.md) · [APT release maintenance](docs/RELEASING.md) · [Regenerate screenshots](docs/screenshots/README.md)

## Support ThermalPrint

ThermalPrint is free on Linux, Windows, and macOS, with no trial, ads, accounts, or tracking. It is an independent, open-source project, designed, built, and maintained by one developer.

If ThermalPrint has saved you time at the packing table, helped your small business get its orders out the door, or simply made printing labels less of a hassle, please consider supporting it with a donation. Any amount, large or small, makes a real difference. It helps keep the project going, supports the work of adding new printers and label formats, and keeps the Windows, Linux, and Mac versions up to date.

**[Donate with PayPal: paypal.me/AlexisRios](https://paypal.me/AlexisRios)**

[![Support development with PayPal](https://img.shields.io/badge/Support_development-PayPal-0070BA?logo=paypal&logoColor=white)](https://paypal.me/AlexisRios)

Can't donate right now? You can still help a lot: star the project on GitHub, tell a friend or a fellow seller about it, or [share a bug report or an idea](https://github.com/arios4k/thermalprint/issues). Thank you for using ThermalPrint!

[Privacy policy](docs/PRIVACY.md)

If ThermalPrint is useful to you, a [GitHub star](https://github.com/arios4k/thermalprint), a reproducible [bug report](https://github.com/arios4k/thermalprint/issues), or sharing it with another Linux user helps the project grow. Keep personal addresses and tracking information out of public reports.

Created by **Alexis Rios-Negron**. Also explore [Voltkit](https://github.com/arios4k/voltkit) and [Battery Health Center](https://github.com/arios4k/battery-health-center).

## License

[MIT](LICENSE) © 2026 Alexis Rios-Negron. Bundled fonts and dependencies retain their own licenses.
