 <div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="112" alt="ByFiles — ByLabs">

# ByFiles

### One app. Every format. Your files stay yours.

A powerful desktop toolkit to convert documents, images, audio and video — directly on your Windows PC.

**No uploads. No accounts. No unnecessary complexity.**

<br>

[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%7C%2011-161B22?style=flat-square&logo=windows&logoColor=white)](#installation)
[![Built with Rust](https://img.shields.io/badge/Built%20with-Rust-161B22?style=flat-square&logo=rust&logoColor=CE6842)](https://www.rust-lang.org/)
[![Framework](https://img.shields.io/badge/Framework-Tauri-161B22?style=flat-square&logo=tauri&logoColor=FFC131)](https://tauri.app/)
[![License](https://img.shields.io/badge/License-MIT-161B22?style=flat-square)](LICENSE)

**[Download ByFiles](../../releases)** · **[Documentation](#documentation)** · **[Leer en español](README.md)**

<br>

<img src="docs/images/convertir.png" width="100%" alt="ByFiles — Conversion workspace">

<sub>Designed and developed by <strong>ByLabs</strong>.</sub>

</div>

---

## The workspace your files deserve.

ByFiles brings document conversion and PDF utilities into one desktop application. Instead of jumping between websites, uploading sensitive files and dealing with unnecessary steps, you can work directly from your computer.

Fast, practical and designed around one principle:

**Your files should stay under your control.**

## Everything in one place.

<table>
<tr>
<td width="50%" valign="top">

### Learns from one example

Mark the date, customer and total on one invoice, and ByFiles reads them from the others with the same design into Excel.

It also works the other way round: a Word template and an Excel list make one document per row.

</td>
<td width="50%" valign="top">

### Many Word and Excel files at once

- Join and split Excel sheets
- Compare two versions and see what changed
- Find and replace across Word, Excel and PowerPoint
- Rename documents by date, type and issuer

</td>
</tr>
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
<tr>
<td colspan="2" valign="top">

### Download videos

Paste public links from YouTube, TikTok or Instagram and save them as **MP4** or **MP3**. Pick the quality, keep only a part, or choose videos from a playlist.

</td>
</tr>
</table>

## A closer look.

<div align="center">

### Documents to Excel

<img src="docs/images/ejemplo.png" width="100%" alt="Data marked on an invoice to send to Excel">

<sub>Mark the data on one document and ByFiles finds it in the ones that look like it.</sub>

<br><br>

### Comparing Excel files

<img src="docs/images/comparar.png" width="100%" alt="Differences between two versions of an Excel file">

<sub>Changed cells, new rows and removed rows between two versions.</sub>

<br><br>

### Download videos

<img src="docs/images/descargar.png" width="100%" alt="A YouTube playlist with one video chosen to download">

<sub>Paste a link or a playlist and choose what to keep. The picture shows free films by Blender.</sub>

<br><br>

### Conversion workspace

<img src="docs/images/convertir.png" width="100%" alt="ByFiles conversion interface">

<sub>Convert your files through a unified desktop workspace.</sub>

<br><br>

### PDF tools

<img src="docs/images/herramientas.png" width="100%" alt="ByFiles PDF utilities">

<sub>Everything you need to manage your PDF documents.</sub>

</div>

### Downloading videos

ByFiles uses [yt-dlp](https://github.com/yt-dlp/yt-dlp) and [Deno](https://deno.com/). They are not in the installer: the first time you open **Download**, ByFiles asks before getting them from their official GitHub pages (68 MB) and checks their hashes.

- Public content only. It does not use your accounts or open private, paid or protected videos.
- Download your own videos, free ones, or those you have permission to keep. Each site's rules may not allow downloading.
- ByFiles is not affiliated with YouTube, TikTok or Instagram.

## Privacy isn't an extra feature.

It's how ByFiles works.

ByFiles processes files locally on your computer. Your documents don't need to travel to an external server to be converted.

| Privacy principle | How ByFiles handles it |
|:---|:---|
| Local processing | Operations run on your computer. |
| Internet use | Only **Download** connects, and only when you ask. Everything else works offline. |
| No accounts | No registration required. |
| No telemetry | No usage analytics or tracking. |
| No background downloads | No automatic background downloads. |
| Original files | Originals are not modified. Only **Rename** changes their names, and it can be undone. |
| Output protection | Results never overwrite other files. |
| Password handling | Passwords are not stored. |
| Application logs | Logs do not contain file names. |

**Your documents remain yours.**

## Built for more than clicking buttons.

ByFiles also includes a command-line interface for automation and advanced workflows.

```powershell
byfiles-cli convert report.docx --to pdf
byfiles-cli compare before.xlsx after.xlsx --key Invoice
byfiles-cli replace *.docx --find "2025" --replace "2026" --out new
```

Explore the available commands:

```powershell
byfiles-cli --help
```

Whether you prefer a graphical interface or terminal workflows, ByFiles gives you both.

## Installation

### System requirements

| Requirement | Supported |
|:---|:---|
| Operating system | Windows 10 / 11 |
| Architecture | 64-bit |
| Administrator rights | Not required |
| Office integration | Microsoft Office or LibreOffice recommended |

### Get ByFiles

1. Open the [Releases](../../releases) page.
2. Download the latest Windows installer.
3. Run the installer.
4. Launch ByFiles and start working.

> **Windows SmartScreen notice**
>
> ByFiles is not code-signed yet. Windows SmartScreen may display a warning during installation. You can verify the installer against the published `SHA256SUMS.txt` checksum file.

### Coming from ByPDF

ByFiles is the new name of ByPDF. Its installer removes the old version and keeps your history, settings and profiles. Scripts that used `bypdf-cli` need to call `byfiles-cli`.

### Office compatibility

For the best results when converting Word, Excel and PowerPoint documents, Microsoft Office or LibreOffice is recommended.

When neither is available, ByFiles uses its own conversion engine, preserving content and basic formatting.

## Known limitations

We believe in being transparent about what software can and cannot do.

- **Documents to Excel:** Needs one template per design. Scans and photos may hold errors that are not marked, so check the amounts.
- **Join, split and compare:** Keep values and number formats, but not formulas, colours or charts.
- **Find and replace:** Changes text. Numbers in cells, charts and file properties stay as they are.
- **PDF to Word:** Paragraphs, tables and images are reconstructed. Complex layouts may require manual adjustments.
- **Signatures:** The signing tool places an image of your signature. It is not a certificate-based digital signature.
- **Download:** When a site changes it may stop working until you press **Update**. Posts that need an account cannot be downloaded.
- **Crop:** Cropping hides page margins but retains the underlying content in the file. Use Redact when permanently removing private information.

## Technology

ByFiles is built with a modern desktop technology stack.

<div align="center">

<img src="https://skillicons.dev/icons?i=rust,tauri,ts,js,nodejs&theme=dark" alt="Technology stack">

</div>

- **Rust** — Core application and processing logic.
- **Tauri** — Native desktop application framework.
- **Node.js** — Frontend tooling and build environment.
- **TypeScript** — Frontend development.

## Build from source

Want to build ByFiles yourself or contribute to development?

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

ByFiles source code is distributed under the [MIT License](LICENSE).

The MIT License does not grant rights to the ByLabs name or logo, which are trademarks of ByLabs.

### Third-party components

ByFiles bundles [FFmpeg](https://ffmpeg.org/) as a separate program under GPLv3.

Third-party software licenses and notices are available in [`vendor/licenses`](vendor/licenses).

---

<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="64" alt="ByFiles icon">

### ByFiles

**Less friction. More productivity. Full control.**

A product by **ByLabs**.

[GitHub](../../) · [Releases](../../releases)

<sub>© ByLabs. All rights reserved.</sub>

</div>
