use gpui::{Hsla, rgb, rgba};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    #[serde(rename = "dark")]
    Dark,
    #[serde(rename = "light")]
    Light,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn to_theme(self) -> Theme {
        match self {
            Self::Dark => Theme::dark(),
            Self::Light => Theme::light(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub is_dark: bool,
    pub bg: Hsla,
    pub bar_bg: Hsla,
    pub panel_bg: Hsla,
    pub card_bg: Hsla,
    pub card_elevated: Hsla,
    pub card_hover: Hsla,
    pub border: Hsla,
    pub border_subtle: Hsla,
    pub border_hover: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_soft: Hsla,
    pub accent_text: Hsla,
    pub drop_line: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub danger: Hsla,
    pub danger_bg: Hsla,
    pub warning: Hsla,
    pub success: Hsla,
    pub toast_bg: Hsla,
    pub overlay_bg: Hsla,
    pub selection_bg: Hsla,
    pub source_palette: [Hsla; 6],
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            bg: rgb(0x17181a).into(),
            bar_bg: rgb(0x191a1d).into(),
            panel_bg: rgb(0x1c1d20).into(),
            card_bg: rgb(0x212226).into(),
            card_elevated: rgb(0x292a2d).into(),
            card_hover: rgb(0x2e3035).into(),
            border: rgb(0x3a3b3f).into(),
            border_subtle: rgb(0x4a4b50).into(),
            border_hover: rgb(0x7c7d82).into(),
            accent: rgb(0x48b5f5).into(),
            accent_hover: rgb(0x64b5f6).into(),
            accent_soft: rgba(0x48b5f528).into(),
            accent_text: rgb(0x0b1520).into(),
            drop_line: rgb(0x48b5f5).into(),
            text_primary: rgb(0xf1f5f9).into(),
            text_secondary: rgb(0xcbd5e1).into(),
            text_muted: rgb(0x94a3b8).into(),
            danger: rgb(0xff8a80).into(),
            danger_bg: rgba(0xff8a8020).into(),
            warning: rgb(0xffcc80).into(),
            success: rgb(0x73d5a2).into(),
            toast_bg: rgba(0x3b3c40eb).into(),
            overlay_bg: rgba(0x101113b8).into(),
            selection_bg: rgba(0x48b5f548).into(),
            source_palette: [
                rgb(0x48b5f5).into(),
                rgb(0x52c496).into(),
                rgb(0xf0b35a).into(),
                rgb(0xa78bfa).into(),
                rgb(0xf472b6).into(),
                rgb(0x2dd4bf).into(),
            ],
        }
    }

    /// WCAG AA (4.5:1 以上) の文字・ボタン・警告コントラストを確保したライトテーマ。
    pub fn light() -> Self {
        Self {
            is_dark: false,
            bg: rgb(0xf1f5f9).into(),
            bar_bg: rgb(0xe2e8f0).into(),
            panel_bg: rgb(0xf8fafc).into(),
            card_bg: rgb(0xffffff).into(),
            card_elevated: rgb(0xeef2f6).into(),
            card_hover: rgb(0xe2e8f0).into(),
            border: rgb(0xcbd5e1).into(),
            border_subtle: rgb(0x94a3b8).into(),
            border_hover: rgb(0x475569).into(),
            accent: rgb(0x0284c7).into(),
            accent_hover: rgb(0x0369a1).into(),
            accent_soft: rgba(0x0284c720).into(),
            accent_text: rgb(0xffffff).into(),
            drop_line: rgb(0x0284c7).into(),
            text_primary: rgb(0x0f172a).into(),
            text_secondary: rgb(0x334155).into(),
            text_muted: rgb(0x475569).into(),
            danger: rgb(0xb91c1c).into(),
            danger_bg: rgba(0xdc262618).into(),
            warning: rgb(0xb45309).into(),
            success: rgb(0x15803d).into(),
            toast_bg: rgba(0xfffffffa).into(),
            overlay_bg: rgba(0x0f172a80).into(),
            selection_bg: rgba(0x0284c736).into(),
            source_palette: [
                rgb(0x0284c7).into(),
                rgb(0x059669).into(),
                rgb(0xd97706).into(),
                rgb(0x7c3aed).into(),
                rgb(0xdb2777).into(),
                rgb(0x0d9488).into(),
            ],
        }
    }

    pub fn source_color(&self, index: usize) -> Hsla {
        self.source_palette[index % self.source_palette.len()]
    }
}
