# Yondaime PDF Syokunin (Rust + GPUI)

[日本語](README.md) | English

A Windows PDF page organizer and editor built with Rust + GPUI, succeeding the third-generation .NET / Avalonia application. It uses PDFium for fast previews and is distributed as a portable, offline-capable single EXE.

## Features

- Merge PDFs; extract, rotate, duplicate, reverse, delete, and drag-reorder pages
- Virtualized page grid, zoom preview, prefetch cache, page ranges, and odd/even selection
- Six UI languages: Japanese, English, Simplified Chinese, Traditional Chinese, Thai, and Spanish; initial language detection follows the Windows display language
- Light and dark themes, recent PDFs, and persisted window settings
- Preview PDF text, copy it to the clipboard, or save it as UTF-8 with BOM
- Extract embedded images as PNG, avoiding overwrites by numbering duplicate filenames
- AES-256 (V5/R6) encrypted and decrypted saves, with protection against unintentionally overwriting the source PDF
- Open the keyboard shortcut guide with `F1` or `?`
- Drag and drop files onto the app, or pass PDF paths as command-line arguments at launch

## Screenshots

| Light theme | Dark theme | Text extraction |
|---|---|---|
| ![Light theme editor](docs/images/editor-light.png) | ![Dark theme editor](docs/images/editor-dark.png) | ![Text extraction dialog](docs/images/text-extract-modal.png) |

## What changed from the third generation

The third-generation .NET / Avalonia app was rebuilt in Rust + GPUI, with PDFium rendering and a virtualized page grid. The Windows single EXE embeds the PDFium DLL, so the app can run without a network connection after distribution. GitHub Releases will carry version-specific change notes.

## Download and use

Get the Windows EXE from [GitHub Releases](https://github.com/dekunocode/yondaime-pdf-syokunin/releases). Open a PDF in the app, drag a PDF onto the EXE, or pass a path such as `Yondaime PDF Syokunin.exe "C:\path\to\document.pdf"`.

## Build from source

Requirements: Windows, the latest stable Rust toolchain, Visual Studio Build Tools with MSVC support, and PowerShell. The repository includes `native/pdfium.dll`.

```powershell
cargo test --locked
pwsh -NoProfile -File scripts/build-release.ps1
```

The executable is written to `dist\四代目PDF職人.exe`. Run `pwsh -NoProfile -File scripts/check-licenses.ps1` to audit dependency licenses.

## License

This application is licensed under the [MIT License](LICENSE). See [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) for dependency and bundled PDFium notices.
