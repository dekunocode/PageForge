# PageForge (Rust + GPUI)

日本語 | [English](README.en.md) | [简体中文](README.zh-CN.md)

**PageForge**（旧称：**四代目PDF職人** / *Yondaime PDF Syokunin*）は、Rust + GPUI 製の高速・オフライン対応 Windows 向け PDF ページ編集・整理アプリです。PDFium を使った高速プレビューと、ネットワーク接続不要で使えるポータブル単一 EXE を提供します。

> **既存ユーザーの方へ（設定の自動引き継ぎ）**  
> v4.1.0 よりアプリ名を **四代目PDF職人** から **PageForge** へ刷新しました。初回起動時に従来の設定フォルダ（`%LOCALAPPDATA%\四代目PDF職人\settings.json` 等）が存在する場合、最近使ったファイル・表示言語・テーマ・ウィンドウ位置などの設定を `%LOCALAPPDATA%\PageForge\settings.json` へ自動で引き継ぎます（旧設定ファイルはバックアップとしてそのまま残ります）。

## 主な機能

v4.2.0 では UI/UX を刷新し、ホバー操作・フローティングバー・全文検索・コマンドパレットなどを備えた高速ワークフローを実現しました。

- PDF の結合、ページ抽出、回転、複製、順序反転、削除、ドラッグ＆ドロップによる並べ替え
- ページ間への外部 PDF ドラッグ＆ドロップ挿入と、ハサミ分割ポイントによる一括書き出し
- 仮想化グリッド、拡大プレビュー、先読みキャッシュ、ページ範囲指定、奇数・偶数選択
- カード上のホバークイック操作、右クリックメニュー、複数選択時のフローティング選択バー、折りたたみ可能な 36px インスペクタレール
- `Ctrl+F` によるページ横断の全文検索（一致バッジ表示）と `Ctrl+K` コマンドパレット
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

## ダウンロードと使い方

[GitHub Releases](https://github.com/dekunocode/yondaime-pdf-syokunin/releases) または最新版固定リンク [PageForge-win-x64.zip](https://github.com/dekunocode/yondaime-pdf-syokunin/releases/latest/download/PageForge-win-x64.zip) から Windows 版を取得してください。展開した `PageForge.exe` を起動して PDF を開くか、PDF ファイルを EXE にドラッグ＆ドロップします。コマンドラインからは `PageForge.exe "C:\path\to\document.pdf"` のように PDF パスを渡せます。

## ソースからビルド

必要環境は Windows、最新安定版 Rust toolchain、MSVC 対応の Visual Studio Build Tools、PowerShell です。リポジトリに同梱の `native/pdfium.dll` を利用します。

```powershell
cargo test --locked
pwsh -NoProfile -File scripts/build-release.ps1
```

生成物は `dist\PageForge.exe`、`dist\PageForge-win-x64.zip`、`dist\PageForge-win-x64.zip.sha256` です。依存ライセンスを検証するには `pwsh -NoProfile -File scripts/check-licenses.ps1` を実行してください。

## ライセンス

本アプリケーションのライセンスは [MIT License](LICENSE) です。依存クレートと同梱 PDFium DLL の通知については [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) を参照してください。
