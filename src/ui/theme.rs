use gpui::{Hsla, rgb, rgba};

#[derive(Debug, Clone, Copy)]
pub struct Theme {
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
}

impl Theme {
    pub fn dark() -> Self {
        Self {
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
        }
    }
}
