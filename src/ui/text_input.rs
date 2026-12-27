use std::ops::Range;

use gpui::{
    AnyView, App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, Font, GlobalElementId, Hsla,
    KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    Pixels, Point, ShapedLine, SharedString, Style, TextRun, UTF16Selection, UnderlineStyle,
    Window, actions, div, fill, point, prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::ui::theme::Theme;

actions!(
    pdf_text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Paste,
        Cut,
        Copy,
        Submit,
        Escape,
        Tab,
        ShiftTab,
    ]
);

pub fn register_key_bindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("PdfTextInput")),
        KeyBinding::new("delete", Delete, Some("PdfTextInput")),
        KeyBinding::new("left", Left, Some("PdfTextInput")),
        KeyBinding::new("right", Right, Some("PdfTextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("PdfTextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("PdfTextInput")),
        KeyBinding::new("home", Home, Some("PdfTextInput")),
        KeyBinding::new("end", End, Some("PdfTextInput")),
        KeyBinding::new("ctrl-a", SelectAll, Some("PdfTextInput")),
        KeyBinding::new("ctrl-c", Copy, Some("PdfTextInput")),
        KeyBinding::new("ctrl-v", Paste, Some("PdfTextInput")),
        KeyBinding::new("ctrl-x", Cut, Some("PdfTextInput")),
        KeyBinding::new("enter", Submit, Some("PdfTextInput")),
        KeyBinding::new("escape", Escape, Some("PdfTextInput")),
        KeyBinding::new("tab", Tab, Some("PdfTextInput")),
        KeyBinding::new("shift-tab", ShiftTab, Some("PdfTextInput")),
    ]);
}

#[derive(Debug, Clone)]
pub enum TextInputEvent {
    Submit,
    Escape,
    FocusNext,
    FocusPrev,
    Changed,
}

pub struct TextInput {
    id: SharedString,
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    masked: bool,
    allow_mask_toggle: bool,
    tip_show_password: SharedString,
    tip_hide_password: SharedString,
    tooltip_font: Option<Font>,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    scroll_offset_x: Pixels,
    is_selecting: bool,
    theme: Theme,
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextInput {
    pub fn new(
        id: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        masked: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            id: id.into(),
            focus_handle: cx.focus_handle(),
            content: SharedString::default(),
            placeholder: placeholder.into(),
            masked,
            allow_mask_toggle: masked,
            tip_show_password: SharedString::default(),
            tip_hide_password: SharedString::default(),
            tooltip_font: None,
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            scroll_offset_x: px(0.0),
            is_selecting: false,
            theme,
        }
    }

    pub fn text(&self) -> &str {
        self.content.as_ref()
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    pub fn set_masked(&mut self, masked: bool, cx: &mut Context<Self>) {
        if self.masked != masked {
            self.masked = masked;
            self.scroll_offset_x = px(0.0);
            cx.notify();
        }
    }

    pub fn set_mask_toggle_tips(
        &mut self,
        show_tip: impl Into<SharedString>,
        hide_tip: impl Into<SharedString>,
        font: Font,
        cx: &mut Context<Self>,
    ) {
        self.tip_show_password = show_tip.into();
        self.tip_hide_password = hide_tip.into();
        self.tooltip_font = Some(font);
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.content = SharedString::default();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.scroll_offset_x = px(0.0);
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    pub fn set_text_silent(&mut self, text: &str, cx: &mut Context<Self>) {
        let len = text.len();
        self.content = SharedString::from(text.to_string());
        self.selected_range = len..len;
        self.selection_reversed = false;
        self.marked_range = None;
        self.scroll_offset_x = px(0.0);
        cx.notify();
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn prev_grapheme_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_grapheme_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let clamped = offset.min(self.content.len());
        self.selected_range = clamped..clamped;
        self.selection_reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let clamped = offset.min(self.content.len());
        if self.selection_reversed {
            self.selected_range.start = clamped;
        } else {
            self.selected_range.end = clamped;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        cx.notify();
    }

    fn offset_from_utf16(&self, utf16_offset: usize) -> usize {
        let mut utf8_off = 0;
        let mut utf16_acc = 0;
        for ch in self.content.chars() {
            if utf16_acc >= utf16_offset {
                break;
            }
            utf16_acc += ch.len_utf16();
            utf8_off += ch.len_utf8();
        }
        utf8_off
    }

    fn offset_to_utf16(&self, utf8_offset: usize) -> usize {
        let mut utf8_acc = 0;
        let mut utf16_acc = 0;
        for ch in self.content.chars() {
            if utf8_acc >= utf8_offset {
                break;
            }
            utf8_acc += ch.len_utf8();
            utf16_acc += ch.len_utf16();
        }
        utf16_acc
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }

    fn display_string_and_mapper(&self) -> (SharedString, Vec<(usize, usize)>) {
        if !self.masked {
            return (self.content.clone(), Vec::new());
        }

        // 各グラフェムの (real_byte_offset, display_byte_offset) を構築する
        const BULLET: &str = "●";
        let mut display = String::new();
        let mut map = Vec::new();
        for (real_idx, _) in self.content.grapheme_indices(true) {
            map.push((real_idx, display.len()));
            display.push_str(BULLET);
        }
        map.push((self.content.len(), display.len()));
        (display.into(), map)
    }

    fn index_for_mouse_position(&self, pos: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return self.content.len();
        };
        if pos.y < bounds.top() {
            return 0;
        }
        if pos.y > bounds.bottom() {
            return self.content.len();
        }
        let rel_x = pos.x - bounds.left() + self.scroll_offset_x;
        let disp_idx = line.closest_index_for_x(rel_x);
        if !self.masked {
            disp_idx.min(self.content.len())
        } else {
            let (_, map) = self.display_string_and_mapper();
            display_to_real(&map, disp_idx)
        }
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.prev_grapheme_boundary(self.cursor_offset());
            self.select_to(prev, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_grapheme_boundary(self.cursor_offset());
            self.select_to(next, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.prev_grapheme_boundary(self.cursor_offset());
            self.move_to(prev, cx);
        } else {
            self.move_to(self.selected_range.start, cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_grapheme_boundary(self.cursor_offset());
            self.move_to(next, cx);
        } else {
            self.move_to(self.selected_range.end, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        let prev = self.prev_grapheme_boundary(self.cursor_offset());
        self.select_to(prev, cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        let next = self.next_grapheme_boundary(self.cursor_offset());
        self.select_to(next, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), cx);
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if self.masked || self.selected_range.is_empty() {
            return;
        }
        let slice = &self.content[self.selected_range.clone()];
        cx.write_to_clipboard(ClipboardItem::new_string(slice.to_string()));
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if self.masked || self.selected_range.is_empty() {
            return;
        }
        let slice = self.content[self.selected_range.clone()].to_string();
        cx.write_to_clipboard(ClipboardItem::new_string(slice));
        self.replace_text_in_range(None, "", window, cx);
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let single_line = text.replace(['\r', '\n'], "");
            self.replace_text_in_range(None, &single_line, window, cx);
        }
    }

    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() {
            return;
        }
        cx.emit(TextInputEvent::Submit);
    }

    fn escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() {
            return;
        }
        cx.emit(TextInputEvent::Escape);
    }

    fn tab(&mut self, _: &Tab, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextInputEvent::FocusNext);
    }

    fn shift_tab(&mut self, _: &ShiftTab, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextInputEvent::FocusPrev);
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        self.is_selecting = true;
        let idx = self.index_for_mouse_position(event.position);
        if event.modifiers.shift {
            self.select_to(idx, cx);
        } else {
            self.move_to(idx, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            let idx = self.index_for_mouse_position(event.position);
            self.select_to(idx, cx);
        }
    }
}

fn real_to_display(map: &[(usize, usize)], real_off: usize) -> usize {
    for &(r, d) in map.iter().rev() {
        if real_off >= r {
            return d;
        }
    }
    0
}

fn display_to_real(map: &[(usize, usize)], disp_off: usize) -> usize {
    let mut best = (0, usize::MAX);
    for &(r, d) in map {
        let diff = d.abs_diff(disp_off);
        if diff <= best.1 {
            best = (r, diff);
        }
    }
    best.0
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());

        let clean = new_text.replace(['\r', '\n'], "");
        let mut updated = String::with_capacity(self.content.len() + clean.len());
        updated.push_str(&self.content[..range.start]);
        updated.push_str(&clean);
        updated.push_str(&self.content[range.end..]);

        let cursor = range.start + clean.len();
        self.content = updated.into();
        self.selected_range = cursor..cursor;
        self.selection_reversed = false;
        self.marked_range = None;

        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());

        let mut updated = String::with_capacity(self.content.len() + new_text.len());
        updated.push_str(&self.content[..range.start]);
        updated.push_str(new_text);
        updated.push_str(&self.content[range.end..]);

        self.content = updated.into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|r| {
                let start = range.start + self.offset_from_utf16_in_str(new_text, r.start);
                let end = range.start + self.offset_from_utf16_in_str(new_text, r.end);
                start..end
            })
            .unwrap_or_else(|| {
                let c = range.start + new_text.len();
                c..c
            });
        self.selection_reversed = false;
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.last_layout.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        let (start_x, end_x) = if self.masked {
            let (_, map) = self.display_string_and_mapper();
            (
                line.x_for_index(real_to_display(&map, range.start)),
                line.x_for_index(real_to_display(&map, range.end)),
            )
        } else {
            (line.x_for_index(range.start), line.x_for_index(range.end))
        };
        Some(Bounds::from_corners(
            point(bounds.left() + start_x - self.scroll_offset_x, bounds.top()),
            point(bounds.left() + end_x - self.scroll_offset_x, bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let utf8_idx = self.index_for_mouse_position(point);
        Some(self.offset_to_utf16(utf8_idx))
    }
}

impl TextInput {
    fn offset_from_utf16_in_str(&self, s: &str, utf16_off: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for ch in s.chars() {
            if utf16 >= utf16_off {
                break;
            }
            utf16 += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        utf8
    }
}

struct InputTextElement {
    input: Entity<TextInput>,
    accent: Hsla,
    selection_bg: Hsla,
    placeholder_color: Hsla,
}

struct InputPrepaint {
    line: Option<ShapedLine>,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
    scroll_offset_x: Pixels,
}

impl Element for InputTextElement {
    type RequestLayoutState = ();
    type PrepaintState = InputPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let is_empty = input.content.is_empty();
        let masked = input.masked;
        let (masked_disp, map) = input.display_string_and_mapper();
        let selected_range = input.selected_range.clone();
        let cursor_real = input.cursor_offset();
        let marked_range = input.marked_range.clone();
        let mut scroll_x = input.scroll_offset_x;

        let style = window.text_style();
        let (display_text, text_color) = if is_empty {
            (input.placeholder.clone(), self.placeholder_color)
        } else {
            (masked_disp, style.color)
        };

        let base_run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };

        let runs = if !is_empty && !masked && let Some(mk) = marked_range {
            vec![
                TextRun {
                    len: mk.start,
                    ..base_run.clone()
                },
                TextRun {
                    len: mk.end.saturating_sub(mk.start),
                    underline: Some(UnderlineStyle {
                        color: Some(self.accent),
                        thickness: px(1.5),
                        wavy: false,
                    }),
                    ..base_run.clone()
                },
                TextRun {
                    len: display_text.len().saturating_sub(mk.end),
                    ..base_run
                },
            ]
            .into_iter()
            .filter(|r| r.len > 0)
            .collect()
        } else {
            vec![base_run]
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        let cursor_disp = if masked {
            real_to_display(&map, cursor_real)
        } else {
            cursor_real
        };
        let avail_w = (bounds.size.width - px(2.0)).max(px(1.0));
        let cursor_x = if is_empty {
            px(0.0)
        } else {
            line.x_for_index(cursor_disp)
        };

        if is_empty {
            scroll_x = px(0.0);
        } else {
            if cursor_x - scroll_x > avail_w {
                scroll_x = cursor_x - avail_w;
            }
            if cursor_x < scroll_x {
                scroll_x = cursor_x;
            }
            if scroll_x < px(0.0) {
                scroll_x = px(0.0);
            }
        }

        let (selection, cursor) = if selected_range.is_empty() {
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(bounds.left() + cursor_x - scroll_x, bounds.top() + px(4.0)),
                        size(
                            px(2.0),
                            (bounds.bottom() - bounds.top() - px(8.0)).max(px(14.0)),
                        ),
                    ),
                    self.accent,
                )),
            )
        } else {
            let (sel_s, sel_e) = if masked {
                (
                    real_to_display(&map, selected_range.start),
                    real_to_display(&map, selected_range.end),
                )
            } else {
                (selected_range.start, selected_range.end)
            };
            let sel_left = (bounds.left() + line.x_for_index(sel_s) - scroll_x).max(bounds.left());
            let sel_right =
                (bounds.left() + line.x_for_index(sel_e) - scroll_x).min(bounds.right());
            (
                Some(fill(
                    Bounds::from_corners(
                        point(sel_left, bounds.top() + px(1.0)),
                        point(sel_right.max(sel_left), bounds.bottom() - px(1.0)),
                    ),
                    self.selection_bg,
                )),
                None,
            )
        };

        InputPrepaint {
            line: Some(line),
            cursor,
            selection,
            scroll_offset_x: scroll_x,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );

        let scroll_x = prepaint.scroll_offset_x;
        let line = prepaint.line.take().unwrap();

        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            if let Some(sel) = prepaint.selection.take() {
                window.paint_quad(sel);
            }
            let _ = line.paint(
                point(bounds.origin.x - scroll_x, bounds.origin.y),
                window.line_height(),
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            );
            if focus_handle.is_focused(window) && let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        });

        self.input.update(cx, |input, _| {
            input.last_layout = Some(line);
            input.last_bounds = Some(bounds);
            input.scroll_offset_x = scroll_x;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        let border_color = if focused {
            self.theme.accent
        } else {
            self.theme.border_subtle
        };

        let allow_toggle = self.allow_mask_toggle;
        let is_masked = self.masked;
        let toggle_id = SharedString::from(format!("{}-mask-toggle", self.id));
        let t = self.theme;

        div()
            .id(self.id.clone())
            .key_context("PdfTextInput")
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .w_full()
            .h(px(38.0))
            .pl(px(10.0))
            .pr(if allow_toggle { px(6.0) } else { px(10.0) })
            .flex()
            .items_center()
            .gap(px(4.0))
            .bg(self.theme.bg)
            .border_1()
            .border_color(border_color)
            .rounded(px(6.0))
            .overflow_hidden()
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(Self::tab))
            .on_action(cx.listener(Self::shift_tab))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .text_size(px(13.0))
            .line_height(px(26.0))
            .text_color(self.theme.text_primary)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(InputTextElement {
                        input: cx.entity(),
                        accent: self.theme.accent,
                        selection_bg: self.theme.selection_bg,
                        placeholder_color: self.theme.text_muted,
                    }),
            )
            .when(allow_toggle, |el| {
                let tip_text = if is_masked {
                    self.tip_show_password.clone()
                } else {
                    self.tip_hide_password.clone()
                };
                let tip_font = self.tooltip_font.clone();
                let mut btn = div()
                    .id(toggle_id)
                    .flex_shrink_0()
                    .h(px(24.0))
                    .px(px(6.0))
                    .rounded(px(4.0))
                    .bg(t.card_bg)
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(10.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(if is_masked { t.text_muted } else { t.accent })
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.set_masked(!this.masked, cx);
                    }));
                if !tip_text.is_empty() {
                    btn = btn.tooltip(move |_, cx| -> AnyView {
                        let txt = tip_text.clone();
                        let font = tip_font.clone();
                        cx.new(move |_| SimpleInputTooltip {
                            text: txt,
                            theme: t,
                            font,
                        })
                        .into()
                    });
                }
                el.child(btn.child(if is_masked { "Abc" } else { "•••" }))
            })
    }
}

struct SimpleInputTooltip {
    text: SharedString,
    theme: Theme,
    font: Option<Font>,
}

impl Render for SimpleInputTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let mut el = div()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(5.0))
            .bg(t.card_elevated)
            .border_1()
            .border_color(t.border_subtle)
            .shadow_md()
            .text_size(px(11.0))
            .text_color(t.text_primary);
        if let Some(font) = &self.font {
            el = el.font(font.clone());
        }
        el.child(self.text.clone())
    }
}
