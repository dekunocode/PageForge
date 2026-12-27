# PageForge (Rust + GPUI)

[日本語](README.md) | [English](README.en.md) | 简体中文

**PageForge**（原名：**四代目PDF職人 / Yondaime PDF Syokunin**）是一款使用 Rust + GPUI 构建的快速、离线 Windows PDF 页面整理与编辑工具。应用内置 PDFium 实现流畅预览，并以无需联网的绿色单文件 EXE 形式分发。

> **旧版用户说明（自动迁移设置）**  
> 从 v4.1.0 起，应用名称由 **四代目PDF職人** 更改为 **PageForge**。首次启动时，若检测到旧版配置文件（如 `%LOCALAPPDATA%\四代目PDF職人\settings.json`），PageForge 会自动将最近文件、界面语言、主题和窗口位置迁移到 `%LOCALAPPDATA%\PageForge\settings.json`，并保留原文件作为备份。

## 主要功能

v4.3.0 新增 6 项 UX 优化，让日常 PDF 整理更快速、更直观。

- **缩略图间剪刀分割线**：悬停或点击页面卡片之间的缝隙即可设置／取消分割点并批量分割导出
- **外部 PDF 缝隙直接拖放插入**：将其他 PDF 直接拖放到任意两页之间插入，并实时显示插入位置横幅
- **空白页／方向异常自动检测与批量处理**：自动以徽章标记疑似空白页与方向不一致页面，支持一键批量删除或批量旋转 90° 修正
- **`Ctrl+K` 命令面板**：通过键盘搜索并快速执行各项操作或切换语言（也可点击工具栏 `>_` 按钮打开）
- **资源管理器「发送到 (SendTo)」注册／取消**：在设置界面或命令面板中一键注册或移除右键「发送到」快捷方式
- **首次启动示例 PDF 试用**：在空界面点击「使用示例 PDF 试用」，自动生成并打开包含空白页与横向页的 5 页演示 PDF

### 其他功能

- 合并多个 PDF；提取、旋转、复制、反转、删除及拖拽重排页面
- 虚拟化页面网格、放大预览、预读取缓存、页码范围选择与奇偶页选择
- 页面卡片悬停快捷操作、右键上下文菜单、多选浮动操作栏以及可折叠 36px 检查器边栏
- `Ctrl+F` 跨页全文搜索（带匹配计数徽章）
- 6 种界面语言（日语、英语、简体中文、繁体中文、泰语、西班牙语），首次启动自动匹配 Windows 显示语言
- 浅色／深色主题、最近打开记录与窗口位置持久化
- PDF 文本预览、复制到剪贴板以及带 UTF-8 BOM 的文本导出
- 提取嵌入图像为 PNG，同名文件自动编号以避免覆盖
- AES-256 (V5/R6) 加密／解密保存，并防止意外覆盖源 PDF 文件
- 按 `F1` 或 `?` 查看快捷键列表
- 支持将 PDF 拖拽到应用窗口，或通过命令行参数直接打开

## 界面截图

| 浅色主题 | 深色主题 | 命令面板 (`Ctrl+K`) | 文本提取 |
|---|---|---|---|
| ![浅色主题编辑界面](docs/images/editor-light.png) | ![深色主题编辑界面](docs/images/editor-dark.png) | ![命令面板](docs/images/command-palette.png) | ![文本提取弹窗](docs/images/text-extract-modal.png) |

## 下载与使用

请从 [GitHub Releases](https://github.com/dekunocode/yondaime-pdf-syokunin/releases) 或固定最新版链接 [PageForge-win-x64.zip](https://github.com/dekunocode/yondaime-pdf-syokunin/releases/latest/download/PageForge-win-x64.zip) 下载 Windows 版本。解压后运行 `PageForge.exe`，可将 PDF 拖拽到程序图标上，或通过命令行 `PageForge.exe "C:\path\to\document.pdf"` 打开。

## 从源码构建

需要 Windows、最新稳定版 Rust 工具链、支持 MSVC 的 Visual Studio Build Tools 以及 PowerShell。仓库已内置 `native/pdfium.dll`。

```powershell
cargo test --locked
pwsh -NoProfile -File scripts/build-release.ps1
```

构建产物位于 `dist\PageForge.exe`、`dist\PageForge-win-x64.zip` 和 `dist\PageForge-win-x64.zip.sha256`。如需审计依赖许可证，请运行 `pwsh -NoProfile -File scripts/check-licenses.ps1`。

## 许可证

本应用采用 [MIT License](LICENSE) 开源许可。依赖项与内置 PDFium DLL 的第三方声明请见 [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt)。
