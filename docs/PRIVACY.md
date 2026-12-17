# ThermalPrint Privacy Policy

Effective: December 17, 2026

ThermalPrint is a local desktop application for designing, preparing, and printing labels. The application and this policy apply to the Windows, macOS, and Linux editions.

## Data processing

ThermalPrint processes PDF, image, CSV, design, font, printer, and label data on the user's computer. Documents and designs are not uploaded to a ThermalPrint server.

ThermalPrint does not require an account and does not collect analytics, telemetry, advertising identifiers, location data, or usage data.

## Storage

The app may save:

- User-created `.thermalprint` designs and exported files at locations chosen by the user.
- Label stock profiles, print history, templates, and app preferences on the local computer.
- Temporary files in the operating system's temporary directory while processing documents.

The app may read printer names and settings and the contents of a watch folder selected by the user. These settings and files remain under the control of the operating system and the user.

## Network access

ThermalPrint does not send local document or label content to the project developer. A user-initiated request may open a browser for the project website, source repository, user manual, issue tracker, or optional PayPal donation page. Those services are governed by their own privacy policies.

The macOS edition checks for a newer version at most once a day. It asks GitHub (api.github.com) for the version number of the latest ThermalPrint release; like any web request, this shows GitHub your IP address and the app version. No document, design, or personal data is sent. The check can be turned off in the main menu with **Check for updates**. The Windows and Linux editions do not make this request; they are updated by the Microsoft Store and your package manager.

## AI assistant (optional)

From version 1.4.0 the Label Designer has an optional AI assistant. It is off until the user connects an AI service of their own choice (such as Anthropic Claude, OpenAI, Google Gemini, xAI Grok, an OpenAI-compatible service, a model running on the user's own computer, or an AI command line tool installed by the user). When the user sends a request, ThermalPrint sends the request, the open label, and any files the user attached directly from the user's computer to that service, under the user's own account. Nothing is sent to the project developer. The chosen service processes and bills these requests under its own terms and privacy policy.

API keys for these services are stored in the operating system's password store (Windows Credential Manager, the macOS Keychain, or the Secret Service on Linux) and are never written to settings files or logs. The chat history is kept in memory and is not saved to disk.

Voice typing is optional. ThermalPrint uses the microphone only after the user presses the microphone button, keeps the recording in memory, and sends it only to the connected AI service that turns speech into text. Recordings are not saved. The operating system asks for microphone permission the first time.

## Third-party services

The app does not currently integrate with carrier, marketplace, payment, or advertising accounts. Optional operating-system printer drivers and other third-party software are governed by their providers' policies.

## Updates and distribution

Distribution platforms may collect their own installation, purchase, update, crash, or device information according to their privacy policies. ThermalPrint itself has no telemetry.

## Contact

Questions or privacy concerns can be submitted at https://github.com/arios4k/thermalprint/issues.
