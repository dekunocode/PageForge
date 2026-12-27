# PageForge (Rust + GPUI)

[日本語](README.md) | English | [简体中文](README.zh-CN.md)

**PageForge** (formerly **四代目PDF職人 / Yondaime PDF Syokunin**) is a fast, offline Windows PDF page organizer and editor built with Rust + GPUI. It uses PDFium for responsive page rendering and ships as a portable single EXE with no network access required.

> **Note for existing users (automatic settings migration)**  
> Starting with v4.1.0, *四代目PDF職人 / Yondaime PDF Syokunin* has been renamed to **PageForge**. On first launch, if a legacy settings file exists (such as `%LOCALAPPDATA%\四代目PDF職人\settings.json`), PageForge automatically migrates your recent files, language, theme, and window preferences to `%LOCALAPPDATA%\PageForge\settings.json` while keeping the legacy file intact as a backup.

## Features

v4.3.0 adds six UX enhancements to make everyday PDF organization faster and more intuitive.

- **Between-thumbnail scissor split lines**: Hover or click the gap between cards to toggle split points and run batch split exports
- **Direct gap drop insertion**: Drag and drop external PDFs straight into any gap between pages with a live insertion-position banner
- **Automatic blank / orientation check & bulk actions**: Automatically flags blank-page candidates and mismatched orientations with badges, offering one-click bulk delete or bulk 90° rotation
- **`Ctrl+K` command palette**: Search and run actions or switch languages quickly from the keyboard (also accessible via the `>_` toolbar button)
- **Explorer "Send to" (SendTo) integration**: Register or unregister PageForge in Windows Explorer's right-click "Send to" menu from Settings or the command palette
- **Sample PDF trial on first launch**: Click "Try sample PDF" on the empty screen to generate and open a 5-page demo PDF containing a blank page and a landscape page

### Core capabilities

- Merge PDFs; extract, rotate, duplicate, reverse, delete, and drag-reorder pages
- Virtualized page grid, zoom preview, prefetch cache, page ranges, and odd/even selection
- Card hover quick actions, right-click context menu, multi-selection floating action bar, and collapsible 36px inspector rail
- `Ctrl+F` full-text search across pages with match badges
- Six UI languages: Japanese, English, Simplified Chinese, Traditional Chinese, Thai, and Spanish; initial language detection follows the Windows display language
- Light and dark themes, recent PDFs, and persisted window settings
- Preview PDF text, copy it to the clipboard, or save it as UTF-8 with BOM
- Extract embedded images as PNG, avoiding overwrites by numbering duplicate filenames
- AES-256 (V5/R6) encrypted and decrypted saves, with protection against unintentionally overwriting the source PDF
- Open the keyboard shortcut guide with `F1` or `?`
- Drag and drop files onto the app, or pass PDF paths as command-line arguments at launch

## Screenshots

| Light theme | Dark theme | Command palette (`Ctrl+K`) | Text extraction |
|---|---|---|---|
| ![Light theme editor](docs/images/editor-light.png) | ![Dark theme editor](docs/images/editor-dark.png) | ![Command palette](docs/images/command-palette.png) | ![Text extraction dialog](docs/images/text-extract-modal.png) |

## Download and use

Get the latest Windows build from [GitHub Releases](https://github.com/dekunocode/yondaime-pdf-syokunin/releases) or via the permanent archive URL [PageForge-win-x64.zip](https://github.com/dekunocode/yondaime-pdf-syokunin/releases/latest/download/PageForge-win-x64.zip). Extract and run `PageForge.exe`, drag a PDF onto the EXE, or pass a path such as `PageForge.exe "C:\path\to\document.pdf"`.

## Build from source

Requirements: Windows, the latest stable Rust toolchain, Visual Studio Build Tools with MSVC support, and PowerShell. The repository includes `native/pdfium.dll`.

```powershell
cargo test --locked
pwsh -NoProfile -File scripts/build-release.ps1
```

Outputs are written to `dist\PageForge.exe`, `dist\PageForge-win-x64.zip`, and `dist\PageForge-win-x64.zip.sha256`. Run `pwsh -NoProfile -File scripts/check-licenses.ps1` to audit dependency licenses.

## License

This application is licensed under the [MIT License](LICENSE). See [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) for dependency and bundled PDFium notices.
