# ThermalPrint Privacy Policy

Effective: December 24, 2026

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

## Amazon window (optional, Linux)

From version 1.6.0, **Open Amazon in ThermalPrint** can show Amazon's website in a window of its own, so the user can open a return. It connects to Amazon, and to the services Amazon's pages use, only after the user presses that button; Amazon's own privacy policy applies there. The user signs in and browses; ThermalPrint does not browse by itself, read pages while the user browses, or read or store the password.

Only when the user presses **Use this return** does ThermalPrint read the page that is open. It scrolls through that page and takes pictures of the parts that can hold the QR code, and reads the page's text and picture descriptions, but not what is typed in it. They are used on the user's computer to find the QR code, RMA number and product name for the label. The text is not saved or sent anywhere. The picture is not sent anywhere either; without the product's name in the text, Tesseract reads it from a temporary file on the computer, which is deleted right after. A return label that the user downloads as a PDF there is saved in the Downloads folder and opened in ThermalPrint.

Cookies and other website data, which keep the user signed in to Amazon, are stored on the computer in a folder that only the user's own account can open (`~/.local/share/thermalprint/amazon`). They stay until the user presses **Sign out and forget** or deletes that folder. When returns are opened in the user's browser instead, ThermalPrint has no access to the Amazon account.

## AI assistant (optional)

From version 1.4.0 the Label Designer has an optional AI assistant. It is off until the user connects an AI service of their own choice (such as Anthropic Claude, OpenAI, Google Gemini, xAI Grok, an OpenAI-compatible service, a model running on the user's own computer, or an AI command line tool installed by the user). When the user sends a request, ThermalPrint sends the request, the open label, and any files the user attached directly from the user's computer to that service, under the user's own account. Nothing is sent to the project developer. The chosen service processes and bills these requests under its own terms and privacy policy.

API keys for these services are stored in the operating system's password store (Windows Credential Manager, the macOS Keychain, or the Secret Service on Linux) and are never written to settings files or logs. The chat history is kept in memory and is not saved to disk.

Voice typing is optional. ThermalPrint uses the microphone only after the user presses the microphone button and keeps the recording in memory; recordings are not saved. By default, speech is recognized on the user's computer with the open-source whisper.cpp engine, and the recording never leaves the computer. This needs a one-time download of a speech model (about 57 MB) from the whisper.cpp project's model repository on Hugging Face (huggingface.co), which the app asks the user to approve first; that download sends no personal data, and Hugging Face sees only an ordinary download request under its own privacy policy. If the user chooses a connected AI service for voice typing instead, the recording is sent only to that service, which turns it into text. The operating system asks for microphone permission the first time.

## Third-party services

The app does not currently integrate with carrier, marketplace, payment, or advertising accounts; the optional Amazon window only shows Amazon's website. Optional operating-system printer drivers and other third-party software are governed by their providers' policies.

## Updates and distribution

Distribution platforms may collect their own installation, purchase, update, crash, or device information according to their privacy policies. ThermalPrint itself has no telemetry.

## Contact

Questions or privacy concerns can be submitted at https://github.com/arios4k/thermalprint/issues.
