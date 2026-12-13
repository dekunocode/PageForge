# 四代目PDF職人 (Rust + GPUI)

日本語 | [English](README.en.md)

三代目PDF職人（.NET / Avalonia）の後継となる、Rust + GPUI 製の Windows 向け PDF ページ編集・整理アプリです。PDFium を使った高速プレビューと、オフラインで使えるポータブル単一 EXE を提供します。

## 主な機能

- PDF の結合、ページ抽出、回転、複製、順序反転、削除、ドラッグ＆ドロップによる並べ替え
- 仮想化グリッド、拡大プレビュー、先読みキャッシュ、ページ範囲指定、奇数・偶数選択
- 6 言語 UI（日本語、英語、簡体字中国語、繁体字中国語、タイ語、スペイン語）と Windows 表示言語による初回言語判定
- ライト／ダークテーマ、最近使った PDF、ウィンドウ設定の保存
- PDF テキストのプレビュー、クリップボードへのコピー、UTF-8 BOM 付きファイル保存
- 埋め込み画像の PNG 抽出と、同名ファイルの自動採番による上書き回避
- AES-256 (V5/R6) 暗号化保存と復号保存、元 PDF への意図しない上書き保護
- `F1` または `?` からキーボードショートカット一覧を表示
- ファイルをアプリへドラッグ＆ドロップ、または起動時に PDF のパスを CLI 引数として指定

## スクリーンショット

| ライトテーマ | ダークテーマ | テキスト抽出 |
|---|---|---|
| ![ライトテーマの編集画面](docs/images/editor-light.png) | ![ダークテーマの編集画面](docs/images/editor-dark.png) | ![テキスト抽出ダイアログ](docs/images/text-extract-modal.png) |

## 三代目からの進化

三代目（.NET / Avalonia）を Rust + GPUI で再構築し、PDFium によるページ描画と仮想化グリッドを採用しました。Windows 向けの単一 EXE に PDFium DLL を内包するため、配布後はネットワーク接続なしで利用できます。機能と操作方法は上記の通りで、Rust 版の詳細な変更履歴は GitHub Releases で公開します。

## ダウンロードと使い方

[GitHub Releases](https://github.com/dekunocode/yondaime-pdf-syokunin/releases) から Windows 用 EXE を取得してください。EXE を起動して PDF を開くか、PDF ファイルを EXE にドラッグ＆ドロップします。コマンドラインからは `四代目PDF職人.exe "C:\path\to\document.pdf"` のように PDF パスを渡せます。

## ソースからビルド

必要環境は Windows、最新安定版 Rust toolchain、MSVC 対応の Visual Studio Build Tools、PowerShell です。リポジトリに同梱の `native/pdfium.dll` を利用します。

```powershell
cargo test --locked
pwsh -NoProfile -File scripts/build-release.ps1
```

生成物は `dist\四代目PDF職人.exe` です。依存ライセンスを検証するには `pwsh -NoProfile -File scripts/check-licenses.ps1` を実行してください。

## ライセンス

本アプリケーションのライセンスは [MIT License](LICENSE) です。依存クレートと同梱 PDFium DLL の通知については [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) を参照してください。
