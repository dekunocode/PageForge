use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;

use async_channel::Sender;
use gpui::{
    AnyView, App, Context, DragMoveEvent, Entity, ExternalPaths, FocusHandle, Focusable, Font,
    FontWeight, KeyBinding, MouseButton, ObjectFit, RenderImage, ScrollDelta, ScrollEvent,
    SharedString, Subscription, Task, Window, actions, div, img, prelude::*, px,
};
use image::Frame;
use smallvec::SmallVec;

use crate::i18n::Language;
use crate::model::{
    EditablePage, PageSpec, PageState, RawThumbnail, RecentPdfItem, SourceFileItem,
    WorkspaceSnapshot, normalize_rotation,
};
use crate::pdf::worker::{PdfWorker, WorkerCommand, WorkerEvent};
use crate::recent::{RecentFilesStore, strip_verbatim_prefix};
use crate::ui::text_input::{TextInput, TextInputEvent};
use crate::ui::theme::Theme;
use crate::win32::{
    HwndHandle, apply_window_icon, confirm_dialog_async, extract_hwnd, show_error_dialog_async,
    show_warning_dialog_async,
};

static APP_ICON_PNG: &[u8] = include_bytes!("../../assets/app-icon.png");

const PREVIEW_MAX_DIM_PX: i32 = 1800;

actions!(
    pdf_workspace,
    [
        NewWorkspace,
        OpenFiles,
        AddFiles,
        SavePdf,
        UndoAction,
        RedoAction,
        DeleteSelected,
        SelectAllPages,
        ClearSelection,
        SelectPrevPage,
        SelectNextPage,
        ExtendSelectPrevPage,
        ExtendSelectNextPage,
        SelectFirstPage,
        SelectLastPage,
        MovePrevAction,
        MoveNextAction,
        RotateLeftAction,
        RotateRightAction,
        ZoomInAction,
        ZoomOutAction,
        ResetZoomAction,
        OpenPreviewAction,
    ]
);

pub fn register_workspace_key_bindings(cx: &mut App) {
    let ctx = Some("PdfWorkspace && !PdfTextInput");
    cx.bind_keys([
        KeyBinding::new("ctrl-n", NewWorkspace, ctx),
        KeyBinding::new("ctrl-o", OpenFiles, ctx),
        KeyBinding::new("ctrl-shift-o", AddFiles, ctx),
        KeyBinding::new("ctrl-s", SavePdf, ctx),
        KeyBinding::new("ctrl-z", UndoAction, ctx),
        KeyBinding::new("ctrl-y", RedoAction, ctx),
        KeyBinding::new("ctrl-shift-z", RedoAction, ctx),
        KeyBinding::new("delete", DeleteSelected, ctx),
        KeyBinding::new("backspace", DeleteSelected, ctx),
        KeyBinding::new("ctrl-a", SelectAllPages, ctx),
        KeyBinding::new("escape", ClearSelection, ctx),
        KeyBinding::new("left", SelectPrevPage, ctx),
        KeyBinding::new("right", SelectNextPage, ctx),
        KeyBinding::new("shift-left", ExtendSelectPrevPage, ctx),
        KeyBinding::new("shift-right", ExtendSelectNextPage, ctx),
        KeyBinding::new("home", SelectFirstPage, ctx),
        KeyBinding::new("end", SelectLastPage, ctx),
        KeyBinding::new("alt-left", MovePrevAction, ctx),
        KeyBinding::new("ctrl-left", MovePrevAction, ctx),
        KeyBinding::new("alt-right", MoveNextAction, ctx),
        KeyBinding::new("ctrl-right", MoveNextAction, ctx),
        KeyBinding::new("l", RotateLeftAction, ctx),
        KeyBinding::new("shift-r", RotateLeftAction, ctx),
        KeyBinding::new("r", RotateRightAction, ctx),
        KeyBinding::new("ctrl-=", ZoomInAction, ctx),
        KeyBinding::new("ctrl-+", ZoomInAction, ctx),
        KeyBinding::new("ctrl-shift-=", ZoomInAction, ctx),
        KeyBinding::new("ctrl--", ZoomOutAction, ctx),
        KeyBinding::new("ctrl-0", ResetZoomAction, ctx),
        KeyBinding::new("space", OpenPreviewAction, ctx),
        KeyBinding::new("enter", OpenPreviewAction, ctx),
    ]);
}

#[derive(Clone)]
struct DraggedPage {
    index: usize,
    page_number: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DropIndicator {
    Before(usize),
    After(usize),
}

struct DragPreviewView {
    label: String,
    theme: Theme,
    font: Font,
}

impl Render for DragPreviewView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .font(self.font.clone())
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(6.0))
            .bg(self.theme.card_elevated)
            .border_1()
            .border_color(self.theme.accent)
            .text_size(px(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.theme.text_primary)
            .child(self.label.clone())
    }
}

struct TooltipView {
    text: SharedString,
    shortcut: Option<SharedString>,
    theme: Theme,
    font: Font,
}

impl Render for TooltipView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        div()
            .font(self.font.clone())
            .px(px(9.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .bg(t.card_elevated)
            .border_1()
            .border_color(t.border_subtle)
            .shadow_md()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(t.text_primary)
                    .child(self.text.clone()),
            )
            .children(self.shortcut.clone().map(|sc| {
                div()
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(4.0))
                    .bg(t.bg)
                    .border_1()
                    .border_color(t.border)
                    .text_size(px(10.0))
                    .text_color(t.text_muted)
                    .child(sc)
            }))
    }
}

fn build_tooltip(
    text: impl Into<SharedString>,
    shortcut: Option<&'static str>,
    theme: Theme,
    font: Font,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    let shortcut = shortcut.map(SharedString::from);
    move |_, cx| {
        cx.new(|_| TooltipView {
            text: text.clone(),
            shortcut: shortcut.clone(),
            theme,
            font: font.clone(),
        })
        .into()
    }
}

struct PasswordPromptState {
    file_name: String,
    is_retry: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum PreviewZoomMode {
    Fit,
    Scale(f32),
}

struct PreviewState {
    page_index: usize,
    page_id: u64,
    preview_id: u64,
    cancel: Arc<AtomicBool>,
    is_loading_hd: bool,
    raw_hd: Option<RawThumbnail>,
    hd_image: Option<Arc<RenderImage>>,
    zoom_mode: PreviewZoomMode,
}

pub struct MainView {
    focus_handle: FocusHandle,
    theme: Theme,
    app_icon: Option<Arc<RenderImage>>,
    main_hwnd: Option<HwndHandle>,

    lang: Language,
    lang_code: Arc<AtomicU8>,
    is_lang_menu_open: bool,

    pages: Vec<EditablePage>,
    source_files: Vec<SourceFileItem>,
    recent_files: Vec<RecentPdfItem>,
    recent_store: RecentFilesStore,

    undo_history: Vec<WorkspaceSnapshot>,
    redo_history: Vec<WorkspaceSnapshot>,
    last_selected_index: Option<usize>,
    next_page_id: u64,

    is_dirty: bool,
    dirty_flag: Arc<AtomicBool>,
    page_zoom: f32,

    is_encryption_expanded: bool,
    protect_output: bool,
    output_password_input: Entity<TextInput>,
    confirm_password_input: Entity<TextInput>,

    password_prompt: Option<PasswordPromptState>,
    pending_password_tx: Option<Sender<Option<String>>>,
    prompt_password_input: Entity<TextInput>,

    preview: Option<PreviewState>,
    next_preview_id: u64,

    is_busy: bool,
    is_dialog_open: bool,
    busy_text: String,
    active_job_id: u64,
    active_cancel: Option<Arc<AtomicBool>>,

    notification_message: Option<String>,
    notification_task: Option<Task<()>>,

    drop_indicator: Option<DropIndicator>,

    worker: PdfWorker,
    _subscriptions: Vec<Subscription>,
    _worker_task: Task<()>,
}

impl Focusable for MainView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MainView {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        startup_paths: Vec<PathBuf>,
        dirty_flag: Arc<AtomicBool>,
        initial_lang: Language,
        lang_code: Arc<AtomicU8>,
    ) -> Self {
        let theme = Theme::dark();
        let main_hwnd = extract_hwnd(window);
        if let Some(hwnd) = main_hwnd {
            apply_window_icon(hwnd);
        }

        let app_icon = decode_png_to_render_image(APP_ICON_PNG);
        let recent_store = RecentFilesStore::default_location();
        let recent_files = recent_store.load();

        let output_password_input = cx.new(|cx| {
            TextInput::new(
                "output-password",
                initial_lang.placeholder_output_password(),
                true,
                theme,
                cx,
            )
        });
        let confirm_password_input = cx.new(|cx| {
            TextInput::new(
                "confirm-password",
                initial_lang.placeholder_confirm_password(),
                true,
                theme,
                cx,
            )
        });
        let prompt_password_input = cx.new(|cx| {
            TextInput::new(
                "prompt-password",
                initial_lang.placeholder_prompt_password(),
                true,
                theme,
                cx,
            )
        });

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &prompt_password_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit => this.submit_password_prompt(window, cx),
                TextInputEvent::Escape => this.cancel_password_prompt(window, cx),
            },
        ));

        let worker = PdfWorker::spawn();
        let event_rx = worker.event_rx.clone();
        let worker_task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(ev) = event_rx.recv().await {
                let res = this.update_in(cx, |view, window, cx| {
                    view.handle_worker_event(ev, window, cx);
                });
                if res.is_err() {
                    break;
                }
            }
        });

        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let mut view = Self {
            focus_handle,
            theme,
            app_icon,
            main_hwnd,
            lang: initial_lang,
            lang_code,
            is_lang_menu_open: false,
            pages: Vec::new(),
            source_files: Vec::new(),
            recent_files,
            recent_store,
            undo_history: Vec::new(),
            redo_history: Vec::new(),
            last_selected_index: None,
            next_page_id: 1,
            is_dirty: false,
            dirty_flag,
            page_zoom: 1.0,
            is_encryption_expanded: false,
            protect_output: false,
            output_password_input,
            confirm_password_input,
            password_prompt: None,
            pending_password_tx: None,
            prompt_password_input,
            preview: None,
            next_preview_id: 1,
            is_busy: false,
            is_dialog_open: false,
            busy_text: String::new(),
            active_job_id: 0,
            active_cancel: None,
            notification_message: None,
            notification_task: None,
            drop_indicator: None,
            worker,
            _subscriptions: subscriptions,
            _worker_task: worker_task,
        };

        if !startup_paths.is_empty() {
            view.start_load_files(startup_paths, true, cx);
        }

        view
    }

    fn switch_language(&mut self, lang: Language, window: &mut Window, cx: &mut Context<Self>) {
        self.is_lang_menu_open = false;
        if self.lang == lang {
            cx.notify();
            return;
        }
        self.lang = lang;
        self.lang_code.store(lang.to_u8(), Ordering::SeqCst);
        self.recent_store.save_language(lang);
        window.set_window_title(lang.app_title());

        self.output_password_input
            .update(cx, |i, cx| i.set_placeholder(lang.placeholder_output_password(), cx));
        self.confirm_password_input
            .update(cx, |i, cx| i.set_placeholder(lang.placeholder_confirm_password(), cx));
        self.prompt_password_input
            .update(cx, |i, cx| i.set_placeholder(lang.placeholder_prompt_password(), cx));

        window.focus(&self.focus_handle, cx);
        self.show_notification(lang.toast_language_changed(), cx);
    }

    fn set_dirty(&mut self, dirty: bool) {
        self.is_dirty = dirty;
        self.dirty_flag.store(dirty, Ordering::SeqCst);
    }

    fn has_document(&self) -> bool {
        !self.pages.is_empty()
    }

    fn has_protected_sources(&self) -> bool {
        self.pages.iter().any(|p| p.is_password_protected())
    }

    fn can_undo(&self) -> bool {
        !self.undo_history.is_empty() && !self.is_busy && !self.is_dialog_open
    }

    fn can_redo(&self) -> bool {
        !self.redo_history.is_empty() && !self.is_busy && !self.is_dialog_open
    }

    fn can_edit(&self) -> bool {
        self.has_document() && !self.is_busy && !self.is_dialog_open
    }

    fn is_modal_blocking(&self) -> bool {
        self.is_busy || self.is_dialog_open || self.password_prompt.is_some()
    }

    fn workspace_title(&self) -> String {
        match self.source_files.len() {
            0 => self.lang.workspace_open_prompt().to_string(),
            1 => self.source_files[0].file_name.clone(),
            n => self.lang.workspace_multi_title(n),
        }
    }

    fn selection_text(&self) -> String {
        let selected = self.pages.iter().filter(|p| p.is_selected).count();
        self.lang.status_selection_text(self.pages.len(), selected)
    }

    fn zoom_text(&self) -> String {
        format!("{}%", (self.page_zoom * 100.0).round() as i32)
    }

    fn show_notification(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.notification_message = Some(message.into());
        self.notification_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |view, cx| {
                view.notification_message = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn show_warning_async(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        if self.is_dialog_open {
            return;
        }
        self.is_dialog_open = true;
        cx.notify();
        let rx = show_warning_dialog_async(self.main_hwnd, self.lang.dlg_confirm_title(), message);
        cx.spawn(async move |this, cx| {
            let _ = rx.recv().await;
            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn show_error_async(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        if self.is_dialog_open {
            return;
        }
        self.is_dialog_open = true;
        cx.notify();
        let rx = show_error_dialog_async(self.main_hwnd, self.lang.dlg_error_title(), message);
        cx.spawn(async move |this, cx| {
            let _ = rx.recv().await;
            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn confirm_discard_then(
        &mut self,
        cx: &mut Context<Self>,
        on_confirmed: impl FnOnce(&mut MainView, &mut Context<Self>) + 'static,
    ) {
        if !self.is_dirty {
            on_confirmed(self, cx);
            return;
        }
        if self.is_dialog_open {
            return;
        }
        self.is_dialog_open = true;
        cx.notify();
        let rx = confirm_dialog_async(
            self.main_hwnd,
            self.lang.dlg_confirm_title(),
            self.lang.dlg_confirm_discard(),
        );
        cx.spawn(async move |this, cx| {
            let confirmed = rx.recv().await.unwrap_or(false);
            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if confirmed {
                    on_confirmed(view, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn reload_recent_files(&mut self) {
        self.recent_files = self.recent_store.load();
    }

    fn rebuild_source_files(&mut self) {
        self.source_files.clear();
        let mut seen = HashSet::new();
        for page in &self.pages {
            let key = page.source_path.to_string_lossy().to_lowercase();
            if seen.insert(key.clone()) {
                let count = self
                    .pages
                    .iter()
                    .filter(|p| p.source_path.to_string_lossy().to_lowercase() == key)
                    .count();
                self.source_files.push(SourceFileItem {
                    full_path: page.source_path.clone(),
                    file_name: page.source_file_name.clone(),
                    page_count: count,
                });
            }
        }
    }

    fn capture_snapshot(&self) -> WorkspaceSnapshot {
        WorkspaceSnapshot {
            pages: self
                .pages
                .iter()
                .map(|p| PageState {
                    page: p.clone(),
                    rotation: p.rotation,
                    is_selected: p.is_selected,
                })
                .collect(),
        }
    }

    fn restore_snapshot(&mut self, snap: WorkspaceSnapshot) {
        self.pages = snap
            .pages
            .into_iter()
            .map(|mut s| {
                s.page.rotation = s.rotation;
                s.page.is_selected = s.is_selected;
                s.page
            })
            .collect();
        self.last_selected_index = None;
        self.rebuild_source_files();
        self.sync_preview_after_edit();
    }

    fn push_undo_snapshot(&mut self) {
        let snap = self.capture_snapshot();
        self.undo_history.push(snap);
        self.redo_history.clear();
    }

    fn complete_edit(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.set_dirty(true);
        self.rebuild_source_files();
        self.show_notification(message, cx);
    }

    fn clear_output_passwords(&mut self, cx: &mut Context<Self>) {
        self.protect_output = false;
        self.is_encryption_expanded = false;
        self.output_password_input.update(cx, |i, cx| i.clear(cx));
        self.confirm_password_input.update(cx, |i, cx| i.clear(cx));
    }

    fn begin_job(&mut self, busy_message: impl Into<String>, cx: &mut Context<Self>) -> u64 {
        self.active_job_id += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        self.active_cancel = Some(cancel);
        self.is_busy = true;
        self.busy_text = busy_message.into();
        cx.notify();
        self.active_job_id
    }

    fn finish_job(&mut self) {
        self.is_busy = false;
        self.busy_text.clear();
        self.active_cancel = None;
        self.password_prompt = None;
        self.pending_password_tx = None;
    }

    fn cancel_operation(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = &self.active_cancel {
            cancel.store(true, Ordering::SeqCst);
        }
        if let Some(tx) = self.pending_password_tx.take() {
            let _ = tx.send_blocking(None);
        }
        self.password_prompt = None;
        cx.notify();
    }

    fn submit_password_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entered = self.prompt_password_input.read(cx).text().to_string();
        self.prompt_password_input.update(cx, |i, cx| i.clear(cx));
        self.password_prompt = None;
        window.focus(&self.focus_handle, cx);
        if let Some(tx) = &self.pending_password_tx {
            let _ = tx.send_blocking(Some(entered));
        }
        cx.notify();
    }

    fn cancel_password_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt_password_input.update(cx, |i, cx| i.clear(cx));
        self.password_prompt = None;
        window.focus(&self.focus_handle, cx);
        if let Some(tx) = self.pending_password_tx.take() {
            let _ = tx.send_blocking(None);
        }
        cx.notify();
    }

    fn handle_worker_event(
        &mut self,
        event: WorkerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            WorkerEvent::BusyLoadingFile { job_id, file_name } => {
                if job_id == self.active_job_id {
                    self.busy_text = self.lang.busy_loading_file(&file_name);
                    cx.notify();
                }
            }
            WorkerEvent::RequestPassword {
                job_id,
                file_name,
                is_retry,
            } => {
                if job_id == self.active_job_id {
                    self.prompt_password_input.update(cx, |i, cx| i.clear(cx));
                    self.password_prompt = Some(PasswordPromptState {
                        file_name,
                        is_retry,
                    });
                    let handle = self.prompt_password_input.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                    cx.notify();
                }
            }
            WorkerEvent::LoadedFiles {
                job_id,
                replace,
                files,
            } => {
                if job_id != self.active_job_id {
                    return;
                }
                self.finish_job();

                if replace {
                    self.close_preview_silent();
                    self.pages.clear();
                    self.undo_history.clear();
                    self.redo_history.clear();
                    self.last_selected_index = None;
                    self.set_dirty(false);
                } else {
                    self.push_undo_snapshot();
                    self.set_dirty(true);
                }

                let file_count = files.len();
                let mut added_paths = Vec::with_capacity(file_count);
                for file in files {
                    added_paths.push(file.path.clone());
                    for (idx, thumb) in file.thumbnails.into_iter().enumerate() {
                        let id = self.next_page_id;
                        self.next_page_id += 1;
                        self.pages.push(EditablePage::new(
                            id,
                            file.path.clone(),
                            idx,
                            file.password.clone(),
                            thumb,
                        ));
                    }
                }

                self.rebuild_source_files();
                self.recent_store.add(&added_paths);
                self.reload_recent_files();
                window.focus(&self.focus_handle, cx);
                self.show_notification(self.lang.toast_loaded_files(file_count), cx);
            }
            WorkerEvent::SavedPdf {
                job_id,
                output_path,
                is_decrypted_save,
                is_export_selected,
            } => {
                if job_id != self.active_job_id {
                    return;
                }
                self.finish_job();

                if is_export_selected {
                    self.show_notification(self.lang.toast_exported_selected(), cx);
                } else if is_decrypted_save {
                    self.set_dirty(false);
                    self.recent_store.add(&[output_path]);
                    self.reload_recent_files();
                    self.show_notification(self.lang.toast_saved_decrypted(), cx);
                } else {
                    self.set_dirty(false);
                    self.recent_store.add(&[output_path]);
                    self.reload_recent_files();
                    self.clear_output_passwords(cx);
                    self.show_notification(self.lang.toast_saved_edited(), cx);
                }
            }
            WorkerEvent::ExtractedText { job_id } => {
                if job_id == self.active_job_id {
                    self.finish_job();
                    self.show_notification(self.lang.toast_extracted_text(), cx);
                }
            }
            WorkerEvent::ExtractedImages { job_id, count } => {
                if job_id == self.active_job_id {
                    self.finish_job();
                    self.show_notification(self.lang.toast_extracted_images(count), cx);
                }
            }
            WorkerEvent::Cancelled { job_id } => {
                if job_id == self.active_job_id {
                    self.finish_job();
                    self.show_notification(self.lang.toast_cancelled(), cx);
                }
            }
            WorkerEvent::Error { job_id, error } => {
                if job_id == self.active_job_id {
                    self.finish_job();
                    let translated = self.lang.format_worker_error(&error);
                    self.show_error_async(translated, cx);
                    cx.notify();
                }
            }
            WorkerEvent::RenderedPreview {
                preview_id,
                page_id,
                thumbnail,
            } => {
                if let Some(prev) = self.preview.as_mut()
                    && prev.preview_id == preview_id
                    && prev.page_id == page_id
                    && let Some(page) = self.pages.get(prev.page_index)
                    && page.id == page_id
                {
                    let rot = normalize_rotation(page.rotation);
                    prev.hd_image = thumbnail.to_render_image(rot);
                    prev.raw_hd = Some(thumbnail);
                    prev.is_loading_hd = false;
                    cx.notify();
                }
            }
            WorkerEvent::PreviewError { preview_id, error } => {
                if let Some(prev) = self.preview.as_mut()
                    && prev.preview_id == preview_id
                {
                    prev.is_loading_hd = false;
                    let translated = self.lang.format_worker_error(&error);
                    if !translated.is_empty() {
                        self.show_notification(translated, cx);
                    }
                    cx.notify();
                }
            }
        }
    }

    // --- 拡大プレビュー制御 ---

    fn open_preview(&mut self, idx: usize, window: Option<&mut Window>, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || idx >= self.pages.len() {
            return;
        }
        self.is_lang_menu_open = false;
        if let Some(w) = window {
            w.focus(&self.focus_handle, cx);
        }

        if let Some(old) = self.preview.take() {
            old.cancel.store(true, Ordering::SeqCst);
        }

        let page_id = self.pages[idx].id;
        let spec = self.pages[idx].to_spec();
        self.next_preview_id += 1;
        let preview_id = self.next_preview_id;
        let cancel = Arc::new(AtomicBool::new(false));

        self.preview = Some(PreviewState {
            page_index: idx,
            page_id,
            preview_id,
            cancel: Arc::clone(&cancel),
            is_loading_hd: true,
            raw_hd: None,
            hd_image: None,
            zoom_mode: PreviewZoomMode::Fit,
        });

        self.worker.send(WorkerCommand::RenderPreview {
            preview_id,
            page_id,
            spec,
            max_dim: PREVIEW_MAX_DIM_PX,
            cancel,
        });
        cx.notify();
    }

    fn open_preview_from_shortcut(&mut self, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || self.pages.is_empty() || self.preview.is_some() {
            return;
        }
        let target_idx = self
            .last_selected_index
            .filter(|&i| i < self.pages.len())
            .or_else(|| self.pages.iter().position(|p| p.is_selected))
            .unwrap_or(0);
        self.open_preview(target_idx, None, cx);
    }

    fn close_preview_silent(&mut self) {
        if let Some(old) = self.preview.take() {
            old.cancel.store(true, Ordering::SeqCst);
        }
    }

    fn close_preview(&mut self, cx: &mut Context<Self>) {
        self.close_preview_silent();
        cx.notify();
    }

    fn step_preview(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(cur) = self.preview.as_ref().map(|p| p.page_index) else {
            return;
        };
        if self.pages.is_empty() {
            self.close_preview(cx);
            return;
        }
        let next = (cur as isize + delta).clamp(0, (self.pages.len() - 1) as isize) as usize;
        if next != cur {
            self.open_preview(next, None, cx);
        }
    }

    fn jump_preview(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.pages.len() {
            self.open_preview(idx, None, cx);
        }
    }

    fn sync_preview_after_edit(&mut self) {
        let Some(prev) = self.preview.as_mut() else {
            return;
        };
        let Some(new_idx) = self.pages.iter().position(|p| p.id == prev.page_id) else {
            self.close_preview_silent();
            return;
        };
        prev.page_index = new_idx;
        let rot = normalize_rotation(self.pages[new_idx].rotation);
        if let Some(raw_hd) = &prev.raw_hd {
            prev.hd_image = raw_hd.to_render_image(rot);
        }
    }

    fn refresh_preview_hd_rotation(&mut self) {
        let Some(prev) = self.preview.as_mut() else {
            return;
        };
        if let Some(page) = self.pages.get(prev.page_index)
            && let Some(raw_hd) = &prev.raw_hd
        {
            prev.hd_image = raw_hd.to_render_image(page.rotation);
        }
    }

    fn change_preview_zoom(&mut self, delta: f32, cx: &mut Context<Self>) {
        let Some(prev) = self.preview.as_mut() else {
            return;
        };
        let current = match prev.zoom_mode {
            PreviewZoomMode::Fit => 1.0,
            PreviewZoomMode::Scale(s) => s,
        };
        let next = (((current + delta) * 10.0).round() / 10.0).clamp(0.5, 3.0);
        prev.zoom_mode = PreviewZoomMode::Scale(next);
        cx.notify();
    }

    fn reset_preview_zoom(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.preview.as_mut() {
            prev.zoom_mode = PreviewZoomMode::Fit;
            cx.notify();
        }
    }

    fn preview_zoom_label(&self) -> String {
        match self.preview.as_ref().map(|p| p.zoom_mode) {
            Some(PreviewZoomMode::Scale(s)) => format!("{}%", (s * 100.0).round() as i32),
            _ => self.lang.preview_fit().to_string(),
        }
    }

    // --- ワークスペース・ファイル操作 ---

    fn new_workspace(&mut self, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        self.is_lang_menu_open = false;
        self.confirm_discard_then(cx, |view, cx| {
            view.close_preview_silent();
            view.pages.clear();
            view.source_files.clear();
            view.undo_history.clear();
            view.redo_history.clear();
            view.last_selected_index = None;
            view.set_dirty(false);
            view.clear_output_passwords(cx);
            cx.notify();
        });
    }

    fn build_pick_pdf_dialog(&self) -> rfd::AsyncFileDialog {
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title(self.lang.dlg_select_pdfs_title())
            .add_filter(self.lang.filter_pdf_name(), &["pdf"]);
        if let Some(hwnd) = self.main_hwnd.as_ref() {
            dialog = dialog.set_parent(hwnd);
        }
        dialog
    }

    fn build_save_pdf_dialog(&self, base_path: &Path, suffix: &str) -> rfd::AsyncFileDialog {
        let dir = base_path.parent();
        let stem = base_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("output");
        let default_name = format!("{stem}{suffix}.pdf");

        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title(self.lang.dlg_save_pdf_title())
            .add_filter(self.lang.filter_pdf_name(), &["pdf"])
            .set_file_name(&default_name);
        if let Some(d) = dir {
            dialog = dialog.set_directory(d);
        }
        if let Some(hwnd) = self.main_hwnd.as_ref() {
            dialog = dialog.set_parent(hwnd);
        }
        dialog
    }

    fn build_save_text_dialog(&self, base_path: &Path) -> rfd::AsyncFileDialog {
        let dir = base_path.parent();
        let stem = base_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("output");
        let default_name = format!("{stem}_text.txt");

        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title(self.lang.dlg_save_text_title())
            .add_filter(self.lang.filter_text_name(), &["txt"])
            .set_file_name(&default_name);
        if let Some(d) = dir {
            dialog = dialog.set_directory(d);
        }
        if let Some(hwnd) = self.main_hwnd.as_ref() {
            dialog = dialog.set_parent(hwnd);
        }
        dialog
    }

    fn build_pick_folder_dialog(&self, initial_dir: Option<&Path>) -> rfd::AsyncFileDialog {
        let mut dialog =
            rfd::AsyncFileDialog::new().set_title(self.lang.dlg_select_folder_title());
        if let Some(d) = initial_dir {
            dialog = dialog.set_directory(d);
        }
        if let Some(hwnd) = self.main_hwnd.as_ref() {
            dialog = dialog.set_parent(hwnd);
        }
        dialog
    }

    fn open_files_dialog(&mut self, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_dialog_open = true;
        cx.notify();
        let dialog = self.build_pick_pdf_dialog();
        cx.spawn(async move |this, cx| {
            let paths: Vec<PathBuf> = dialog
                .pick_files()
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|h| h.path().to_path_buf())
                .collect();

            let confirm_rx = if !paths.is_empty() {
                this.update(cx, |view, _| {
                    if view.is_dirty {
                        Some(confirm_dialog_async(
                            view.main_hwnd,
                            view.lang.dlg_confirm_title(),
                            view.lang.dlg_confirm_discard(),
                        ))
                    } else {
                        None
                    }
                })
                .ok()
                .flatten()
            } else {
                None
            };

            let confirmed = match confirm_rx {
                Some(rx) => rx.recv().await.unwrap_or(false),
                None => true,
            };

            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if confirmed && !paths.is_empty() {
                    view.start_load_files(paths, true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn add_files_dialog(&mut self, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || !self.has_document() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_dialog_open = true;
        cx.notify();
        let dialog = self.build_pick_pdf_dialog();
        cx.spawn(async move |this, cx| {
            let paths: Vec<PathBuf> = dialog
                .pick_files()
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|h| h.path().to_path_buf())
                .collect();
            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if !paths.is_empty() {
                    view.start_load_files(paths, false, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_recent_item(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        self.is_lang_menu_open = false;
        if !path.exists() {
            self.recent_store.remove(&path);
            self.reload_recent_files();
            self.show_warning_async(self.lang.warn_recent_missing(), cx);
            cx.notify();
            return;
        }
        self.confirm_discard_then(cx, move |view, cx| {
            view.start_load_files(vec![path], true, cx);
        });
    }

    fn remove_recent_item(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        self.recent_store.remove(&path);
        self.reload_recent_files();
        self.show_notification(self.lang.toast_removed_recent(&name), cx);
    }

    fn clear_recent_items(&mut self, cx: &mut Context<Self>) {
        self.recent_store.clear();
        self.reload_recent_files();
        self.show_notification(self.lang.toast_cleared_recent(), cx);
    }

    fn handle_external_drop(
        &mut self,
        paths: &ExternalPaths,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal_blocking() {
            return;
        }
        let pdfs: Vec<PathBuf> = paths.paths().iter().cloned().collect();
        if !pdfs.is_empty() {
            let replace = !self.has_document();
            self.start_load_files(pdfs, replace, cx);
        }
    }

    fn start_load_files(&mut self, raw_paths: Vec<PathBuf>, replace: bool, cx: &mut Context<Self>) {
        if self.is_busy {
            return;
        }

        let existing_keys: HashSet<String> = if replace {
            HashSet::new()
        } else {
            self.source_files
                .iter()
                .map(|s| s.full_path.to_string_lossy().to_lowercase())
                .collect()
        };

        let mut seen = HashSet::new();
        let mut normalized = Vec::new();
        for p in raw_paths {
            let is_pdf = p
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
            if !is_pdf || !p.exists() {
                continue;
            }
            let full = strip_verbatim_prefix(&std::fs::canonicalize(&p).unwrap_or(p));
            let key = full.to_string_lossy().to_lowercase();
            if !existing_keys.contains(&key) && seen.insert(key) {
                normalized.push(full);
            }
        }

        if normalized.is_empty() {
            return;
        }

        let job_id = self.begin_job(self.lang.busy_loading_pdfs(), cx);
        let cancel = self.active_cancel.clone().unwrap();
        let (pw_tx, pw_rx) = async_channel::unbounded();
        self.password_prompt = None;
        self.pending_password_tx = Some(pw_tx);

        self.worker.send(WorkerCommand::LoadThumbnails {
            job_id,
            paths: normalized,
            replace,
            cancel,
            password_rx: pw_rx,
        });
    }

    // --- 選択・編集操作 ---

    fn select_all(&mut self, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || self.preview.is_some() {
            return;
        }
        for page in &mut self.pages {
            page.is_selected = true;
        }
        cx.notify();
    }

    fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        if self.is_lang_menu_open {
            self.is_lang_menu_open = false;
            cx.notify();
            return;
        }
        if self.preview.is_some() {
            self.close_preview(cx);
            return;
        }
        for page in &mut self.pages {
            page.is_selected = false;
        }
        self.last_selected_index = None;
        cx.notify();
    }

    fn click_page_card(
        &mut self,
        idx: usize,
        ctrl: bool,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        self.is_lang_menu_open = false;
        if self.is_modal_blocking() || idx >= self.pages.len() {
            return;
        }
        if shift && let Some(anchor) = self.last_selected_index {
            let (start, end) = if anchor <= idx {
                (anchor, idx)
            } else {
                (idx, anchor)
            };
            if !ctrl {
                for p in &mut self.pages {
                    p.is_selected = false;
                }
            }
            for p in &mut self.pages[start..=end] {
                p.is_selected = true;
            }
        } else if ctrl {
            self.pages[idx].is_selected = !self.pages[idx].is_selected;
            self.last_selected_index = Some(idx);
        } else {
            for p in &mut self.pages {
                p.is_selected = false;
            }
            self.pages[idx].is_selected = true;
            self.last_selected_index = Some(idx);
        }
        cx.notify();
    }

    fn toggle_page_check(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        self.is_lang_menu_open = false;
        if self.is_modal_blocking() || idx >= self.pages.len() {
            return;
        }
        self.pages[idx].is_selected = !self.pages[idx].is_selected;
        self.last_selected_index = Some(idx);
        cx.notify();
    }

    fn select_relative_page(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || self.pages.is_empty() {
            return;
        }
        if self.preview.is_some() {
            self.step_preview(delta, cx);
            return;
        }
        let len = self.pages.len();
        let current = self
            .last_selected_index
            .filter(|&i| i < len)
            .or_else(|| self.pages.iter().position(|p| p.is_selected));

        let next = match current {
            Some(cur) => (cur as isize + delta).clamp(0, (len - 1) as isize) as usize,
            None => {
                if delta >= 0 {
                    0
                } else {
                    len - 1
                }
            }
        };

        if !extend {
            for p in &mut self.pages {
                p.is_selected = false;
            }
        } else if let Some(cur) = current {
            self.pages[cur].is_selected = true;
        }
        self.pages[next].is_selected = true;
        self.last_selected_index = Some(next);
        cx.notify();
    }

    fn select_boundary_page(&mut self, to_end: bool, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || self.pages.is_empty() {
            return;
        }
        let target = if to_end { self.pages.len() - 1 } else { 0 };
        if self.preview.is_some() {
            self.jump_preview(target, cx);
            return;
        }
        for p in &mut self.pages {
            p.is_selected = false;
        }
        self.pages[target].is_selected = true;
        self.last_selected_index = Some(target);
        cx.notify();
    }

    fn change_zoom(&mut self, delta: f32, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        if self.preview.is_some() {
            self.change_preview_zoom(delta, cx);
            return;
        }
        let next = ((self.page_zoom + delta) * 10.0).round() / 10.0;
        self.page_zoom = next.clamp(0.6, 2.0);
        cx.notify();
    }

    fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        if self.preview.is_some() {
            self.reset_preview_zoom(cx);
            return;
        }
        self.page_zoom = 1.0;
        cx.notify();
    }

    fn rotate_selection(&mut self, angle: i32, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        if let Some(prev_idx) = self.preview.as_ref().map(|p| p.page_index) {
            if prev_idx >= self.pages.len() {
                return;
            }
            self.push_undo_snapshot();
            self.pages[prev_idx].rotation = normalize_rotation(self.pages[prev_idx].rotation + angle);
            self.refresh_preview_hd_rotation();
            let msg = if angle < 0 {
                self.lang.toast_rotated_left()
            } else {
                self.lang.toast_rotated_right()
            };
            self.complete_edit(msg, cx);
            return;
        }

        if !self.pages.iter().any(|p| p.is_selected) {
            self.show_warning_async(self.lang.warn_select_rotate(), cx);
            return;
        }
        self.push_undo_snapshot();
        for page in &mut self.pages {
            if page.is_selected {
                page.rotation = normalize_rotation(page.rotation + angle);
            }
        }
        let msg = if angle < 0 {
            self.lang.toast_rotated_left()
        } else {
            self.lang.toast_rotated_right()
        };
        self.complete_edit(msg, cx);
    }

    fn move_selection_one_step(&mut self, direction: i32, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || self.preview.is_some() {
            return;
        }
        if !self.pages.iter().any(|p| p.is_selected) {
            self.show_warning_async(self.lang.warn_select_move(), cx);
            return;
        }
        let anchor_id = self
            .last_selected_index
            .and_then(|i| self.pages.get(i))
            .map(|p| p.id);
        self.push_undo_snapshot();
        if direction < 0 {
            for i in 1..self.pages.len() {
                if self.pages[i].is_selected && !self.pages[i - 1].is_selected {
                    self.pages.swap(i, i - 1);
                }
            }
        } else {
            for i in (0..self.pages.len().saturating_sub(1)).rev() {
                if self.pages[i].is_selected && !self.pages[i + 1].is_selected {
                    self.pages.swap(i, i + 1);
                }
            }
        }
        self.last_selected_index = anchor_id
            .and_then(|id| self.pages.iter().position(|p| p.id == id))
            .or_else(|| self.pages.iter().position(|p| p.is_selected));
        self.complete_edit(self.lang.toast_moved_pages(), cx);
    }

    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || !self.has_document() {
            return;
        }
        if let Some(prev_idx) = self.preview.as_ref().map(|p| p.page_index) {
            if prev_idx >= self.pages.len() {
                return;
            }
            self.push_undo_snapshot();
            self.pages.remove(prev_idx);
            self.last_selected_index = None;
            if self.pages.is_empty() {
                self.close_preview_silent();
            } else {
                let next_idx = prev_idx.min(self.pages.len() - 1);
                self.open_preview(next_idx, None, cx);
            }
            self.complete_edit(self.lang.toast_deleted_pages(), cx);
            return;
        }

        if !self.pages.iter().any(|p| p.is_selected) {
            self.show_warning_async(self.lang.warn_select_delete(), cx);
            return;
        }
        self.push_undo_snapshot();
        self.pages.retain(|p| !p.is_selected);
        self.last_selected_index = None;
        self.complete_edit(self.lang.toast_deleted_pages(), cx);
    }

    fn remove_source(&mut self, source_path: &Path, file_name: &str, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        let target_key = source_path.to_string_lossy().to_lowercase();
        if !self
            .pages
            .iter()
            .any(|p| p.source_path.to_string_lossy().to_lowercase() == target_key)
        {
            return;
        }
        self.push_undo_snapshot();
        self.pages
            .retain(|p| p.source_path.to_string_lossy().to_lowercase() != target_key);
        self.last_selected_index = None;
        self.sync_preview_after_edit();
        self.complete_edit(self.lang.toast_removed_source(file_name), cx);
    }

    fn finish_page_drop(&mut self, old_idx: usize, fallback_idx: usize, cx: &mut Context<Self>) {
        let indicator = self.drop_indicator.take();
        if old_idx >= self.pages.len() || fallback_idx >= self.pages.len() {
            cx.notify();
            return;
        }

        let target_slot = match indicator {
            Some(DropIndicator::Before(idx)) => idx,
            Some(DropIndicator::After(idx)) => idx + 1,
            None => {
                if fallback_idx > old_idx {
                    fallback_idx + 1
                } else {
                    fallback_idx
                }
            }
        };

        let mut new_idx = if target_slot > old_idx {
            target_slot.saturating_sub(1)
        } else {
            target_slot
        };
        new_idx = new_idx.min(self.pages.len().saturating_sub(1));

        if old_idx == new_idx {
            cx.notify();
            return;
        }

        self.push_undo_snapshot();
        let page = self.pages.remove(old_idx);
        self.pages.insert(new_idx, page);
        self.last_selected_index = Some(new_idx);
        self.complete_edit(self.lang.toast_reordered_pages(), cx);
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if !self.can_undo() || self.password_prompt.is_some() {
            return;
        }
        let current = self.capture_snapshot();
        if let Some(prev) = self.undo_history.pop() {
            self.redo_history.push(current);
            self.restore_snapshot(prev);
            self.set_dirty(true);
            self.show_notification(self.lang.toast_undone(), cx);
        }
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        if !self.can_redo() || self.password_prompt.is_some() {
            return;
        }
        let current = self.capture_snapshot();
        if let Some(next) = self.redo_history.pop() {
            self.undo_history.push(current);
            self.restore_snapshot(next);
            self.set_dirty(true);
            self.show_notification(self.lang.toast_redone(), cx);
        }
    }

    // --- 保存・抽出 ---

    fn selected_or_all_specs(&self) -> Vec<PageSpec> {
        let selected: Vec<PageSpec> = self
            .pages
            .iter()
            .filter(|p| p.is_selected)
            .map(EditablePage::to_spec)
            .collect();
        if selected.is_empty() {
            self.pages.iter().map(EditablePage::to_spec).collect()
        } else {
            selected
        }
    }

    fn validate_output_password(&self, cx: &App) -> Result<Option<String>, &'static str> {
        if !self.protect_output {
            return Ok(None);
        }
        let pwd = self.output_password_input.read(cx).text().to_string();
        let confirm = self.confirm_password_input.read(cx).text().to_string();
        if pwd.is_empty() {
            return Err(self.lang.warn_enter_password());
        }
        if pwd != confirm {
            return Err(self.lang.warn_password_mismatch());
        }
        Ok(Some(pwd))
    }

    fn save_pdf(&mut self, cx: &mut Context<Self>) {
        if !self.can_edit() || self.password_prompt.is_some() {
            return;
        }
        self.is_lang_menu_open = false;
        let output_password = match self.validate_output_password(cx) {
            Ok(pwd) => pwd,
            Err(msg) => {
                self.show_warning_async(msg, cx);
                return;
            }
        };
        let suffix = if self.source_files.len() > 1 {
            "_combined"
        } else {
            "_edited"
        };
        self.is_dialog_open = true;
        cx.notify();
        let dialog = self.build_save_pdf_dialog(&self.pages[0].source_path, suffix);
        cx.spawn(async move |this, cx| {
            let picked = dialog.save_file().await;
            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if let Some(handle) = picked
                    && view.can_edit()
                {
                    let output_path = handle.path().to_path_buf();
                    let specs: Vec<PageSpec> = view.pages.iter().map(EditablePage::to_spec).collect();
                    let job_id = view.begin_job(view.lang.busy_saving_pdf(), cx);
                    let cancel = view.active_cancel.clone().unwrap();
                    view.worker.send(WorkerCommand::SavePages {
                        job_id,
                        pages: specs,
                        output_path,
                        output_password,
                        is_decrypted_save: false,
                        is_export_selected: false,
                        cancel,
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_decrypted(&mut self, cx: &mut Context<Self>) {
        if !self.can_edit() || !self.has_protected_sources() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_dialog_open = true;
        cx.notify();
        let dialog = self.build_save_pdf_dialog(&self.pages[0].source_path, "_decrypted");
        cx.spawn(async move |this, cx| {
            let picked = dialog.save_file().await;
            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if let Some(handle) = picked
                    && view.can_edit()
                    && view.has_protected_sources()
                {
                    let output_path = handle.path().to_path_buf();
                    let specs: Vec<PageSpec> = view.pages.iter().map(EditablePage::to_spec).collect();
                    let job_id = view.begin_job(view.lang.busy_saving_decrypted(), cx);
                    let cancel = view.active_cancel.clone().unwrap();
                    view.worker.send(WorkerCommand::SavePages {
                        job_id,
                        pages: specs,
                        output_path,
                        output_password: None,
                        is_decrypted_save: true,
                        is_export_selected: false,
                        cancel,
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn export_selected_pdf(&mut self, cx: &mut Context<Self>) {
        if !self.can_edit() {
            return;
        }
        let Some(first_selected) = self.pages.iter().find(|p| p.is_selected) else {
            self.show_warning_async(self.lang.warn_select_export(), cx);
            return;
        };
        self.is_lang_menu_open = false;
        self.is_dialog_open = true;
        cx.notify();
        let dialog = self.build_save_pdf_dialog(&first_selected.source_path, "_pages");
        cx.spawn(async move |this, cx| {
            let picked = dialog.save_file().await;
            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if let Some(handle) = picked
                    && view.can_edit()
                {
                    let specs: Vec<PageSpec> = view
                        .pages
                        .iter()
                        .filter(|p| p.is_selected)
                        .map(EditablePage::to_spec)
                        .collect();
                    if !specs.is_empty() {
                        let output_path = handle.path().to_path_buf();
                        let job_id = view.begin_job(view.lang.busy_exporting_selected(), cx);
                        let cancel = view.active_cancel.clone().unwrap();
                        view.worker.send(WorkerCommand::SavePages {
                            job_id,
                            pages: specs,
                            output_path,
                            output_password: None,
                            is_decrypted_save: false,
                            is_export_selected: true,
                            cancel,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn extract_text(&mut self, cx: &mut Context<Self>) {
        if !self.can_edit() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_dialog_open = true;
        cx.notify();
        let dialog = self.build_save_text_dialog(&self.pages[0].source_path);
        cx.spawn(async move |this, cx| {
            let picked = dialog.save_file().await;
            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if let Some(handle) = picked
                    && view.can_edit()
                {
                    let output_path = handle.path().to_path_buf();
                    let specs = view.selected_or_all_specs();
                    let job_id = view.begin_job(view.lang.busy_extracting_text(), cx);
                    let cancel = view.active_cancel.clone().unwrap();
                    view.worker.send(WorkerCommand::ExtractText {
                        job_id,
                        pages: specs,
                        output_path,
                        cancel,
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn extract_images(&mut self, cx: &mut Context<Self>) {
        if !self.can_edit() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_dialog_open = true;
        cx.notify();
        let initial = self.pages[0].source_path.parent();
        let dialog = self.build_pick_folder_dialog(initial);
        cx.spawn(async move |this, cx| {
            let picked = dialog.pick_folder().await;
            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if let Some(handle) = picked
                    && view.can_edit()
                {
                    let output_dir = handle.path().to_path_buf();
                    let specs = view.selected_or_all_specs();
                    let job_id = view.begin_job(view.lang.busy_extracting_images(), cx);
                    let cancel = view.active_cancel.clone().unwrap();
                    view.worker.send(WorkerCommand::ExtractImages {
                        job_id,
                        pages: specs,
                        output_dir,
                        cancel,
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    // --- UI 描画 ---

    fn render_top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let has_doc = self.has_document();
        let can_undo = self.can_undo();
        let can_redo = self.can_redo();
        let can_edit = self.can_edit();

        div()
            .h(px(52.0))
            .w_full()
            .px(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .bg(t.bar_bg)
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .min_w(px(156.0))
                    .max_w(px(215.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .children(self.app_icon.clone().map(|icon| {
                        img(icon)
                            .w(px(30.0))
                            .h(px(30.0))
                            .flex_shrink_0()
                            .object_fit(ObjectFit::Contain)
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .whitespace_nowrap()
                                    .child(l.app_title()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(t.text_muted)
                                    .whitespace_nowrap()
                                    .child(l.app_subtitle()),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(10.0))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_primary)
                    .truncate()
                    .child(self.workspace_title()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(self.top_bar_button("btn-new", l.btn_new(), l.tip_new(), Some("Ctrl+N"), !self.is_modal_blocking(), cx.listener(|this, _, _, cx| this.new_workspace(cx))))
                    .child(self.top_bar_button("btn-open", l.btn_open(), l.tip_open(), Some("Ctrl+O"), !self.is_modal_blocking(), cx.listener(|this, _, _, cx| this.open_files_dialog(cx))))
                    .child(self.top_bar_button("btn-add", l.btn_add(), l.tip_add(), Some("Ctrl+Shift+O"), has_doc && !self.is_modal_blocking(), cx.listener(|this, _, _, cx| this.add_files_dialog(cx))))
                    .child(div().w(px(1.0)).h(px(22.0)).mx(px(4.0)).bg(t.border))
                    .child(self.top_bar_button("btn-undo", l.btn_undo(), l.tip_undo(), Some("Ctrl+Z"), can_undo, cx.listener(|this, _, _, cx| this.undo(cx))))
                    .child(self.top_bar_button("btn-redo", l.btn_redo(), l.tip_redo(), Some("Ctrl+Y"), can_redo, cx.listener(|this, _, _, cx| this.redo(cx))))
                    .child(self.top_bar_button("btn-save-top", l.btn_save(), l.tip_save_as(), Some("Ctrl+S"), can_edit, cx.listener(|this, _, _, cx| this.save_pdf(cx))))
                    .child(div().w(px(1.0)).h(px(22.0)).mx(px(4.0)).bg(t.border))
                    .child(self.top_bar_button("btn-language", l.code(), l.tip_language(), None, true, cx.listener(|this, _, _, cx| {
                        this.is_lang_menu_open = !this.is_lang_menu_open;
                        cx.notify();
                    }))),
            )
    }

    fn top_bar_button(
        &self,
        id: &'static str,
        label: &'static str,
        tooltip_text: &'static str,
        shortcut: Option<&'static str>,
        enabled: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        let font = self.lang.ui_font();
        let mut el = div()
            .id(id)
            .min_h(px(32.0))
            .px(px(8.0))
            .py(px(4.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.0))
            .border_1()
            .border_color(if enabled { t.border } else { t.bar_bg })
            .bg(if enabled { t.card_bg } else { t.bar_bg })
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if enabled { t.text_primary } else { t.text_muted })
            .whitespace_nowrap()
            .tooltip(build_tooltip(tooltip_text, shortcut, t, font));

        if enabled {
            el = el
                .cursor_pointer()
                .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                .on_click(on_click);
        }
        el.child(label)
    }

    fn render_language_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let current = self.lang;

        let mut card = div()
            .w(px(210.0))
            .p(px(6.0))
            .rounded(px(8.0))
            .bg(t.panel_bg)
            .border_1()
            .border_color(t.border_subtle)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

        for (idx, &lang) in Language::ALL.iter().enumerate() {
            let selected = lang == current;
            let item_font = lang.ui_font();
            card = card.child(
                div()
                    .id(("lang-option", idx))
                    .font(item_font)
                    .min_h(px(34.0))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(5.0))
                    .bg(if selected { t.accent_soft } else { t.panel_bg })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.card_hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.switch_language(lang, window, cx);
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .w(px(36.0))
                                    .flex_shrink_0()
                                    .text_size(px(10.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if selected { t.accent } else { t.text_muted })
                                    .whitespace_nowrap()
                                    .child(lang.code()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .text_size(px(12.0))
                                    .text_color(t.text_primary)
                                    .whitespace_nowrap()
                                    .child(lang.native_name()),
                            ),
                    )
                    .when(selected, |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.accent)
                                .child("✓"),
                        )
                    }),
            );
        }

        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.is_lang_menu_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .absolute()
                    .top(px(54.0))
                    .right(px(12.0))
                    .child(card),
            )
    }

    fn render_home_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;

        div()
            .flex_1()
            .w_full()
            .p(px(24.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(20.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .children(self.app_icon.clone().map(|icon| {
                        img(icon)
                            .w(px(68.0))
                            .h(px(68.0))
                            .object_fit(ObjectFit::Contain)
                    }))
                    .child(
                        div()
                            .text_size(px(22.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_primary)
                            .child(l.home_heading()),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(t.text_muted)
                            .child(l.home_subheading()),
                    ),
            )
            .child(
                div()
                    .w(px(560.0))
                    .max_w_full()
                    .min_h(px(110.0))
                    .px(px(20.0))
                    .py(px(16.0))
                    .rounded(px(12.0))
                    .bg(t.card_bg)
                    .border_1()
                    .border_color(t.accent)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .w(px(44.0))
                                    .h(px(44.0))
                                    .flex_shrink_0()
                                    .rounded(px(8.0))
                                    .bg(t.accent_soft)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.accent)
                                    .child("PDF"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_size(px(16.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.text_primary)
                                            .child(l.home_drop_title()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(t.text_muted)
                                            .child(l.home_drop_sub()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("home-select-files")
                            .flex_shrink_0()
                            .min_h(px(36.0))
                            .px(px(16.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(t.accent)
                            .text_color(t.accent_text)
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_nowrap()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.accent_hover))
                            .tooltip(build_tooltip(l.tip_open(), Some("Ctrl+O"), t, l.ui_font()))
                            .on_click(cx.listener(|this, _, _, cx| this.open_files_dialog(cx)))
                            .child(l.home_select_files()),
                    ),
            )
            .child(self.render_recent_list(cx))
    }

    fn render_recent_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let has_recent = !self.recent_files.is_empty();

        let mut list = div()
            .w(px(560.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_secondary)
                            .child(l.recent_title()),
                    )
                    .when(has_recent, |el| {
                        el.child(
                            div()
                                .id("clear-recent")
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(4.0))
                                .text_size(px(11.0))
                                .text_color(t.accent)
                                .cursor_pointer()
                                .hover(move |s| s.bg(t.card_hover))
                                .on_click(cx.listener(|this, _, _, cx| this.clear_recent_items(cx)))
                                .child(l.recent_clear()),
                        )
                    }),
            );

        if !has_recent {
            list = list.child(
                div()
                    .py(px(10.0))
                    .text_size(px(11.0))
                    .text_color(t.text_muted)
                    .child(l.recent_empty()),
            );
        } else {
            for (idx, item) in self.recent_files.iter().enumerate() {
                let open_path = item.full_path.clone();
                let remove_path = item.full_path.clone();
                let file_name = item.file_name();
                let dir_name = item.directory_name();

                list = list.child(
                    div()
                        .h(px(44.0))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id(("recent-open", idx))
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .px(px(10.0))
                                .rounded(px(6.0))
                                .bg(t.card_bg)
                                .border_1()
                                .border_color(t.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_recent_item(open_path.clone(), cx);
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(t.text_primary)
                                                .truncate()
                                                .child(file_name),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.0))
                                                .text_color(t.text_muted)
                                                .truncate()
                                                .child(dir_name),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .pl(px(8.0))
                                        .text_size(px(12.0))
                                        .text_color(t.text_muted)
                                        .child("›"),
                                ),
                        )
                        .child(
                            div()
                                .id(("recent-remove", idx))
                                .w(px(32.0))
                                .h(px(32.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(13.0))
                                .text_color(t.text_muted)
                                .cursor_pointer()
                                .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_recent_item(remove_path.clone(), cx);
                                }))
                                .child("×"),
                        ),
                );
            }
        }

        list
    }

    fn render_editor_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .child(self.render_source_pane(cx))
            .child(self.render_canvas_pane(cx))
            .child(self.render_inspector_pane(cx))
    }

    fn render_source_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;

        let mut list = div()
            .id("source-list-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(4.0));

        for (idx, src) in self.source_files.iter().enumerate() {
            let path = src.full_path.clone();
            let full_path_str = src.full_path.to_string_lossy().into_owned();
            let file_name = src.file_name.clone();
            let remove_name = file_name.clone();
            let page_count = src.page_count;

            list = list.child(
                div()
                    .id(("source-item", idx))
                    .p(px(7.0))
                    .rounded(px(6.0))
                    .bg(t.card_bg)
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .tooltip(build_tooltip(full_path_str, None, t, l.ui_font()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .truncate()
                                    .child(file_name),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(t.text_muted)
                                    .child(l.page_count_label(page_count)),
                            ),
                    )
                    .child(
                        div()
                            .id(("remove-source", idx))
                            .w(px(22.0))
                            .h(px(22.0))
                            .flex_shrink_0()
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.card_hover).text_color(t.danger))
                            .tooltip(build_tooltip(l.tip_remove_source(), None, t, l.ui_font()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_source(&path, &remove_name, cx);
                            }))
                            .child("×"),
                    ),
            );
        }

        div()
            .w(px(195.0))
            .flex_shrink_0()
            .h_full()
            .p(px(10.0))
            .bg(t.panel_bg)
            .border_r_1()
            .border_color(t.border)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_primary)
                    .child(l.source_pdfs()),
            )
            .child(list)
            .child(
                div()
                    .id("left-add-pdf")
                    .min_h(px(34.0))
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(t.card_bg)
                    .border_1()
                    .border_color(t.border_subtle)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text_primary)
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                    .tooltip(build_tooltip(
                        l.tip_add_combine(),
                        Some("Ctrl+Shift+O"),
                        t,
                        l.ui_font(),
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.add_files_dialog(cx)))
                    .child(l.add_pdf_btn()),
            )
    }

    fn render_canvas_pane(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let zoom = self.page_zoom;
        let card_w = 122.0 * zoom;
        let card_h = (186.0 * zoom).max(128.0);
        let header_h = (26.0 * zoom).max(22.0);
        let footer_h = (36.0 * zoom).max(32.0);
        let drop_indicator = self.drop_indicator;
        let ui_font = l.ui_font();

        let mut cards = div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap(px(12.0))
            .p(px(12.0));

        let page_count = self.pages.len();
        for idx in 0..page_count {
            let page_id = self.pages[idx].id;
            let thumb = self.pages[idx].current_image();
            let is_selected = self.pages[idx].is_selected;
            let orig_no = self.pages[idx].original_page_number();
            let file_name = self.pages[idx].source_file_name.clone();
            let full_path_str = self.pages[idx].source_path.to_string_lossy().into_owned();
            let display_no = idx + 1;

            let show_before = drop_indicator == Some(DropIndicator::Before(idx));
            let show_after = drop_indicator == Some(DropIndicator::After(idx));

            let card_border = if is_selected {
                t.accent
            } else {
                t.border_subtle
            };

            let mut card = div()
                .id(("page-card", page_id))
                .relative()
                .w(px(card_w))
                .h(px(card_h))
                .rounded(px(6.0))
                .bg(t.bg)
                .border_color(card_border)
                .when(is_selected, |el| el.border_2())
                .when(!is_selected, |el| el.border_1())
                .flex()
                .flex_col()
                .hover(move |s| {
                    if is_selected {
                        s
                    } else {
                        s.border_color(t.border_hover)
                    }
                })
                .tooltip(build_tooltip(l.tip_card_body(&full_path_str), None, t, ui_font.clone()))
                .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                    this.click_page_card(
                        idx,
                        ev.modifiers().control,
                        ev.modifiers().shift,
                        window,
                        cx,
                    );
                    if ev.click_count() >= 2 {
                        this.open_preview(idx, Some(window), cx);
                    }
                }))
                .on_drag(
                    DraggedPage {
                        index: idx,
                        page_number: display_no,
                    },
                    move |drag, _, _, cx| {
                        let label = l.drag_preview_label(drag.page_number);
                        cx.new(|_| DragPreviewView {
                            label,
                            theme: t,
                            font: l.ui_font(),
                        })
                    },
                )
                .on_drag_move::<DraggedPage>(cx.listener(
                    move |this, ev: &DragMoveEvent<DraggedPage>, _, cx| {
                        if ev.bounds.contains(&ev.event.position) {
                            let next = if ev.event.position.x < ev.bounds.center().x {
                                DropIndicator::Before(idx)
                            } else {
                                DropIndicator::After(idx)
                            };
                            if this.drop_indicator != Some(next) {
                                this.drop_indicator = Some(next);
                                cx.notify();
                            }
                        }
                    },
                ))
                .on_drop(cx.listener(move |this, drag: &DraggedPage, _, cx| {
                    this.finish_page_drop(drag.index, idx, cx);
                }))
                .child(
                    div()
                        .id(("page-drag", page_id))
                        .h(px(header_h))
                        .px(px(6.0))
                        .rounded_t(px(5.0))
                        .bg(t.card_elevated)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(4.0))
                        .cursor_grab()
                        .tooltip(build_tooltip(l.tip_card_drag(), None, t, ui_font.clone()))
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(10.0))
                                .text_color(t.text_muted)
                                .truncate()
                                .child(l.card_move_label()),
                        )
                        .child(
                            div()
                                .id(("page-check", page_id))
                                .w(px(16.0))
                                .h(px(16.0))
                                .flex_shrink_0()
                                .rounded(px(3.0))
                                .border_1()
                                .border_color(if is_selected { t.accent } else { t.border_hover })
                                .bg(if is_selected { t.accent } else { t.bg })
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.accent_text)
                                .cursor_pointer()
                                .tooltip(build_tooltip(l.tip_card_check(), None, t, ui_font.clone()))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.toggle_page_check(idx, window, cx);
                                }))
                                .when(is_selected, |el| el.child("✓")),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .m(px(5.0))
                        .bg(gpui::rgb(0xffffff))
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .children(thumb.map(|image| {
                            img(image)
                                .size_full()
                                .object_fit(ObjectFit::Contain)
                        })),
                )
                .child(
                    div()
                        .h(px(footer_h))
                        .px(px(6.0))
                        .pb(px(3.0))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .min_w_0()
                                        .text_size(px(10.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.text_primary)
                                        .truncate()
                                        .child(l.card_pos_label(display_no)),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(10.0))
                                        .text_color(t.accent_hover)
                                        .whitespace_nowrap()
                                        .child(l.card_orig_label(orig_no)),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(9.0))
                                .text_color(t.text_muted)
                                .truncate()
                                .child(file_name),
                        ),
                );

            if show_before {
                card = card.child(
                    div()
                        .absolute()
                        .left(px(-8.0))
                        .top(px(2.0))
                        .bottom(px(2.0))
                        .w(px(4.0))
                        .rounded(px(2.0))
                        .bg(t.drop_line),
                );
            }
            if show_after {
                card = card.child(
                    div()
                        .absolute()
                        .right(px(-8.0))
                        .top(px(2.0))
                        .bottom(px(2.0))
                        .w(px(4.0))
                        .rounded(px(2.0))
                        .bg(t.drop_line),
                );
            }

            cards = cards.child(card);
        }

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .p(px(10.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .min_h(px(34.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(self.compact_button("btn-select-all", l.select_all(), l.tip_select_all(), Some("Ctrl+A"), cx.listener(|this, _, _, cx| this.select_all(cx))))
                            .child(self.compact_button("btn-clear-sel", l.clear_selection(), l.tip_clear_selection(), Some("Esc"), cx.listener(|this, _, _, cx| this.clear_selection(cx)))),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id("canvas-zoom-hint")
                                    .min_w_0()
                                    .pr(px(4.0))
                                    .text_size(px(10.0))
                                    .text_color(t.text_muted)
                                    .truncate()
                                    .tooltip(build_tooltip(l.zoom_hint(), None, t, ui_font))
                                    .child(l.zoom_hint()),
                            )
                            .child(self.compact_button("btn-zoom-out", "−", l.tip_zoom_out(), Some("Ctrl+-"), cx.listener(|this, _, _, cx| this.change_zoom(-0.1, cx))))
                            .child(self.compact_button("btn-zoom-reset", self.zoom_text(), l.tip_zoom_reset(), Some("Ctrl+0"), cx.listener(|this, _, _, cx| this.reset_zoom(cx))))
                            .child(self.compact_button("btn-zoom-in", "＋", l.tip_zoom_in(), Some("Ctrl++"), cx.listener(|this, _, _, cx| this.change_zoom(0.1, cx)))),
                    ),
            )
            .child(
                div()
                    .id("pages-canvas-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .rounded(px(6.0))
                    .bg(t.bg)
                    .border_1()
                    .border_color(t.border)
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                        window.focus(&this.focus_handle, cx);
                    }))
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                        if ev.modifiers.control {
                            let dy = match ev.delta {
                                ScrollDelta::Pixels(p) => f32::from(p.y),
                                ScrollDelta::Lines(l) => l.y,
                            };
                            if dy > 0.0 {
                                this.change_zoom(0.1, cx);
                            } else if dy < 0.0 {
                                this.change_zoom(-0.1, cx);
                            }
                            cx.stop_propagation();
                        }
                    }))
                    .child(cards),
            )
    }

    fn compact_button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        tooltip_text: &'static str,
        shortcut: Option<&'static str>,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        let font = self.lang.ui_font();
        div()
            .id(id)
            .min_h(px(28.0))
            .px(px(8.0))
            .py(px(3.0))
            .flex_shrink_0()
            .rounded(px(5.0))
            .bg(t.card_bg)
            .border_1()
            .border_color(t.border)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .text_color(t.text_primary)
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
            .tooltip(build_tooltip(tooltip_text, shortcut, t, font))
            .on_click(on_click)
            .child(label.into())
    }

    fn inspector_button(
        &self,
        id: &'static str,
        label: &'static str,
        tooltip_text: &'static str,
        shortcut: Option<&'static str>,
        danger: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        let font = self.lang.ui_font();
        div()
            .id(id)
            .min_h(px(34.0))
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .bg(if danger { t.danger_bg } else { t.card_bg })
            .border_1()
            .border_color(if danger { t.danger } else { t.border_subtle })
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if danger { t.danger } else { t.text_primary })
            .text_center()
            .cursor_pointer()
            .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
            .tooltip(build_tooltip(tooltip_text, shortcut, t, font))
            .on_click(on_click)
            .child(label)
    }

    fn render_inspector_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let has_protected = self.has_protected_sources();
        let protect_output = self.protect_output;
        let enc_expanded = self.is_encryption_expanded;

        div()
            .id("inspector-scroll")
            .w(px(264.0))
            .flex_shrink_0()
            .h_full()
            .overflow_y_scroll()
            .p(px(12.0))
            .bg(t.panel_bg)
            .border_l_1()
            .border_color(t.border)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_primary)
                    .child(l.section_page_ops()),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .child(div().flex_1().min_w_0().child(self.inspector_button("btn-rot-left", l.btn_rotate_left(), l.tip_rotate_left(), Some("L"), false, cx.listener(|this, _, _, cx| this.rotate_selection(-90, cx)))))
                    .child(div().flex_1().min_w_0().child(self.inspector_button("btn-rot-right", l.btn_rotate_right(), l.tip_rotate_right(), Some("R"), false, cx.listener(|this, _, _, cx| this.rotate_selection(90, cx))))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .child(div().flex_1().min_w_0().child(self.inspector_button("btn-move-prev", l.btn_move_prev(), l.tip_move_prev(), Some("Alt+←"), false, cx.listener(|this, _, _, cx| this.move_selection_one_step(-1, cx)))))
                    .child(div().flex_1().min_w_0().child(self.inspector_button("btn-move-next", l.btn_move_next(), l.tip_move_next(), Some("Alt+→"), false, cx.listener(|this, _, _, cx| this.move_selection_one_step(1, cx))))),
            )
            .child(self.inspector_button("btn-delete-pages", l.btn_delete_pages(), l.tip_delete_pages(), Some("Delete"), true, cx.listener(|this, _, _, cx| this.delete_selected(cx))))
            .child(div().h(px(1.0)).my(px(4.0)).bg(t.border))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_primary)
                    .child(l.section_export_extract()),
            )
            .child(self.inspector_button("btn-export-sel", l.btn_export_selected(), l.tip_export_selected(), None, false, cx.listener(|this, _, _, cx| this.export_selected_pdf(cx))))
            .child(self.inspector_button("btn-extract-text", l.btn_extract_text(), l.tip_extract_text(), None, false, cx.listener(|this, _, _, cx| this.extract_text(cx))))
            .child(self.inspector_button("btn-extract-img", l.btn_extract_images(), l.tip_extract_images(), None, false, cx.listener(|this, _, _, cx| this.extract_images(cx))))
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(t.text_muted)
                    .child(l.extract_scope_hint()),
            )
            .child(div().h(px(1.0)).my(px(4.0)).bg(t.border))
            .child(
                div()
                    .rounded(px(6.0))
                    .bg(t.card_bg)
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("toggle-enc-section")
                            .px(px(10.0))
                            .py(px(9.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.card_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.is_encryption_expanded = !this.is_encryption_expanded;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .child(l.encryption_header()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(t.text_muted)
                                    .child(if enc_expanded { "▲" } else { "▼" }),
                            ),
                    )
                    .when(enc_expanded, |el| {
                        el.child(
                            div()
                                .px(px(10.0))
                                .pb(px(10.0))
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("toggle-protect-output")
                                        .py(px(2.0))
                                        .flex()
                                        .items_start()
                                        .gap(px(8.0))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.protect_output = !this.protect_output;
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .w(px(16.0))
                                                .h(px(16.0))
                                                .mt(px(2.0))
                                                .flex_shrink_0()
                                                .rounded(px(3.0))
                                                .border_1()
                                                .border_color(if protect_output { t.accent } else { t.border_hover })
                                                .bg(if protect_output { t.accent } else { t.bg })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(10.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.accent_text)
                                                .when(protect_output, |c| c.child("✓")),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(px(11.0))
                                                .text_color(t.text_primary)
                                                .child(l.encryption_checkbox()),
                                        ),
                                )
                                .when(protect_output, |el| {
                                    el.child(self.output_password_input.clone())
                                        .child(self.confirm_password_input.clone())
                                }),
                        )
                    }),
            )
            .when(has_protected, |el| {
                el.child(
                    div()
                        .p(px(10.0))
                        .rounded(px(6.0))
                        .bg(t.card_elevated)
                        .border_1()
                        .border_color(t.accent_hover)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.accent_hover)
                                .child(l.protected_card_title()),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(t.text_muted)
                                .child(l.protected_card_desc()),
                        )
                        .child(self.inspector_button("btn-save-decrypted", l.btn_save_decrypted(), l.tip_save_decrypted(), None, false, cx.listener(|this, _, _, cx| this.save_decrypted(cx)))),
                )
            })
            .child(
                div()
                    .id("btn-save-as")
                    .mt(px(8.0))
                    .min_h(px(38.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(t.accent)
                    .text_color(t.accent_text)
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_center()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.accent_hover))
                    .tooltip(build_tooltip(
                        l.tip_save_as_full(),
                        Some("Ctrl+S"),
                        t,
                        l.ui_font(),
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.save_pdf(cx)))
                    .child(l.btn_save_as_full()),
            )
    }

    fn render_preview_modal(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let (idx, is_loading_hd, zoom_mode, hd_image) = {
            let prev = self.preview.as_ref()?;
            (
                prev.page_index,
                prev.is_loading_hd,
                prev.zoom_mode,
                prev.hd_image.clone(),
            )
        };
        if idx >= self.pages.len() {
            return None;
        }

        let t = self.theme;
        let l = self.lang;
        let total = self.pages.len();
        let can_prev = idx > 0;
        let can_next = idx + 1 < total;

        let (orig_no, file_name, full_path, rot, thumb_dims, fallback_img) = {
            let page = &mut self.pages[idx];
            let fallback = page.current_image();
            (
                page.original_page_number(),
                page.source_file_name.clone(),
                page.source_path.to_string_lossy().into_owned(),
                normalize_rotation(page.rotation),
                (page.raw_thumbnail.width, page.raw_thumbnail.height),
                fallback,
            )
        };

        let raw_dims = self
            .preview
            .as_ref()
            .and_then(|p| p.raw_hd.as_ref().map(|r| (r.width, r.height)))
            .unwrap_or(thumb_dims);
        let (oriented_w, oriented_h) = if rot == 90 || rot == 270 {
            (raw_dims.1.max(1) as f32, raw_dims.0.max(1) as f32)
        } else {
            (raw_dims.0.max(1) as f32, raw_dims.1.max(1) as f32)
        };

        let active_img = hd_image.or(fallback_img);
        let zoom_label = self.preview_zoom_label();

        let body_element = match zoom_mode {
            PreviewZoomMode::Fit => div()
                .id("preview-fit-canvas")
                .flex_1()
                .min_h_0()
                .w_full()
                .p(px(20.0))
                .flex()
                .items_center()
                .justify_center()
                .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                    if ev.modifiers.control {
                        let dy = match ev.delta {
                            ScrollDelta::Pixels(p) => f32::from(p.y),
                            ScrollDelta::Lines(l) => l.y,
                        };
                        if dy > 0.0 {
                            this.change_preview_zoom(0.2, cx);
                        } else if dy < 0.0 {
                            this.change_preview_zoom(-0.2, cx);
                        }
                        cx.stop_propagation();
                    }
                }))
                .children(active_img.map(|image| {
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            img(image)
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        )
                })),
            PreviewZoomMode::Scale(scale) => {
                let max_side = oriented_w.max(oriented_h);
                let base_long = 760.0;
                let disp_w = (base_long * (oriented_w / max_side) * scale).max(80.0);
                let disp_h = (base_long * (oriented_h / max_side) * scale).max(80.0);
                div()
                    .id("preview-scroll-canvas")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_scroll()
                    .p(px(20.0))
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                        if ev.modifiers.control {
                            let dy = match ev.delta {
                                ScrollDelta::Pixels(p) => f32::from(p.y),
                                ScrollDelta::Lines(l) => l.y,
                            };
                            if dy > 0.0 {
                                this.change_preview_zoom(0.2, cx);
                            } else if dy < 0.0 {
                                this.change_preview_zoom(-0.2, cx);
                            }
                            cx.stop_propagation();
                        }
                    }))
                    .child(
                        div()
                            .min_w_full()
                            .min_h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .children(active_img.map(|image| {
                                div()
                                    .w(px(disp_w))
                                    .h(px(disp_h))
                                    .flex_shrink_0()
                                    .bg(gpui::rgb(0xffffff))
                                    .shadow_lg()
                                    .child(img(image).size_full().object_fit(ObjectFit::Contain))
                            })),
                    )
            }
        };

        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .bg(t.overlay_bg)
                .p(px(22.0))
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.close_preview(cx);
                }))
                .child(
                    div()
                        .size_full()
                        .rounded(px(10.0))
                        .bg(t.panel_bg)
                        .border_1()
                        .border_color(t.border_subtle)
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .min_h(px(48.0))
                                .px(px(14.0))
                                .py(px(6.0))
                                .bg(t.bar_bg)
                                .border_b_1()
                                .border_color(t.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(t.text_primary)
                                                .whitespace_nowrap()
                                                .child(l.preview_title(idx + 1, total, orig_no)),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(px(12.0))
                                                .text_color(t.text_muted)
                                                .truncate()
                                                .child(file_name),
                                        )
                                        .when(is_loading_hd, |el| {
                                            el.child(
                                                div()
                                                    .flex_shrink_0()
                                                    .px(px(8.0))
                                                    .py(px(2.0))
                                                    .rounded(px(10.0))
                                                    .bg(t.accent_soft)
                                                    .text_size(px(10.0))
                                                    .text_color(t.accent)
                                                    .whitespace_nowrap()
                                                    .child(l.preview_loading_hd()),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(self.compact_button("pv-zoom-out", "−", l.tip_zoom_out(), Some("Ctrl+-"), cx.listener(|this, _, _, cx| this.change_preview_zoom(-0.2, cx))))
                                        .child(self.compact_button("pv-zoom-fit", zoom_label, l.preview_tip_fit(), Some("Ctrl+0"), cx.listener(|this, _, _, cx| this.reset_preview_zoom(cx))))
                                        .child(self.compact_button("pv-zoom-in", "＋", l.tip_zoom_in(), Some("Ctrl++"), cx.listener(|this, _, _, cx| this.change_preview_zoom(0.2, cx))))
                                        .child(div().w(px(1.0)).h(px(18.0)).mx(px(4.0)).bg(t.border))
                                        .child(self.compact_button("pv-rot-left", l.btn_rotate_left(), l.tip_rotate_left(), Some("L"), cx.listener(|this, _, _, cx| this.rotate_selection(-90, cx))))
                                        .child(self.compact_button("pv-rot-right", l.btn_rotate_right(), l.tip_rotate_right(), Some("R"), cx.listener(|this, _, _, cx| this.rotate_selection(90, cx))))
                                        .child(div().w(px(1.0)).h(px(18.0)).mx(px(4.0)).bg(t.border))
                                        .child(
                                            div()
                                                .id("pv-close")
                                                .min_h(px(28.0))
                                                .px(px(10.0))
                                                .py(px(3.0))
                                                .rounded(px(5.0))
                                                .bg(t.card_bg)
                                                .border_1()
                                                .border_color(t.border)
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(11.0))
                                                .text_color(t.text_primary)
                                                .whitespace_nowrap()
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                                                .tooltip(build_tooltip(
                                                    l.preview_tip_close(),
                                                    Some("Esc"),
                                                    t,
                                                    l.ui_font(),
                                                ))
                                                .on_click(cx.listener(|this, _, _, cx| this.close_preview(cx)))
                                                .child(l.btn_close()),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .bg(t.bg)
                                .flex()
                                .child(body_element)
                                .when(can_prev, |el| {
                                    el.child(
                                        div()
                                            .id("pv-prev-page")
                                            .absolute()
                                            .left(px(12.0))
                                            .top(px(200.0))
                                            .w(px(38.0))
                                            .h(px(54.0))
                                            .rounded(px(8.0))
                                            .bg(t.toast_bg)
                                            .border_1()
                                            .border_color(t.border_subtle)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(20.0))
                                            .text_color(t.text_primary)
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(t.card_hover).border_color(t.accent))
                                            .tooltip(build_tooltip(
                                                l.preview_tip_prev(),
                                                Some("←"),
                                                t,
                                                l.ui_font(),
                                            ))
                                            .on_click(cx.listener(|this, _, _, cx| this.step_preview(-1, cx)))
                                            .child("‹"),
                                    )
                                })
                                .when(can_next, |el| {
                                    el.child(
                                        div()
                                            .id("pv-next-page")
                                            .absolute()
                                            .right(px(12.0))
                                            .top(px(200.0))
                                            .w(px(38.0))
                                            .h(px(54.0))
                                            .rounded(px(8.0))
                                            .bg(t.toast_bg)
                                            .border_1()
                                            .border_color(t.border_subtle)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(20.0))
                                            .text_color(t.text_primary)
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(t.card_hover).border_color(t.accent))
                                            .tooltip(build_tooltip(
                                                l.preview_tip_next(),
                                                Some("→"),
                                                t,
                                                l.ui_font(),
                                            ))
                                            .on_click(cx.listener(|this, _, _, cx| this.step_preview(1, cx)))
                                            .child("›"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .min_h(px(30.0))
                                .px(px(14.0))
                                .py(px(4.0))
                                .bg(t.bar_bg)
                                .border_t_1()
                                .border_color(t.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(10.0))
                                        .text_color(t.text_muted)
                                        .truncate()
                                        .child(full_path),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .text_size(px(10.0))
                                        .text_color(t.text_muted)
                                        .truncate()
                                        .child(l.preview_shortcuts_hint()),
                                ),
                        ),
                ),
        )
    }

    fn render_status_bar(&self) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;

        div()
            .min_h(px(28.0))
            .w_full()
            .px(px(12.0))
            .py(px(4.0))
            .bg(t.bar_bg)
            .border_t_1()
            .border_color(t.border)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .min_w_0()
                    .text_size(px(10.0))
                    .text_color(t.text_muted)
                    .truncate()
                    .child(self.selection_text()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(10.0))
                    .text_color(t.warning)
                    .whitespace_nowrap()
                    .when(self.is_dirty, |el| el.child(l.status_unsaved())),
            )
            .child(
                div()
                    .min_w_0()
                    .text_size(px(10.0))
                    .text_color(t.text_muted)
                    .truncate()
                    .child(l.status_drop_hint()),
            )
    }

    fn render_password_modal(
        &self,
        prompt: &PasswordPromptState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;

        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(t.overlay_bg)
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(380.0))
                    .p(px(20.0))
                    .rounded(px(10.0))
                    .bg(t.panel_bg)
                    .border_1()
                    .border_color(t.border_subtle)
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_primary)
                            .child(l.password_modal_title()),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.text_secondary)
                            .child(l.password_modal_prompt(&prompt.file_name)),
                    )
                    .when(prompt.is_retry, |el| {
                        el.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(t.danger)
                                .child(l.password_modal_retry()),
                        )
                    })
                    .child(self.prompt_password_input.clone())
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("pw-cancel")
                                    .h(px(32.0))
                                    .px(px(14.0))
                                    .rounded(px(6.0))
                                    .bg(t.card_bg)
                                    .border_1()
                                    .border_color(t.border_subtle)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(12.0))
                                    .text_color(t.text_primary)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cancel_password_prompt(window, cx);
                                    }))
                                    .child(l.btn_cancel()),
                            )
                            .child(
                                div()
                                    .id("pw-ok")
                                    .h(px(32.0))
                                    .px(px(16.0))
                                    .rounded(px(6.0))
                                    .bg(t.accent)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.accent_text)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.accent_hover))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.submit_password_prompt(window, cx);
                                    }))
                                    .child(l.btn_open_action()),
                            ),
                    ),
            )
    }

    fn render_busy_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;

        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(t.overlay_bg)
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(330.0))
                    .p(px(22.0))
                    .rounded(px(10.0))
                    .bg(t.card_bg)
                    .border_1()
                    .border_color(t.border_subtle)
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        div()
                            .w_full()
                            .h(px(4.0))
                            .rounded(px(2.0))
                            .bg(t.accent),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_size(px(13.0))
                            .text_color(t.text_primary)
                            .text_center()
                            .child(self.busy_text.clone()),
                    )
                    .child(
                        div()
                            .id("busy-cancel")
                            .min_h(px(30.0))
                            .px(px(16.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(t.card_elevated)
                            .border_1()
                            .border_color(t.border_subtle)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .text_color(t.text_primary)
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.card_hover))
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_operation(cx)))
                            .child(l.btn_cancel()),
                    ),
            )
    }

    fn render_toast(&self, msg: &str) -> impl IntoElement {
        let t = self.theme;
        let right_offset = if self.has_document() && self.preview.is_none() {
            px(282.0)
        } else {
            px(18.0)
        };
        div()
            .absolute()
            .right(right_offset)
            .bottom(px(42.0))
            .px(px(14.0))
            .py(px(9.0))
            .rounded(px(18.0))
            .bg(t.toast_bg)
            .border_1()
            .border_color(t.border_subtle)
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.success)
                    .child("✓"),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(t.text_primary)
                    .child(msg.to_string()),
            )
    }
}

impl Render for MainView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;

        let mut root = div()
            .id("pdf-workspace-root")
            .key_context("PdfWorkspace")
            .track_focus(&self.focus_handle(cx))
            .font(self.lang.ui_font())
            .relative()
            .size_full()
            .bg(t.bg)
            .text_color(t.text_primary)
            .flex()
            .flex_col()
            .on_drop(cx.listener(Self::handle_external_drop))
            .on_action(cx.listener(|this, _: &NewWorkspace, _, cx| this.new_workspace(cx)))
            .on_action(cx.listener(|this, _: &OpenFiles, _, cx| this.open_files_dialog(cx)))
            .on_action(cx.listener(|this, _: &AddFiles, _, cx| this.add_files_dialog(cx)))
            .on_action(cx.listener(|this, _: &SavePdf, _, cx| this.save_pdf(cx)))
            .on_action(cx.listener(|this, _: &UndoAction, _, cx| this.undo(cx)))
            .on_action(cx.listener(|this, _: &RedoAction, _, cx| this.redo(cx)))
            .on_action(cx.listener(|this, _: &DeleteSelected, _, cx| this.delete_selected(cx)))
            .on_action(cx.listener(|this, _: &SelectAllPages, _, cx| this.select_all(cx)))
            .on_action(cx.listener(|this, _: &ClearSelection, _, cx| this.clear_selection(cx)))
            .on_action(cx.listener(|this, _: &SelectPrevPage, _, cx| this.select_relative_page(-1, false, cx)))
            .on_action(cx.listener(|this, _: &SelectNextPage, _, cx| this.select_relative_page(1, false, cx)))
            .on_action(cx.listener(|this, _: &ExtendSelectPrevPage, _, cx| this.select_relative_page(-1, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendSelectNextPage, _, cx| this.select_relative_page(1, true, cx)))
            .on_action(cx.listener(|this, _: &SelectFirstPage, _, cx| this.select_boundary_page(false, cx)))
            .on_action(cx.listener(|this, _: &SelectLastPage, _, cx| this.select_boundary_page(true, cx)))
            .on_action(cx.listener(|this, _: &MovePrevAction, _, cx| this.move_selection_one_step(-1, cx)))
            .on_action(cx.listener(|this, _: &MoveNextAction, _, cx| this.move_selection_one_step(1, cx)))
            .on_action(cx.listener(|this, _: &RotateLeftAction, _, cx| this.rotate_selection(-90, cx)))
            .on_action(cx.listener(|this, _: &RotateRightAction, _, cx| this.rotate_selection(90, cx)))
            .on_action(cx.listener(|this, _: &ZoomInAction, _, cx| this.change_zoom(0.1, cx)))
            .on_action(cx.listener(|this, _: &ZoomOutAction, _, cx| this.change_zoom(-0.1, cx)))
            .on_action(cx.listener(|this, _: &ResetZoomAction, _, cx| this.reset_zoom(cx)))
            .on_action(cx.listener(|this, _: &OpenPreviewAction, _, cx| this.open_preview_from_shortcut(cx)))
            .child(self.render_top_bar(cx));

        if self.has_document() {
            root = root.child(self.render_editor_view(cx));
        } else {
            root = root.child(self.render_home_view(cx));
        }

        root = root.child(self.render_status_bar());

        if let Some(preview_overlay) = self.render_preview_modal(cx) {
            root = root.child(preview_overlay);
        }

        if let Some(msg) = self.notification_message.as_deref() {
            root = root.child(self.render_toast(msg));
        }

        if self.is_lang_menu_open {
            root = root.child(self.render_language_menu(cx));
        }

        if let Some(prompt) = &self.password_prompt {
            root = root.child(self.render_password_modal(prompt, cx));
        } else if self.is_busy {
            root = root.child(self.render_busy_overlay(cx));
        }

        root
    }
}

fn decode_png_to_render_image(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let mut bgra = img.into_raw();
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let buf = image::ImageBuffer::from_raw(w, h, bgra)?;
    let frame = Frame::new(buf);
    Some(Arc::new(RenderImage::new(SmallVec::from_elem(frame, 1))))
}
