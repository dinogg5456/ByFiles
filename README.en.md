<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="112" alt="ByFiles icon">
</p>

<h1 align="center">ByFiles</h1>

<p align="center">
  Convert documents, pictures, audio and video on your Windows PC, without uploading anything.<br>
  Made by <strong>ByLabs</strong>. <a href="README.md">Leer en español</a>.
</p>

![The conversion screen](docs/images/convertir.png)

## What it does

- **Learns from one example:** mark the date, supplier and total on one invoice and ByFiles reads them from the others with the same design into Excel. The other way round, a Word template and an Excel list make one document per row.
- **Many Word and Excel files at once:** join and split sheets, compare two versions, find and replace keeping the format, and rename documents by date, type and issuer.
- **341 format combinations**, such as PDF to Word, Word to PDF, PDF to Excel, HEIC to JPG and MP4 to MP3.
- **15 PDF tools:** merge, split, reorder, rotate, compress, pictures to PDF, extract pictures, watermark, page numbers, sign, crop, properties, redact, add and remove passwords.
- **OCR** for photos and scans, using the languages installed in Windows.
- **Watched folders**, saved profiles and an Explorer menu entry.
- **Command line:** `byfiles-cli convert report.docx --to pdf`. Run `byfiles-cli --help` for the rest.

![Data marked on an invoice](docs/images/ejemplo.png)

![Redacting a PDF](docs/images/herramientas.png)

The app is available in Spanish and English.

## Privacy

Everything runs on your computer. There are no accounts, telemetry or background downloads. Originals are never modified and results never overwrite other files; the only exception is Rename, which changes file names and can be undone. Passwords are not stored, and the log has no file names.

## Coming from ByPDF

ByFiles is the new name of ByPDF. Its installer removes the old version and keeps your history, settings and profiles.

## Install

Get the installer from **Releases**. It needs 64-bit Windows 10 or 11, and no administrator rights. It is not code-signed yet, so SmartScreen may show a warning; you can check the file against `SHA256SUMS.txt`.

Microsoft Office, or LibreOffice, gives the best results with Word, Excel and PowerPoint files. Without them ByFiles uses its own engine, which keeps the content and basic formatting.

## Known limits

- Documents to Excel needs one template per design. OCR can misread scans without noticing, so check the amounts before using them.
- Join, split and compare keep values and number formats, not formulas, colours or charts.
- PDF to Word rebuilds paragraphs, tables and pictures; complex layouts may need touching up.
- Sign places a picture of your signature. It is not a certificate-based digital signature.
- Crop hides the margins but keeps them in the file. Use Redact for private data.

## Build

You need Rust, Node 24 and the Visual Studio C++ tools.

```powershell
.\scripts\fetch-vendor.ps1
npm install
npm run tauri build
```

See [CONTRIBUTING.md](CONTRIBUTING.md) (in Spanish) for the code layout and tests, and [SECURITY.md](SECURITY.md) to report a vulnerability.

## License

The ByFiles code is under the [MIT License](LICENSE). It does not cover the ByLabs name and logo, which are trademarks of ByLabs.

ByFiles bundles [FFmpeg](https://ffmpeg.org) as a separate program under GPLv3. Third-party licences are in [vendor/licenses](vendor/licenses).
