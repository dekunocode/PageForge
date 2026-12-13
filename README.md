# 四代目PDF職人 (Rust + GPUI)

三代目PDF職人 (C# / WPF) の機能を Rust + GPUI で再構築した Windows 用ポータブル単一 EXE アプリです。

## 主な機能

- PDF の結合、ページ抽出、回転、ドラッグ＆ドロップ並べ替え、削除
- テキスト抽出（UTF-8 BOM 付き）、埋め込み画像抽出（PNG）
- AES-256 (V5/R6) パスワード暗号化保存および復号保存
- PDFium による高速サムネイル描画・ズーム表示
- Undo / Redo、最近使ったファイル履歴、外部 PDF のドラッグ＆ドロップ
- 6 言語 UI 対応（日本語 / English / 简体中文 / 繁體中文 / ไทย / Español）。初回起動時は Windows の表示言語から自動判定し、右上の言語ボタンからいつでも切り替え可能

## ビルド

```powershell
cargo test
pwsh -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-release.ps1
```

`dist\四代目PDF職人.exe` が生成されます。`pdfium.dll` を圧縮して実行ファイルへ内包しているため、単一ファイルのまま動作します。
