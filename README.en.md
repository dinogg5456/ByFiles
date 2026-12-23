 <div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="112" alt="ByPDF — ByLabs">

# ByPDF

### One app. Every format. Your files stay yours.

A powerful desktop toolkit to convert documents, images, audio and video — directly on your Windows PC.

**No uploads. No accounts. No unnecessary complexity.**

<br>

[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%7C%2011-161B22?style=flat-square&logo=windows&logoColor=white)](#installation)
[![Built with Rust](https://img.shields.io/badge/Built%20with-Rust-161B22?style=flat-square&logo=rust&logoColor=CE6842)](https://www.rust-lang.org/)
[![Framework](https://img.shields.io/badge/Framework-Tauri-161B22?style=flat-square&logo=tauri&logoColor=FFC131)](https://tauri.app/)
[![License](https://img.shields.io/badge/License-MIT-161B22?style=flat-square)](LICENSE)

**[Download ByPDF](../../releases)** · **[Documentation](#documentation)** · **[Leer en español](README.md)**

<br>

<img src="docs/images/convertir.png" width="100%" alt="ByPDF — Conversion workspace">

<sub>Designed and developed by <strong>ByLabs</strong>.</sub>

</div>

---

## The workspace your files deserve.

ByPDF brings document conversion and PDF utilities into one desktop application. Instead of jumping between websites, uploading sensitive files and dealing with unnecessary steps, you can work directly from your computer.

Fast, practical and designed around one principle:

**Your files should stay under your control.**

## Everything in one place.

<table>
<tr>
<td width="50%" valign="top">

### 341 format combinations

Convert between supported document, image, audio and video formats.

- PDF ↔ Word
- Word ↔ PDF
- PDF ↔ Excel
- HEIC → JPG
- MP4 → MP3
- And many more.

</td>
<td width="50%" valign="top">

### 15 PDF tools

A complete collection of everyday PDF utilities.

- Merge and split
- Reorder and rotate
- Compress PDFs
- Images to PDF
- Extract images
- Watermarks and page numbers
- Sign and crop
- Properties and redaction
- Add and remove passwords

</td>
</tr>
<tr>
<td width="50%" valign="top">

### OCR built in

Extract text from photographs and scanned documents using the language resources installed in Windows.

</td>
<td width="50%" valign="top">

### Built for your workflow

- Watched folders
- Saved conversion profiles
- Windows Explorer context menu
- Command-line interface

</td>
</tr>
</table>

## A closer look.

<div align="center">

### Conversion workspace

<img src="docs/images/convertir.png" width="100%" alt="ByPDF conversion interface">

<sub>Convert your files through a unified desktop workspace.</sub>

<br><br>

### PDF tools

<img src="docs/images/herramientas.png" width="100%" alt="ByPDF PDF utilities">

<sub>Everything you need to manage your PDF documents.</sub>

</div>

## Privacy isn't an extra feature.

It's how ByPDF works.

ByPDF processes files locally on your computer. Your documents don't need to travel to an external server to be converted.

| Privacy principle | How ByPDF handles it |
|:---|:---|
| Local processing | Operations run on your computer. |
| No accounts | No registration required. |
| No telemetry | No usage analytics or tracking. |
| No background downloads | No automatic background downloads. |
| Original files | Originals are never modified. |
| Output protection | Results never overwrite other files. |
| Password handling | Passwords are not stored. |
| Application logs | Logs do not contain file names. |

**Your documents remain yours.**

## Built for more than clicking buttons.

ByPDF also includes a command-line interface for automation and advanced workflows.

```powershell
bypdf-cli convert report.docx --to pdf
```

Explore the available commands:

```powershell
bypdf-cli --help
```

Whether you prefer a graphical interface or terminal workflows, ByPDF gives you both.

## Installation

### System requirements

| Requirement | Supported |
|:---|:---|
| Operating system | Windows 10 / 11 |
| Architecture | 64-bit |
| Administrator rights | Not required |
| Office integration | Microsoft Office or LibreOffice recommended |

### Get ByPDF

1. Open the [Releases](../../releases) page.
2. Download the latest Windows installer.
3. Run the installer.
4. Launch ByPDF and start working.

> **Windows SmartScreen notice**
>
> ByPDF is not code-signed yet. Windows SmartScreen may display a warning during installation. You can verify the installer against the published `SHA256SUMS.txt` checksum file.

### Office compatibility

For the best results when converting Word, Excel and PowerPoint documents, Microsoft Office or LibreOffice is recommended.

When neither is available, ByPDF uses its own conversion engine, preserving content and basic formatting.

## Known limitations

We believe in being transparent about what software can and cannot do.

- **PDF to Word:** Paragraphs, tables and images are reconstructed. Complex layouts may require manual adjustments.
- **Signatures:** The signing tool places an image of your signature. It is not a certificate-based digital signature.
- **Crop:** Cropping hides page margins but retains the underlying content in the file. Use Redact when permanently removing private information.

## Technology

ByPDF is built with a modern desktop technology stack.

<div align="center">

<img src="https://skillicons.dev/icons?i=rust,tauri,ts,js,nodejs&theme=dark" alt="Technology stack">

</div>

- **Rust** — Core application and processing logic.
- **Tauri** — Native desktop application framework.
- **Node.js** — Frontend tooling and build environment.
- **TypeScript** — Frontend development.

## Build from source

Want to build ByPDF yourself or contribute to development?

### Prerequisites

- Rust toolchain
- Node.js 24
- Visual Studio C++ Build Tools
- Windows development environment

### Build instructions

```powershell
# Download vendor dependencies
.\scripts\fetch-vendor.ps1

# Install JavaScript dependencies
npm install

# Build the desktop application
npm run tauri build
```

For additional development information:

- [CONTRIBUTING.md](CONTRIBUTING.md) — Project structure, development and tests.
- [SECURITY.md](SECURITY.md) — Security vulnerability reporting.

## Documentation

| Resource | Description |
|:---|:---|
| [Releases](../../releases) | Download the latest version. |
| [Contributing](CONTRIBUTING.md) | Development guidelines. |
| [Security](SECURITY.md) | Report security vulnerabilities. |
| [License](LICENSE) | MIT license. |
| [Third-party licenses](vendor/licenses) | External software licenses. |

## Licensing

ByPDF source code is distributed under the [MIT License](LICENSE).

The MIT License does not grant rights to the ByLabs name or logo, which are trademarks of ByLabs.

### Third-party components

ByPDF bundles [FFmpeg](https://ffmpeg.org/) as a separate program under GPLv3.

Third-party software licenses and notices are available in [`vendor/licenses`](vendor/licenses).

---

<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="64" alt="ByPDF icon">

### ByPDF

**Less friction. More productivity. Full control.**

A product by **ByLabs**.

[GitHub](../../) · [Releases](../../releases)

<sub>© ByLabs. All rights reserved.</sub>

</div>
