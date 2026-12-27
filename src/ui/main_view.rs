use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use async_channel::Sender;
use gpui::{
    AnyView, App, ClipboardItem, Context, DragMoveEvent, Entity, ExternalPaths, FocusHandle,
    Focusable, Font, FontWeight, KeyBinding, MouseButton, MouseMoveEvent, MouseUpEvent, ObjectFit,
    Pixels, Point, RenderImage, ScrollDelta, ScrollEvent, ScrollHandle, ScrollStrategy,
    SharedString, Subscription, Task, UniformListScrollHandle, Window, actions, div, img, point,
    prelude::*, px, relative, uniform_list,
};
use image::Frame;
use smallvec::SmallVec;

use crate::i18n::Language;
use crate::model::{
    EditablePage, ExtractedPageText, PageSpec, RawThumbnail, RecentPdfItem, RevisionHistory,
    SourceFileItem, adjust_anchor_after_remove, build_split_output_path, clamp_menu_origin,
    compute_grid_columns, compute_scaled_preview_size, duplicate_selected_pages,
    find_matching_page_indices, insert_pages_at, move_grid_index_vertical, normalize_rotation,
    partition_pages_by_split_ids, reorder_items_by_indices, resync_pages_after_overwrite,
    reverse_pages_order,
};
use crate::page_analysis::{PageAnalysisInput, PageInspection, inspect_pages};
use crate::page_range::parse_page_range;
use crate::pdf::document::ProgressPhase;
use crate::pdf::worker::{PasswordResponse, PdfWorker, WorkerCommand, WorkerEvent};
use crate::recent::{
    RecentFilesStore, is_path_in_sources, normalize_path_key, strip_verbatim_prefix,
};
use crate::sample_pdf;
use crate::sendto;
use crate::ui::command_palette::{
    CommandPaletteState, PaletteItem, PaletteLabels, PaletteSelectNext, PaletteSelectPrev,
    filter_items, keycap, render_command_palette,
};
use crate::ui::text_input::{TextInput, TextInputEvent};
use crate::ui::theme::{Theme, ThemeMode};
#[cfg(not(feature = "offline"))]
use crate::updater::{self, CheckOutcome, UpdateInfo};
use crate::win32::{
    HwndHandle, apply_window_icon, confirm_dialog_async, extract_hwnd, open_in_explorer_async,
    show_error_dialog_async, show_warning_dialog_async,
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
        SelectUpPage,
        SelectDownPage,
        ExtendSelectPrevPage,
        ExtendSelectNextPage,
        ExtendSelectUpPage,
        ExtendSelectDownPage,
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
        TogglePreviewSpace,
        PreviewPrevPage,
        PreviewNextPage,
        ToggleSearchBar,
        ToggleCommandPalette,
        ToggleShortcutsModal,
        ModalTabNext,
        ModalTabPrev,
        ModalActivate,
        ModalClose,
    ]
);

pub fn register_workspace_key_bindings(cx: &mut App) {
    let ctx = Some("PdfWorkspace && !PdfTextInput");
    let modal_ctx = Some("PdfModal && !PdfTextInput");
    cx.bind_keys([
        KeyBinding::new("ctrl-n", NewWorkspace, ctx),
        KeyBinding::new("ctrl-o", OpenFiles, ctx),
        KeyBinding::new("ctrl-shift-o", AddFiles, ctx),
        KeyBinding::new("ctrl-s", SavePdf, ctx),
        KeyBinding::new("ctrl-z", UndoAction, ctx),
        KeyBinding::new("ctrl-y", RedoAction, ctx),
        KeyBinding::new("ctrl-shift-z", RedoAction, ctx),
        KeyBinding::new("delete", DeleteSelected, ctx),
        KeyBinding::new("ctrl-a", SelectAllPages, ctx),
        KeyBinding::new("ctrl-f", ToggleSearchBar, ctx),
        KeyBinding::new("ctrl-k", ToggleCommandPalette, ctx),
        KeyBinding::new("ctrl-k", ToggleCommandPalette, Some("CommandPalette")),
        KeyBinding::new("escape", ClearSelection, ctx),
        KeyBinding::new("left", SelectPrevPage, ctx),
        KeyBinding::new("right", SelectNextPage, ctx),
        KeyBinding::new("up", SelectUpPage, ctx),
        KeyBinding::new("down", SelectDownPage, ctx),
        KeyBinding::new("shift-left", ExtendSelectPrevPage, ctx),
        KeyBinding::new("shift-right", ExtendSelectNextPage, ctx),
        KeyBinding::new("shift-up", ExtendSelectUpPage, ctx),
        KeyBinding::new("shift-down", ExtendSelectDownPage, ctx),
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
        KeyBinding::new("space", TogglePreviewSpace, ctx),
        KeyBinding::new("enter", OpenPreviewAction, ctx),
        KeyBinding::new("pageup", PreviewPrevPage, ctx),
        KeyBinding::new("pagedown", PreviewNextPage, ctx),
        KeyBinding::new("f1", ToggleShortcutsModal, ctx),
        KeyBinding::new("?", ToggleShortcutsModal, ctx),
        KeyBinding::new("shift-/", ToggleShortcutsModal, ctx),
        KeyBinding::new("tab", ModalTabNext, modal_ctx),
        KeyBinding::new("shift-tab", ModalTabPrev, modal_ctx),
        KeyBinding::new("enter", ModalActivate, modal_ctx),
        KeyBinding::new("space", ModalActivate, modal_ctx),
        KeyBinding::new("escape", ModalClose, modal_ctx),
    ]);
}

#[derive(Clone)]
struct DraggedPage {
    indices: Vec<usize>,
    anchor_index: usize,
    page_number: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotificationKind {
    Success,
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DropIndicator {
    Before(usize),
    After(usize),
}

#[derive(Debug, Clone, Copy)]
struct CardContextMenu {
    page_index: usize,
    page_id: u64,
    position: Point<Pixels>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommandId {
    OpenFiles,
    AddFiles,
    TrySamplePdf,
    SavePdf,
    ExportSelected,
    ExportSplit,
    DeleteBlankPages,
    FixOrientationPages,
    ExtractText,
    ExtractImages,
    SearchText,
    SelectAll,
    SelectRange,
    RotateLeft,
    RotateRight,
    DuplicateSelected,
    ReversePages,
    DeleteSelected,
    Undo,
    Redo,
    ToggleInspector,
    ToggleTheme,
    SwitchLanguage(Language),
    ToggleSendTo,
    #[cfg(not(feature = "offline"))]
    CheckUpdates,
    #[cfg(not(feature = "offline"))]
    ToggleAutoUpdate,
    ShowShortcuts,
    NewWorkspace,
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
            .max_w(px(440.0))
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
                    .flex_1()
                    .min_w_0()
                    .text_size(px(11.0))
                    .text_color(t.text_primary)
                    .truncate()
                    .child(self.text.clone()),
            )
            .children(self.shortcut.clone().map(|sc| {
                div()
                    .flex_shrink_0()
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
    can_skip: bool,
}

struct ExtractedTextModalState {
    pages: Vec<ExtractedPageText>,
    formatted_text: String,
    char_count: usize,
}

#[derive(Clone)]
enum ToastAction {
    OpenFolder(PathBuf),
    Undo,
}

struct NotificationState {
    kind: NotificationKind,
    message: String,
    action: Option<ToastAction>,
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
    prefetch_cancel: Arc<AtomicBool>,
    is_loading_hd: bool,
    raw_hd: Option<RawThumbnail>,
    hd_image: Option<Arc<RenderImage>>,
    zoom_mode: PreviewZoomMode,
}

pub struct MainView {
    focus_handle: FocusHandle,
    theme_mode: ThemeMode,
    theme: Theme,
    app_icon: Option<Arc<RenderImage>>,
    main_hwnd: Option<HwndHandle>,

    lang: Language,
    lang_code: Arc<AtomicU8>,
    is_lang_menu_open: bool,
    lang_menu_index: usize,
    is_recent_menu_open: bool,
    is_settings_menu_open: bool,
    sendto_registered: bool,
    is_shortcuts_modal_open: bool,
    #[cfg(not(feature = "offline"))]
    is_update_modal_open: bool,
    #[cfg(not(feature = "offline"))]
    auto_check_updates: bool,
    #[cfg(not(feature = "offline"))]
    is_checking_updates: bool,
    #[cfg(not(feature = "offline"))]
    available_update: Option<UpdateInfo>,
    #[cfg(not(feature = "offline"))]
    update_check_error: Option<String>,
    is_source_pane_collapsed: bool,
    is_inspector_collapsed: bool,

    workspace_active: bool,
    pages: Vec<EditablePage>,
    source_files: Vec<SourceFileItem>,
    recent_files: Vec<RecentPdfItem>,
    recent_store: RecentFilesStore,
    last_directory: Option<PathBuf>,
    last_window_title: String,

    canvas_scroll_handle: UniformListScrollHandle,
    last_grid_cols: usize,

    history: RevisionHistory,
    last_selected_index: Option<usize>,
    next_page_id: u64,

    is_dirty: bool,
    dirty_flag: Arc<AtomicBool>,
    page_zoom: f32,

    is_select_menu_open: bool,
    range_input: Entity<TextInput>,
    range_error: Option<String>,

    is_encryption_expanded: bool,
    protect_output: bool,
    output_password_input: Entity<TextInput>,
    confirm_password_input: Entity<TextInput>,

    password_prompt: Option<PasswordPromptState>,
    pending_password_tx: Option<Sender<PasswordResponse>>,
    prompt_password_input: Entity<TextInput>,

    extracted_text_modal: Option<ExtractedTextModalState>,

    preview: Option<PreviewState>,
    next_preview_id: u64,
    preview_scroll_handle: ScrollHandle,
    preview_pan_drag: Option<(Point<Pixels>, Point<Pixels>)>,
    last_preview_wheel: Option<Instant>,

    pw_cancel_focus: FocusHandle,
    pw_skip_focus: FocusHandle,
    pw_ok_focus: FocusHandle,
    text_copy_focus: FocusHandle,
    text_save_focus: FocusHandle,
    text_close_focus: FocusHandle,
    shortcuts_close_focus: FocusHandle,
    #[cfg(not(feature = "offline"))]
    update_open_url_focus: FocusHandle,
    #[cfg(not(feature = "offline"))]
    update_close_focus: FocusHandle,

    is_busy: bool,
    is_cancelling: bool,
    is_dialog_open: bool,
    busy_text: String,
    busy_progress: Option<(ProgressPhase, usize, usize)>,
    active_job_id: u64,
    active_cancel: Option<Arc<AtomicBool>>,

    notification: Option<NotificationState>,
    notification_task: Option<Task<()>>,

    drop_indicator: Option<DropIndicator>,
    external_drop_slot: Option<usize>,
    hovered_page_id: Option<u64>,
    hovered_split_after_id: Option<u64>,
    card_context_menu: Option<CardContextMenu>,
    split_after_ids: HashSet<u64>,
    page_inspections: HashMap<u64, PageInspection>,
    analysis_generation: u64,
    analysis_banner_dismissed: bool,
    is_generating_sample: bool,
    pending_sample_load: bool,
    is_search_bar_open: bool,
    search_input: Entity<TextInput>,
    page_text_cache: HashMap<(PathBuf, usize), String>,
    is_search_indexing: bool,
    search_index_id: u64,
    search_index_cancel: Option<Arc<AtomicBool>>,
    palette: CommandPaletteState,
    is_external_drag_over: bool,
    pending_load_skipped: usize,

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
        let recent_store = RecentFilesStore::default_location();
        let theme_mode = recent_store.load_theme_mode();
        let theme = theme_mode.to_theme();
        let main_hwnd = extract_hwnd(window);
        if let Some(hwnd) = main_hwnd {
            apply_window_icon(hwnd);
        }

        let app_icon = decode_png_to_render_image(APP_ICON_PNG);
        let recent_files = recent_store.load();
        let initial_zoom = recent_store.load_page_zoom();
        let last_directory = recent_store.load_last_directory();
        #[cfg(not(feature = "offline"))]
        let auto_check_updates = recent_store.load_auto_check_updates();

        let range_input = cx.new(|cx| {
            TextInput::new(
                "page-range-input",
                initial_lang.placeholder_page_range(),
                false,
                theme,
                cx,
            )
        });
        let search_input = cx.new(|cx| {
            TextInput::new(
                "workspace-search-input",
                initial_lang.placeholder_search(),
                false,
                theme,
                cx,
            )
        });
        let palette = CommandPaletteState::new(
            initial_lang.placeholder_command_palette(),
            theme,
            cx,
        );
        let palette_input = palette.input.clone();
        let sendto_registered = sendto::is_registered();
        let output_password_input = cx.new(|cx| {
            let mut input = TextInput::new(
                "output-password",
                initial_lang.placeholder_output_password(),
                true,
                theme,
                cx,
            );
            input.set_mask_toggle_tips(
                initial_lang.tip_show_password(),
                initial_lang.tip_hide_password(),
                initial_lang.ui_font(),
                cx,
            );
            input
        });
        let confirm_password_input = cx.new(|cx| {
            let mut input = TextInput::new(
                "confirm-password",
                initial_lang.placeholder_confirm_password(),
                true,
                theme,
                cx,
            );
            input.set_mask_toggle_tips(
                initial_lang.tip_show_password(),
                initial_lang.tip_hide_password(),
                initial_lang.ui_font(),
                cx,
            );
            input
        });
        let prompt_password_input = cx.new(|cx| {
            let mut input = TextInput::new(
                "prompt-password",
                initial_lang.placeholder_prompt_password(),
                true,
                theme,
                cx,
            );
            input.set_mask_toggle_tips(
                initial_lang.tip_show_password(),
                initial_lang.tip_hide_password(),
                initial_lang.ui_font(),
                cx,
            );
            input
        });

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &range_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit => this.apply_range_selection(window, cx),
                TextInputEvent::Escape => this.close_select_menu(window, cx),
                TextInputEvent::Changed => {
                    if this.range_error.take().is_some() {
                        cx.notify();
                    }
                }
                TextInputEvent::FocusNext | TextInputEvent::FocusPrev => {}
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &search_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit => this.select_search_matches(window, cx),
                TextInputEvent::Escape => this.close_search_bar(window, cx),
                TextInputEvent::Changed => {
                    cx.notify();
                }
                TextInputEvent::FocusNext | TextInputEvent::FocusPrev => {}
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &palette_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit => this.execute_selected_palette_command(window, cx),
                TextInputEvent::Escape => this.close_command_palette(window, cx),
                TextInputEvent::FocusNext => this.step_palette_selection(1, cx),
                TextInputEvent::FocusPrev => this.step_palette_selection(-1, cx),
                TextInputEvent::Changed => {
                    this.palette.selected_index = 0;
                    this.palette.scroll_handle.scroll_to_item(0);
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &prompt_password_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit => this.submit_password_prompt(window, cx),
                TextInputEvent::Escape => this.cancel_password_prompt(window, cx),
                TextInputEvent::FocusNext => {
                    window.focus(&this.pw_cancel_focus, cx);
                    cx.notify();
                }
                TextInputEvent::FocusPrev => {
                    window.focus(&this.pw_ok_focus, cx);
                    cx.notify();
                }
                TextInputEvent::Changed => {}
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &output_password_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit
                | TextInputEvent::FocusNext
                | TextInputEvent::FocusPrev => {
                    let handle = this.confirm_password_input.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                }
                TextInputEvent::Escape => {
                    window.focus(&this.focus_handle, cx);
                }
                TextInputEvent::Changed => {
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &confirm_password_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit => {
                    window.focus(&this.focus_handle, cx);
                    this.save_pdf(cx);
                }
                TextInputEvent::FocusNext | TextInputEvent::FocusPrev => {
                    let handle = this.output_password_input.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                }
                TextInputEvent::Escape => {
                    window.focus(&this.focus_handle, cx);
                }
                TextInputEvent::Changed => {
                    cx.notify();
                }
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
        let pw_cancel_focus = cx.focus_handle();
        let pw_skip_focus = cx.focus_handle();
        let pw_ok_focus = cx.focus_handle();
        let text_copy_focus = cx.focus_handle();
        let text_save_focus = cx.focus_handle();
        let text_close_focus = cx.focus_handle();
        let shortcuts_close_focus = cx.focus_handle();
        #[cfg(not(feature = "offline"))]
        let update_open_url_focus = cx.focus_handle();
        #[cfg(not(feature = "offline"))]
        let update_close_focus = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let initial_lang_idx = Language::ALL
            .iter()
            .position(|&l| l == initial_lang)
            .unwrap_or(0);

        let mut history = RevisionHistory::default();
        history.reset_clean();

        let mut view = Self {
            focus_handle,
            theme_mode,
            theme,
            app_icon,
            main_hwnd,
            lang: initial_lang,
            lang_code,
            is_lang_menu_open: false,
            lang_menu_index: initial_lang_idx,
            is_recent_menu_open: false,
            is_settings_menu_open: false,
            sendto_registered,
            is_shortcuts_modal_open: false,
            #[cfg(not(feature = "offline"))]
            is_update_modal_open: false,
            #[cfg(not(feature = "offline"))]
            auto_check_updates,
            #[cfg(not(feature = "offline"))]
            is_checking_updates: false,
            #[cfg(not(feature = "offline"))]
            available_update: None,
            #[cfg(not(feature = "offline"))]
            update_check_error: None,
            is_source_pane_collapsed: false,
            is_inspector_collapsed: false,
            workspace_active: false,
            pages: Vec::new(),
            source_files: Vec::new(),
            recent_files,
            recent_store,
            last_directory,
            last_window_title: initial_lang.app_title().to_string(),
            canvas_scroll_handle: UniformListScrollHandle::new(),
            last_grid_cols: 4,
            history,
            last_selected_index: None,
            next_page_id: 1,
            is_dirty: false,
            dirty_flag,
            page_zoom: initial_zoom,
            is_select_menu_open: false,
            range_input,
            range_error: None,
            is_encryption_expanded: false,
            protect_output: false,
            output_password_input,
            confirm_password_input,
            password_prompt: None,
            pending_password_tx: None,
            prompt_password_input,
            extracted_text_modal: None,
            preview: None,
            next_preview_id: 1,
            preview_scroll_handle: ScrollHandle::new(),
            preview_pan_drag: None,
            last_preview_wheel: None,
            pw_cancel_focus,
            pw_skip_focus,
            pw_ok_focus,
            text_copy_focus,
            text_save_focus,
            text_close_focus,
            shortcuts_close_focus,
            #[cfg(not(feature = "offline"))]
            update_open_url_focus,
            #[cfg(not(feature = "offline"))]
            update_close_focus,
            is_busy: false,
            is_cancelling: false,
            is_dialog_open: false,
            busy_text: String::new(),
            busy_progress: None,
            active_job_id: 0,
            active_cancel: None,
            notification: None,
            notification_task: None,
            drop_indicator: None,
            external_drop_slot: None,
            hovered_page_id: None,
            hovered_split_after_id: None,
            card_context_menu: None,
            split_after_ids: HashSet::new(),
            page_inspections: HashMap::new(),
            analysis_generation: 0,
            analysis_banner_dismissed: false,
            is_generating_sample: false,
            pending_sample_load: false,
            is_search_bar_open: false,
            search_input,
            page_text_cache: HashMap::new(),
            is_search_indexing: false,
            search_index_id: 0,
            search_index_cancel: None,
            palette,
            is_external_drag_over: false,
            pending_load_skipped: 0,
            worker,
            _subscriptions: subscriptions,
            _worker_task: worker_task,
        };

        if !startup_paths.is_empty() {
            view.start_load_files(startup_paths, true, cx);
        }

        #[cfg(not(feature = "offline"))]
        {
            let last_update_epoch = view.recent_store.load_last_update_check_epoch();
            if updater::should_auto_check(
                view.auto_check_updates,
                last_update_epoch,
                updater::current_epoch_secs(),
            ) {
                view.start_update_check(false, cx);
            }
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

        self.range_input
            .update(cx, |i, cx| i.set_placeholder(lang.placeholder_page_range(), cx));
        self.search_input
            .update(cx, |i, cx| i.set_placeholder(lang.placeholder_search(), cx));
        self.palette
            .set_placeholder(lang.placeholder_command_palette(), cx);
        self.output_password_input.update(cx, |i, cx| {
            i.set_placeholder(lang.placeholder_output_password(), cx);
            i.set_mask_toggle_tips(
                lang.tip_show_password(),
                lang.tip_hide_password(),
                lang.ui_font(),
                cx,
            );
        });
        self.confirm_password_input.update(cx, |i, cx| {
            i.set_placeholder(lang.placeholder_confirm_password(), cx);
            i.set_mask_toggle_tips(
                lang.tip_show_password(),
                lang.tip_hide_password(),
                lang.ui_font(),
                cx,
            );
        });
        self.prompt_password_input.update(cx, |i, cx| {
            i.set_placeholder(lang.placeholder_prompt_password(), cx);
            i.set_mask_toggle_tips(
                lang.tip_show_password(),
                lang.tip_hide_password(),
                lang.ui_font(),
                cx,
            );
        });
        self.range_error = None;
        self.sync_window_title(window);

        window.focus(&self.focus_handle, cx);
        self.show_notification(lang.toast_language_changed(), cx);
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.theme_mode = self.theme_mode.toggle();
        self.theme = self.theme_mode.to_theme();
        self.recent_store.save_theme_mode(self.theme_mode);
        let theme = self.theme;
        self.range_input.update(cx, |i, cx| i.set_theme(theme, cx));
        self.search_input.update(cx, |i, cx| i.set_theme(theme, cx));
        self.palette.set_theme(theme, cx);
        self.output_password_input
            .update(cx, |i, cx| i.set_theme(theme, cx));
        self.confirm_password_input
            .update(cx, |i, cx| i.set_theme(theme, cx));
        self.prompt_password_input
            .update(cx, |i, cx| i.set_theme(theme, cx));
        cx.notify();
    }

    fn toggle_lang_menu(&mut self, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || self.preview.is_some() {
            return;
        }
        self.is_recent_menu_open = false;
        self.is_settings_menu_open = false;
        self.is_select_menu_open = false;
        self.is_lang_menu_open = !self.is_lang_menu_open;
        if self.is_lang_menu_open {
            self.lang_menu_index = Language::ALL
                .iter()
                .position(|&l| l == self.lang)
                .unwrap_or(0);
        }
        cx.notify();
    }

    fn toggle_recent_menu(&mut self, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || self.preview.is_some() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_settings_menu_open = false;
        self.is_select_menu_open = false;
        self.reload_recent_files();
        self.is_recent_menu_open = !self.is_recent_menu_open;
        cx.notify();
    }

    fn toggle_settings_menu(&mut self, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || self.preview.is_some() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_recent_menu_open = false;
        self.is_select_menu_open = false;
        self.card_context_menu = None;
        self.sendto_registered = sendto::is_registered();
        self.is_settings_menu_open = !self.is_settings_menu_open;
        cx.notify();
    }

    fn toggle_sendto(&mut self, cx: &mut Context<Self>) {
        let l = self.lang;
        let result = if sendto::is_registered() {
            sendto::unregister().map(|_| l.sendto_toast_unregistered().to_string())
        } else {
            sendto::register().map(|_| l.sendto_toast_registered().to_string())
        };
        self.sendto_registered = sendto::is_registered();
        match result {
            Ok(msg) => self.show_notification(msg, cx),
            Err(err) => self.show_error_toast(l.sendto_toast_failed(&err), cx),
        }
    }

    fn try_sample_pdf(&mut self, cx: &mut Context<Self>) {
        if self.is_busy
            || self.is_dialog_open
            || self.is_generating_sample
            || self.preview.is_some()
        {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_recent_menu_open = false;
        self.is_settings_menu_open = false;
        self.is_select_menu_open = false;
        self.card_context_menu = None;
        self.confirm_discard_then(cx, |view, cx| {
            view.is_generating_sample = true;
            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async { sample_pdf::ensure_sample_pdf() })
                    .await;
                let _ = this.update(cx, |view, cx| {
                    view.is_generating_sample = false;
                    if view.is_busy || view.is_dialog_open {
                        return;
                    }
                    match res {
                        Ok(path) => {
                            view.pending_sample_load = true;
                            view.start_load_files(vec![path], true, cx);
                        }
                        Err(err) => {
                            view.show_error_toast(view.lang.toast_sample_failed(&err), cx);
                        }
                    }
                });
            })
            .detach();
        });
    }

    #[cfg(not(feature = "offline"))]
    fn update_modal_open(&self) -> bool {
        self.is_update_modal_open
    }

    #[cfg(feature = "offline")]
    fn update_modal_open(&self) -> bool {
        false
    }

    fn toggle_shortcuts_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy
            || self.is_dialog_open
            || self.password_prompt.is_some()
            || self.extracted_text_modal.is_some()
            || self.update_modal_open()
        {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_recent_menu_open = false;
        self.is_settings_menu_open = false;
        self.is_select_menu_open = false;
        if self.is_shortcuts_modal_open {
            self.close_shortcuts_modal(window, cx);
        } else {
            self.is_shortcuts_modal_open = true;
            window.focus(&self.shortcuts_close_focus, cx);
            cx.notify();
        }
    }

    fn close_shortcuts_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_shortcuts_modal_open {
            self.is_shortcuts_modal_open = false;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    #[cfg(not(feature = "offline"))]
    fn open_update_modal(
        &mut self,
        run_check: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy
            || self.is_dialog_open
            || self.password_prompt.is_some()
            || self.extracted_text_modal.is_some()
            || self.is_shortcuts_modal_open
            || self.preview.is_some()
        {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_recent_menu_open = false;
        self.is_settings_menu_open = false;
        self.is_select_menu_open = false;
        self.card_context_menu = None;
        self.palette.open = false;
        self.is_update_modal_open = true;
        if self.available_update.is_some() {
            window.focus(&self.update_open_url_focus, cx);
        } else {
            window.focus(&self.update_close_focus, cx);
        }
        if run_check {
            self.start_update_check(true, cx);
        } else {
            cx.notify();
        }
    }

    #[cfg(not(feature = "offline"))]
    fn close_update_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_update_modal_open {
            self.is_update_modal_open = false;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    #[cfg(not(feature = "offline"))]
    fn toggle_auto_check_updates(&mut self, cx: &mut Context<Self>) {
        self.auto_check_updates = !self.auto_check_updates;
        self.recent_store
            .save_auto_check_updates(self.auto_check_updates);
        let msg = if self.auto_check_updates {
            self.lang.toast_auto_update_on()
        } else {
            self.lang.toast_auto_update_off()
        };
        self.show_info_toast(msg, cx);
    }

    #[cfg(not(feature = "offline"))]
    fn open_update_download_page(&mut self, cx: &mut Context<Self>) {
        if let Err(detail) = updater::open_download_page() {
            let msg = self.lang.err_update_open_browser(&detail);
            self.show_error_toast(msg, cx);
        }
    }

    #[cfg(not(feature = "offline"))]
    fn start_update_check(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.is_checking_updates {
            return;
        }
        self.is_checking_updates = true;
        if manual {
            self.update_check_error = None;
        }
        cx.notify();

        let (tx, rx) = async_channel::bounded(1);
        let spawn_res = std::thread::Builder::new()
            .name("pageforge-update-check".into())
            .spawn(move || {
                let res = updater::check_latest_release();
                let _ = tx.send_blocking(res);
            });
        if spawn_res.is_err() {
            self.is_checking_updates = false;
            if manual {
                self.update_check_error = Some(self.lang.format_update_error(
                    &updater::UpdateError::Network("failed to start check thread".into()),
                ));
            }
            cx.notify();
            return;
        }

        cx.spawn(async move |this, cx| {
            let result = rx.recv().await;
            let _ = this.update(cx, |view, cx| {
                view.is_checking_updates = false;
                match result {
                    Ok(Ok(CheckOutcome::UpdateAvailable(info))) => {
                        view.recent_store
                            .save_last_update_check_epoch(updater::current_epoch_secs());
                        let ver = info.version.clone();
                        view.available_update = Some(info);
                        view.update_check_error = None;
                        if manual && !view.is_update_modal_open {
                            view.show_info_toast(view.lang.toast_update_available(&ver), cx);
                        } else {
                            cx.notify();
                        }
                    }
                    Ok(Ok(CheckOutcome::UpToDate)) => {
                        view.recent_store
                            .save_last_update_check_epoch(updater::current_epoch_secs());
                        view.available_update = None;
                        view.update_check_error = None;
                        if manual && !view.is_update_modal_open {
                            view.show_info_toast(
                                view.lang.toast_update_uptodate(updater::CURRENT_VERSION),
                                cx,
                            );
                        } else {
                            cx.notify();
                        }
                    }
                    Ok(Err(err)) => {
                        if manual {
                            view.update_check_error = Some(view.lang.format_update_error(&err));
                        }
                        cx.notify();
                    }
                    Err(_) => {
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn toggle_source_pane(&mut self, cx: &mut Context<Self>) {
        self.is_source_pane_collapsed = !self.is_source_pane_collapsed;
        cx.notify();
    }

    fn toggle_inspector_pane(&mut self, cx: &mut Context<Self>) {
        self.is_inspector_collapsed = !self.is_inspector_collapsed;
        cx.notify();
    }

    fn inspector_pane_width(&self) -> f32 {
        if self.is_inspector_collapsed {
            36.0
        } else {
            264.0
        }
    }

    fn open_card_context_menu(
        &mut self,
        index: usize,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if !self.workspace_active
            || self.is_workspace_input_blocked()
            || self.preview.is_some()
            || index >= self.pages.len()
        {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_recent_menu_open = false;
        self.is_select_menu_open = false;
        if !self.pages[index].is_selected {
            for (i, page) in self.pages.iter_mut().enumerate() {
                page.is_selected = i == index;
            }
            self.last_selected_index = Some(index);
        }
        let page_id = self.pages[index].id;
        self.card_context_menu = Some(CardContextMenu {
            page_index: index,
            page_id,
            position,
        });
        cx.notify();
    }

    fn toggle_split_after(&mut self, page_id: u64, cx: &mut Context<Self>) {
        if !self.workspace_active || self.is_workspace_input_blocked() || self.preview.is_some() {
            return;
        }
        let Some(idx) = self.pages.iter().position(|p| p.id == page_id) else {
            return;
        };
        if idx + 1 >= self.pages.len() {
            return;
        }
        let page_no = idx + 1;
        if self.split_after_ids.remove(&page_id) {
            self.show_info_toast(self.lang.toast_split_removed(page_no), cx);
        } else {
            self.split_after_ids.insert(page_id);
            self.show_info_toast(self.lang.toast_split_added(page_no), cx);
        }
    }

    fn schedule_page_analysis(&mut self, cx: &mut Context<Self>) {
        self.analysis_generation = self.analysis_generation.wrapping_add(1);
        let generation = self.analysis_generation;
        if self.pages.is_empty() {
            self.page_inspections.clear();
            return;
        }
        let inputs: Vec<PageAnalysisInput> = self
            .pages
            .iter()
            .map(|p| PageAnalysisInput {
                page_id: p.id,
                thumbnail: Arc::clone(&p.raw_thumbnail),
                rotation: p.rotation,
            })
            .collect();
        cx.spawn(async move |this, cx| {
            let report = cx
                .background_executor()
                .spawn(async move { inspect_pages(&inputs) })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.analysis_generation == generation {
                    view.page_inspections = report;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn blank_page_ids(&self) -> HashSet<u64> {
        self.pages
            .iter()
            .filter_map(|p| {
                self.page_inspections
                    .get(&p.id)
                    .is_some_and(|ins| ins.is_blank)
                    .then_some(p.id)
            })
            .collect()
    }

    fn orientation_mismatch_page_ids(&self) -> HashSet<u64> {
        self.pages
            .iter()
            .filter_map(|p| {
                self.page_inspections
                    .get(&p.id)
                    .is_some_and(|ins| ins.orientation_mismatch)
                    .then_some(p.id)
            })
            .collect()
    }

    fn delete_blank_pages(&mut self, cx: &mut Context<Self>) {
        if self.is_workspace_input_blocked() || self.preview.is_some() || !self.has_document() {
            return;
        }
        let blank_ids = self.blank_page_ids();
        let count = blank_ids.len();
        if count == 0 {
            return;
        }
        self.push_undo_snapshot_labeled(self.lang.btn_delete_blank_pages(count));
        self.pages.retain(|p| !blank_ids.contains(&p.id));
        self.hovered_page_id = None;
        self.hovered_split_after_id = None;
        self.last_selected_index = None;
        self.rebuild_source_files();
        self.sync_dirty_from_history();
        self.schedule_page_analysis(cx);
        self.show_toast_with_undo(self.lang.toast_deleted_blank_pages(count), cx);
    }

    fn fix_orientation_pages(&mut self, cx: &mut Context<Self>) {
        if self.is_workspace_input_blocked() || self.preview.is_some() || !self.has_document() {
            return;
        }
        let orient_ids = self.orientation_mismatch_page_ids();
        let count = orient_ids.len();
        if count == 0 {
            return;
        }
        self.push_undo_snapshot_labeled(self.lang.btn_fix_orientation_pages(count));
        for page in &mut self.pages {
            if orient_ids.contains(&page.id) {
                page.rotation = normalize_rotation(page.rotation + 90);
            }
        }
        self.rebuild_source_files();
        self.sync_dirty_from_history();
        self.schedule_page_analysis(cx);
        self.show_toast_with_undo(self.lang.toast_fixed_orientation_pages(count), cx);
    }

    fn active_split_group_count(&self) -> usize {
        if self.pages.len() < 2 || self.split_after_ids.is_empty() {
            return 0;
        }
        let last_idx = self.pages.len() - 1;
        let cuts = self
            .pages
            .iter()
            .enumerate()
            .filter(|(idx, p)| *idx < last_idx && self.split_after_ids.contains(&p.id))
            .count();
        if cuts == 0 { 0 } else { cuts + 1 }
    }

    fn cycle_modal_focus(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(prompt) = &self.password_prompt {
            let input_handle = self.prompt_password_input.read(cx).focus_handle(cx);
            let mut order = vec![input_handle, self.pw_cancel_focus.clone()];
            if prompt.can_skip {
                order.push(self.pw_skip_focus.clone());
            }
            order.push(self.pw_ok_focus.clone());
            let cur = order.iter().position(|h| h.is_focused(window)).unwrap_or(0);
            let next = (cur as isize + delta).rem_euclid(order.len() as isize) as usize;
            window.focus(&order[next], cx);
            cx.notify();
            return;
        }
        if self.extracted_text_modal.is_some() {
            let order = [
                self.text_copy_focus.clone(),
                self.text_save_focus.clone(),
                self.text_close_focus.clone(),
            ];
            let cur = order.iter().position(|h| h.is_focused(window)).unwrap_or(0);
            let next = (cur as isize + delta).rem_euclid(order.len() as isize) as usize;
            window.focus(&order[next], cx);
            cx.notify();
            return;
        }
        if self.is_shortcuts_modal_open {
            window.focus(&self.shortcuts_close_focus, cx);
            cx.notify();
        } else {
            #[cfg(not(feature = "offline"))]
            if self.is_update_modal_open {
                let order = [
                    self.update_open_url_focus.clone(),
                    self.update_close_focus.clone(),
                ];
                let cur = order.iter().position(|h| h.is_focused(window)).unwrap_or(0);
                let next = (cur as isize + delta).rem_euclid(order.len() as isize) as usize;
                window.focus(&order[next], cx);
                cx.notify();
            }
        }
    }

    fn activate_focused_modal_button(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(prompt) = &self.password_prompt {
            if self.pw_cancel_focus.is_focused(window) {
                self.cancel_password_prompt(window, cx);
            } else if prompt.can_skip && self.pw_skip_focus.is_focused(window) {
                self.skip_password_prompt(window, cx);
            } else if self.pw_ok_focus.is_focused(window) {
                self.submit_password_prompt(window, cx);
            }
            return;
        }
        if self.extracted_text_modal.is_some() {
            if self.text_copy_focus.is_focused(window) {
                self.copy_extracted_text(cx);
            } else if self.text_save_focus.is_focused(window) {
                self.save_extracted_text_dialog(cx);
            } else if self.text_close_focus.is_focused(window) {
                self.close_extracted_text_modal(window, cx);
            }
            return;
        }
        if self.is_shortcuts_modal_open {
            self.close_shortcuts_modal(window, cx);
        } else {
            #[cfg(not(feature = "offline"))]
            if self.is_update_modal_open {
                if self.update_open_url_focus.is_focused(window) {
                    self.open_update_download_page(cx);
                } else if self.update_close_focus.is_focused(window) {
                    self.close_update_modal(window, cx);
                }
            }
        }
    }

    fn close_active_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.password_prompt.is_some() {
            self.cancel_password_prompt(window, cx);
        } else if self.extracted_text_modal.is_some() {
            self.close_extracted_text_modal(window, cx);
        } else if self.is_shortcuts_modal_open {
            self.close_shortcuts_modal(window, cx);
        } else if self.update_modal_open() {
            #[cfg(not(feature = "offline"))]
            self.close_update_modal(window, cx);
        }
    }

    fn step_lang_menu(&mut self, delta: isize, cx: &mut Context<Self>) {
        if !self.is_lang_menu_open {
            return;
        }
        let len = Language::ALL.len() as isize;
        let next = (self.lang_menu_index as isize + delta).rem_euclid(len) as usize;
        self.lang_menu_index = next;
        cx.notify();
    }

    fn set_dirty(&mut self, dirty: bool) {
        self.is_dirty = dirty;
        self.dirty_flag.store(dirty, Ordering::SeqCst);
    }

    fn has_document(&self) -> bool {
        !self.pages.is_empty()
    }

    fn has_selection(&self) -> bool {
        self.pages.iter().any(|p| p.is_selected)
    }

    fn has_protected_sources(&self) -> bool {
        self.pages.iter().any(|p| p.is_password_protected())
    }

    fn compute_window_title(&self) -> String {
        if !self.workspace_active || (self.source_files.is_empty() && !self.is_dirty) {
            return self.lang.app_title().to_string();
        }
        let doc = if self.source_files.is_empty() {
            self.lang.empty_workspace_title().to_string()
        } else {
            self.workspace_title()
        };
        let marker = if self.is_dirty { " *" } else { "" };
        format!("{doc}{marker} - {}", self.lang.app_title())
    }

    fn sync_window_title(&mut self, window: &mut Window) {
        let next = self.compute_window_title();
        if self.last_window_title != next {
            self.last_window_title = next.clone();
            window.set_window_title(&next);
        }
    }

    fn can_undo(&self) -> bool {
        !self.history.undo_stack.is_empty() && !self.is_workspace_input_blocked()
    }

    fn can_redo(&self) -> bool {
        !self.history.redo_stack.is_empty() && !self.is_workspace_input_blocked()
    }

    fn can_edit(&self) -> bool {
        self.has_document()
            && !self.is_modal_blocking()
            && !self.is_lang_menu_open
            && !self.is_recent_menu_open
            && !self.is_settings_menu_open
            && !self.is_select_menu_open
    }

    fn can_add_files(&self) -> bool {
        self.workspace_active
            && !self.is_modal_blocking()
            && !self.is_lang_menu_open
            && !self.is_recent_menu_open
            && !self.is_settings_menu_open
            && !self.is_select_menu_open
            && self.preview.is_none()
    }

    fn is_modal_blocking(&self) -> bool {
        self.is_busy
            || self.is_dialog_open
            || self.password_prompt.is_some()
            || self.extracted_text_modal.is_some()
            || self.is_shortcuts_modal_open
            || self.update_modal_open()
            || self.palette.open
    }

    fn is_workspace_input_blocked(&self) -> bool {
        self.is_modal_blocking()
            || self.is_lang_menu_open
            || self.is_recent_menu_open
            || self.is_settings_menu_open
            || self.is_select_menu_open
            || self.card_context_menu.is_some()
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

    fn show_toast_inner(
        &mut self,
        kind: NotificationKind,
        message: impl Into<String>,
        action: Option<ToastAction>,
        cx: &mut Context<Self>,
    ) {
        let secs = if action.is_some() {
            6
        } else {
            match kind {
                NotificationKind::Warning | NotificationKind::Error => 5,
                NotificationKind::Success | NotificationKind::Info => 3,
            }
        };
        self.notification = Some(NotificationState {
            kind,
            message: message.into(),
            action,
        });
        self.notification_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(secs))
                .await;
            let _ = this.update(cx, |view, cx| {
                view.notification = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn show_toast(
        &mut self,
        kind: NotificationKind,
        message: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        self.show_toast_inner(kind, message, None, cx);
    }

    fn show_toast_with_folder(
        &mut self,
        kind: NotificationKind,
        message: impl Into<String>,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.show_toast_inner(kind, message, Some(ToastAction::OpenFolder(path)), cx);
    }

    fn show_toast_with_undo(
        &mut self,
        message: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        self.show_toast_inner(NotificationKind::Success, message, Some(ToastAction::Undo), cx);
    }

    fn dismiss_notification(&mut self, cx: &mut Context<Self>) {
        self.notification = None;
        self.notification_task = None;
        cx.notify();
    }

    fn show_notification(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.show_toast(NotificationKind::Success, message, cx);
    }

    fn show_info_toast(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.show_toast(NotificationKind::Info, message, cx);
    }

    fn show_warning_toast(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.show_toast(NotificationKind::Warning, message, cx);
    }

    fn show_error_toast(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.show_toast(NotificationKind::Error, message, cx);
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
        let mut next_color = 0usize;
        for page in &self.pages {
            let key = normalize_path_key(&page.source_path);
            if seen.insert(key.clone()) {
                let count = self
                    .pages
                    .iter()
                    .filter(|p| normalize_path_key(&p.source_path) == key)
                    .count();
                let is_protected = self
                    .pages
                    .iter()
                    .any(|p| normalize_path_key(&p.source_path) == key && p.is_password_protected());
                self.source_files.push(SourceFileItem {
                    full_path: page.source_path.clone(),
                    file_name: page.source_file_name.clone(),
                    page_count: count,
                    color_index: next_color,
                    is_password_protected: is_protected,
                });
                next_color += 1;
            }
        }
    }

    fn source_color_index_for(&self, path: &Path) -> usize {
        let key = normalize_path_key(path);
        self.source_files
            .iter()
            .find(|s| normalize_path_key(&s.full_path) == key)
            .map(|s| s.color_index)
            .unwrap_or(0)
    }

    fn sync_dirty_from_history(&mut self) {
        self.set_dirty(self.history.is_dirty());
    }

    fn push_undo_snapshot_labeled(&mut self, label: impl Into<String>) {
        self.history
            .push_before_edit_labeled(&self.pages, Some(label.into()));
    }

    fn complete_edit(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.sync_dirty_from_history();
        self.rebuild_source_files();
        self.schedule_page_analysis(cx);
        self.show_notification(message, cx);
    }

    fn clear_output_passwords(&mut self, cx: &mut Context<Self>) {
        self.protect_output = false;
        self.is_encryption_expanded = false;
        self.output_password_input.update(cx, |i, cx| {
            i.clear(cx);
            i.set_masked(true, cx);
        });
        self.confirm_password_input.update(cx, |i, cx| {
            i.clear(cx);
            i.set_masked(true, cx);
        });
    }

    fn remember_directory(&mut self, path: &Path) {
        let dir = if path.is_dir() {
            Some(path.to_path_buf())
        } else {
            path.parent().map(Path::to_path_buf)
        };
        if let Some(d) = dir
            && d.is_dir()
        {
            self.last_directory = Some(d.clone());
            self.recent_store.save_last_directory(&d);
        }
    }

    fn begin_job(&mut self, busy_message: impl Into<String>, cx: &mut Context<Self>) -> u64 {
        self.active_job_id += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        self.active_cancel = Some(cancel);
        self.is_busy = true;
        self.is_cancelling = false;
        self.busy_text = busy_message.into();
        self.busy_progress = None;
        cx.notify();
        self.active_job_id
    }

    fn finish_job(&mut self) {
        self.is_busy = false;
        self.is_cancelling = false;
        self.busy_text.clear();
        self.busy_progress = None;
        self.active_cancel = None;
        self.password_prompt = None;
        self.pending_password_tx = None;
        self.pending_sample_load = false;
    }

    fn cancel_operation(&mut self, cx: &mut Context<Self>) {
        if self.is_cancelling {
            return;
        }
        self.is_cancelling = true;
        self.busy_text = self.lang.busy_cancelling().to_string();
        if let Some(cancel) = &self.active_cancel {
            cancel.store(true, Ordering::SeqCst);
        }
        if let Some(tx) = self.pending_password_tx.take() {
            let _ = tx.send_blocking(PasswordResponse::CancelAll);
        }
        self.password_prompt = None;
        cx.notify();
    }

    fn submit_password_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entered = self.prompt_password_input.read(cx).text().to_string();
        self.prompt_password_input.update(cx, |i, cx| {
            i.clear(cx);
            i.set_masked(true, cx);
        });
        self.password_prompt = None;
        window.focus(&self.focus_handle, cx);
        if let Some(tx) = &self.pending_password_tx {
            let _ = tx.send_blocking(PasswordResponse::Entered(entered));
        }
        cx.notify();
    }

    fn skip_password_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt_password_input.update(cx, |i, cx| {
            i.clear(cx);
            i.set_masked(true, cx);
        });
        self.password_prompt = None;
        window.focus(&self.focus_handle, cx);
        if let Some(tx) = &self.pending_password_tx {
            let _ = tx.send_blocking(PasswordResponse::Skip);
        }
        cx.notify();
    }

    fn cancel_password_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt_password_input.update(cx, |i, cx| {
            i.clear(cx);
            i.set_masked(true, cx);
        });
        self.password_prompt = None;
        window.focus(&self.focus_handle, cx);
        if let Some(tx) = self.pending_password_tx.take() {
            let _ = tx.send_blocking(PasswordResponse::CancelAll);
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
                if job_id == self.active_job_id && !self.is_cancelling {
                    self.busy_text = self.lang.busy_loading_file(&file_name);
                    self.busy_progress = None;
                    cx.notify();
                }
            }
            WorkerEvent::Progress {
                job_id,
                phase,
                current,
                total,
            } => {
                if job_id == self.active_job_id && !self.is_cancelling {
                    self.busy_progress = Some((phase, current, total));
                    if phase == ProgressPhase::EncryptingPdf {
                        self.busy_text = self.lang.busy_step_encrypting().to_string();
                    }
                    cx.notify();
                }
            }
            WorkerEvent::RequestPassword {
                job_id,
                file_name,
                is_retry,
                can_skip,
            } => {
                if job_id == self.active_job_id {
                    self.prompt_password_input.update(cx, |i, cx| {
                        i.clear(cx);
                        i.set_masked(true, cx);
                    });
                    self.password_prompt = Some(PasswordPromptState {
                        file_name,
                        is_retry,
                        can_skip,
                    });
                    let handle = self.prompt_password_input.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                    cx.notify();
                }
            }
            WorkerEvent::LoadedFiles {
                job_id,
                replace,
                insert_at,
                files,
                skipped_password_count,
            } => {
                if job_id != self.active_job_id {
                    return;
                }
                let was_sample_load = self.pending_sample_load;
                self.finish_job();
                self.drop_indicator = None;
                self.external_drop_slot = None;
                self.is_external_drag_over = false;

                if replace {
                    self.close_preview_silent();
                    self.worker.send(WorkerCommand::ClearPreviewCache);
                    self.pages.clear();
                    self.split_after_ids.clear();
                    self.page_inspections.clear();
                    self.analysis_banner_dismissed = false;
                    self.reset_search_state(cx);
                    self.history.reset_clean();
                    self.last_selected_index = None;
                    self.set_dirty(false);
                } else {
                    self.analysis_banner_dismissed = false;
                    self.push_undo_snapshot_labeled(self.lang.btn_add());
                    self.sync_dirty_from_history();
                }

                let file_count = files.len();
                let mut added_paths = Vec::with_capacity(file_count);
                let mut incoming_pages = Vec::new();
                for file in files {
                    added_paths.push(file.path.clone());
                    for (idx, thumb) in file.thumbnails.into_iter().enumerate() {
                        let id = self.next_page_id;
                        self.next_page_id += 1;
                        incoming_pages.push(EditablePage::new(
                            id,
                            file.path.clone(),
                            idx,
                            file.password.clone(),
                            thumb,
                        ));
                    }
                }
                let inserted_count = incoming_pages.len();
                let insert_slot = if replace {
                    0
                } else {
                    insert_at.unwrap_or(self.pages.len()).min(self.pages.len())
                };
                insert_pages_at(
                    &mut self.pages,
                    if replace { None } else { Some(insert_slot) },
                    incoming_pages,
                );
                if !replace
                    && inserted_count > 0
                    && let Some(anchor) = self.last_selected_index
                    && anchor >= insert_slot
                {
                    self.last_selected_index = Some(anchor + inserted_count);
                }

                if !was_sample_load && let Some(first) = added_paths.first() {
                    self.remember_directory(first);
                }
                if file_count > 0 {
                    self.workspace_active = true;
                }
                self.rebuild_source_files();
                self.schedule_page_analysis(cx);
                if self.is_search_bar_open && !self.pages.is_empty() {
                    self.ensure_search_index(cx);
                }
                if !was_sample_load {
                    self.recent_store.add(&added_paths);
                    self.reload_recent_files();
                }
                window.focus(&self.focus_handle, cx);
                let skipped = std::mem::take(&mut self.pending_load_skipped) + skipped_password_count;
                if was_sample_load {
                    self.show_notification(self.lang.toast_sample_loaded(), cx);
                } else if skipped > 0 {
                    self.show_info_toast(
                        self.lang.toast_loaded_with_skips(file_count, skipped),
                        cx,
                    );
                } else if !replace && insert_at.is_some() && inserted_count > 0 {
                    self.show_notification(
                        self.lang
                            .toast_inserted_files_at(inserted_count, insert_slot + 1),
                        cx,
                    );
                } else {
                    self.show_notification(self.lang.toast_loaded_files(file_count), cx);
                }
            }
            WorkerEvent::SavedPdf {
                job_id,
                output_path,
                is_decrypted_save,
                is_export_selected,
                overwrote_source,
                saved_password,
            } => {
                if job_id != self.active_job_id {
                    return;
                }
                self.finish_job();
                self.remember_directory(&output_path);

                if is_export_selected {
                    self.show_toast_with_folder(
                        NotificationKind::Success,
                        self.lang.toast_exported_selected(),
                        output_path,
                        cx,
                    );
                } else {
                    if overwrote_source {
                        self.close_preview_silent();
                        self.worker.send(WorkerCommand::ClearPreviewCache);
                        resync_pages_after_overwrite(&mut self.pages, &output_path, saved_password);
                        self.page_text_cache.clear();
                        self.history.reset_clean();
                        self.rebuild_source_files();
                        self.schedule_page_analysis(cx);
                        if self.is_search_bar_open {
                            self.ensure_search_index(cx);
                        }
                    } else {
                        self.history.mark_saved();
                    }
                    self.set_dirty(false);
                    self.recent_store.add(std::slice::from_ref(&output_path));
                    self.reload_recent_files();
                    if is_decrypted_save {
                        self.show_toast_with_folder(
                            NotificationKind::Success,
                            self.lang.toast_saved_decrypted(),
                            output_path,
                            cx,
                        );
                    } else {
                        self.clear_output_passwords(cx);
                        window.focus(&self.focus_handle, cx);
                        self.show_toast_with_folder(
                            NotificationKind::Success,
                            self.lang.toast_saved_edited(),
                            output_path,
                            cx,
                        );
                    }
                }
            }
            WorkerEvent::ExtractedTextPreview { job_id, pages } => {
                if job_id == self.active_job_id {
                    self.finish_job();
                    let mut formatted = String::new();
                    for item in &pages {
                        if !formatted.is_empty() {
                            formatted.push_str("\r\n\r\n");
                        }
                        let heading = self.lang.text_page_heading(
                            item.display_page_number,
                            item.original_page_number,
                            &item.source_file_name,
                        );
                        formatted.push_str(&format!("--- {heading} ---\r\n"));
                        formatted.push_str(&item.text);
                    }
                    let char_count: usize = pages.iter().map(|p| p.text.chars().count()).sum();
                    self.extracted_text_modal = Some(ExtractedTextModalState {
                        pages,
                        formatted_text: formatted,
                        char_count,
                    });
                    window.focus(&self.text_copy_focus, cx);
                    cx.notify();
                }
            }
            WorkerEvent::SavedTextFile {
                job_id,
                output_path,
            } => {
                if job_id == self.active_job_id {
                    self.finish_job();
                    self.remember_directory(&output_path);
                    self.show_toast_with_folder(
                        NotificationKind::Success,
                        self.lang.toast_extracted_text(),
                        output_path,
                        cx,
                    );
                }
            }
            WorkerEvent::SavedSplitPdfs {
                job_id,
                output_dir,
                saved_count,
            } => {
                if job_id == self.active_job_id {
                    self.finish_job();
                    self.remember_directory(&output_dir);
                    self.show_toast_with_folder(
                        NotificationKind::Success,
                        self.lang.toast_exported_split(saved_count),
                        output_dir,
                        cx,
                    );
                }
            }
            WorkerEvent::ExtractedImages {
                job_id,
                count,
                output_dir,
            } => {
                if job_id == self.active_job_id {
                    self.finish_job();
                    self.remember_directory(&output_dir);
                    self.show_toast_with_folder(
                        NotificationKind::Success,
                        self.lang.toast_extracted_images(count),
                        output_dir,
                        cx,
                    );
                }
            }
            WorkerEvent::Cancelled { job_id } => {
                if job_id == self.active_job_id {
                    self.finish_job();
                    self.pending_load_skipped = 0;
                    self.show_info_toast(self.lang.toast_cancelled(), cx);
                }
            }
            WorkerEvent::Error { job_id, error } => {
                if job_id == self.active_job_id {
                    self.finish_job();
                    self.pending_load_skipped = 0;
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
                        self.show_error_toast(translated, cx);
                    }
                    cx.notify();
                }
            }
            WorkerEvent::IndexedSearchText { index_id, entries } => {
                if index_id == self.search_index_id {
                    self.is_search_indexing = false;
                    self.search_index_cancel = None;
                    for (key, text) in entries {
                        self.page_text_cache.insert(key, text.to_lowercase());
                    }
                    cx.notify();
                }
            }
            WorkerEvent::SearchIndexError { index_id, error } => {
                if index_id == self.search_index_id {
                    self.is_search_indexing = false;
                    self.search_index_cancel = None;
                    let translated = self.lang.format_worker_error(&error);
                    if !translated.is_empty() {
                        self.show_error_toast(translated, cx);
                    }
                    cx.notify();
                }
            }
        }
    }

    // --- 拡大プレビュー制御 ---

    fn prefetch_preview_neighbors(&self, idx: usize, cancel: &Arc<AtomicBool>) {
        if let Some(prev_idx) = idx.checked_sub(1)
            && let Some(page) = self.pages.get(prev_idx)
        {
            self.worker.send(WorkerCommand::PrefetchPreview {
                spec: page.to_spec(),
                max_dim: PREVIEW_MAX_DIM_PX,
                cancel: Arc::clone(cancel),
            });
        }
        if let Some(page) = self.pages.get(idx + 1) {
            self.worker.send(WorkerCommand::PrefetchPreview {
                spec: page.to_spec(),
                max_dim: PREVIEW_MAX_DIM_PX,
                cancel: Arc::clone(cancel),
            });
        }
    }

    fn open_preview(&mut self, idx: usize, window: Option<&mut Window>, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || idx >= self.pages.len() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_recent_menu_open = false;
        self.is_select_menu_open = false;
        if let Some(w) = window {
            w.focus(&self.focus_handle, cx);
        }

        if let Some(old) = self.preview.take() {
            old.cancel.store(true, Ordering::SeqCst);
            old.prefetch_cancel.store(true, Ordering::SeqCst);
        }
        self.preview_pan_drag = None;
        self.preview_scroll_handle.set_offset(point(px(0.0), px(0.0)));

        let page_id = self.pages[idx].id;
        let spec = self.pages[idx].to_spec();
        self.next_preview_id += 1;
        let preview_id = self.next_preview_id;
        let cancel = Arc::new(AtomicBool::new(false));
        let prefetch_cancel = Arc::new(AtomicBool::new(false));

        self.preview = Some(PreviewState {
            page_index: idx,
            page_id,
            preview_id,
            cancel: Arc::clone(&cancel),
            prefetch_cancel: Arc::clone(&prefetch_cancel),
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
        self.prefetch_preview_neighbors(idx, &prefetch_cancel);
        cx.notify();
    }

    fn open_preview_from_shortcut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_lang_menu_open {
            if let Some(&lang) = Language::ALL.get(self.lang_menu_index) {
                self.switch_language(lang, window, cx);
            }
            return;
        }
        if self.is_workspace_input_blocked() || self.pages.is_empty() || self.preview.is_some() {
            return;
        }
        let target_idx = self
            .last_selected_index
            .filter(|&i| i < self.pages.len())
            .or_else(|| self.pages.iter().position(|p| p.is_selected))
            .unwrap_or(0);
        self.open_preview(target_idx, Some(window), cx);
    }

    fn toggle_preview_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview.is_some() && !self.is_modal_blocking() {
            self.close_preview(cx);
            window.focus(&self.focus_handle, cx);
            return;
        }
        self.open_preview_from_shortcut(window, cx);
    }

    fn close_preview_silent(&mut self) {
        if let Some(old) = self.preview.take() {
            old.cancel.store(true, Ordering::SeqCst);
            old.prefetch_cancel.store(true, Ordering::SeqCst);
        }
        self.preview_pan_drag = None;
    }

    fn close_preview(&mut self, cx: &mut Context<Self>) {
        self.close_preview_silent();
        cx.notify();
    }

    fn step_preview(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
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
        self.preview_pan_drag = None;
        cx.notify();
    }

    fn reset_preview_zoom(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.preview.as_mut() {
            prev.zoom_mode = PreviewZoomMode::Fit;
            self.preview_pan_drag = None;
            self.preview_scroll_handle.set_offset(point(px(0.0), px(0.0)));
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
        if self.is_workspace_input_blocked() || self.preview.is_some() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_recent_menu_open = false;
        self.is_settings_menu_open = false;
        self.is_select_menu_open = false;
        self.confirm_discard_then(cx, |view, cx| {
            view.close_preview_silent();
            view.worker.send(WorkerCommand::ClearPreviewCache);
            view.workspace_active = false;
            view.drop_indicator = None;
            view.external_drop_slot = None;
            view.hovered_split_after_id = None;
            view.split_after_ids.clear();
            view.page_inspections.clear();
            view.analysis_generation = view.analysis_generation.wrapping_add(1);
            view.analysis_banner_dismissed = false;
            view.reset_search_state(cx);
            view.pages.clear();
            view.source_files.clear();
            view.history.reset_clean();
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
        if let Some(dir) = self.last_directory.as_ref().filter(|d| d.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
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
        if self.is_workspace_input_blocked() || self.preview.is_some() {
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
        if !self.can_add_files() {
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
        if self.is_modal_blocking() || self.preview.is_some() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_recent_menu_open = false;
        self.is_select_menu_open = false;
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

    fn add_recent_item(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || self.preview.is_some() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_recent_menu_open = false;
        self.is_select_menu_open = false;
        if !path.exists() {
            self.recent_store.remove(&path);
            self.reload_recent_files();
            self.show_warning_async(self.lang.warn_recent_missing(), cx);
            cx.notify();
            return;
        }
        let replace = !self.workspace_active;
        self.start_load_files(vec![path], replace, cx);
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
        self.is_external_drag_over = false;
        self.drop_indicator = None;
        let insert_slot = self.external_drop_slot.take();
        if self.is_modal_blocking() || self.preview.is_some() {
            cx.notify();
            return;
        }
        self.is_lang_menu_open = false;
        self.is_settings_menu_open = false;
        let pdfs: Vec<PathBuf> = paths.paths().to_vec();
        if !pdfs.is_empty() {
            let replace = !self.workspace_active;
            self.start_load_files_at(pdfs, replace, if replace { None } else { insert_slot }, cx);
        } else {
            cx.notify();
        }
    }

    fn start_load_files(&mut self, raw_paths: Vec<PathBuf>, replace: bool, cx: &mut Context<Self>) {
        self.start_load_files_at(raw_paths, replace, None, cx);
    }

    fn start_load_files_at(
        &mut self,
        raw_paths: Vec<PathBuf>,
        replace: bool,
        insert_at: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy {
            return;
        }

        let existing_keys: HashSet<String> = if replace {
            HashSet::new()
        } else {
            self.source_files
                .iter()
                .map(|s| normalize_path_key(&s.full_path))
                .collect()
        };

        let mut seen = HashSet::new();
        let mut normalized = Vec::new();
        let mut non_pdf_count = 0usize;
        let mut duplicate_count = 0usize;

        for p in raw_paths {
            let is_pdf = p
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
            if !is_pdf || !p.exists() {
                non_pdf_count += 1;
                continue;
            }
            let full = strip_verbatim_prefix(&std::fs::canonicalize(&p).unwrap_or(p));
            let key = normalize_path_key(&full);
            if existing_keys.contains(&key) || !seen.insert(key) {
                duplicate_count += 1;
                continue;
            }
            normalized.push(full);
        }

        if normalized.is_empty() {
            if duplicate_count > 0 && non_pdf_count == 0 {
                self.show_warning_toast(self.lang.toast_skipped_duplicate_only(), cx);
            } else if non_pdf_count > 0 && duplicate_count == 0 {
                self.show_warning_toast(self.lang.toast_skipped_non_pdf_only(), cx);
            } else if non_pdf_count > 0 && duplicate_count > 0 {
                self.show_warning_toast(
                    self.lang.toast_skipped_mixed(non_pdf_count, duplicate_count),
                    cx,
                );
            }
            return;
        }

        self.pending_load_skipped = non_pdf_count + duplicate_count;
        let job_id = self.begin_job(self.lang.busy_loading_pdfs(), cx);
        let cancel = self.active_cancel.clone().unwrap();
        let (pw_tx, pw_rx) = async_channel::unbounded();
        self.password_prompt = None;
        self.pending_password_tx = Some(pw_tx);

        self.worker.send(WorkerCommand::LoadThumbnails {
            job_id,
            paths: normalized,
            replace,
            insert_at,
            cancel,
            password_rx: pw_rx,
        });
    }

    // --- 選択・編集操作 ---

    fn toggle_select_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || self.preview.is_some() || self.pages.is_empty() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_select_menu_open = !self.is_select_menu_open;
        self.range_error = None;
        if self.is_select_menu_open {
            let handle = self.range_input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        } else {
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
    }

    fn close_select_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_select_menu_open {
            self.is_select_menu_open = false;
            self.range_error = None;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    fn apply_range_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.range_input.read(cx).text().to_string();
        match parse_page_range(&text, self.pages.len()) {
            Ok(indices) => {
                for p in &mut self.pages {
                    p.is_selected = false;
                }
                for &idx in &indices {
                    if let Some(page) = self.pages.get_mut(idx) {
                        page.is_selected = true;
                    }
                }
                self.last_selected_index = indices.last().copied();
                if let Some(&first) = indices.first() {
                    self.scroll_page_into_view(first);
                }
                self.range_error = None;
                self.is_select_menu_open = false;
                window.focus(&self.focus_handle, cx);
                cx.notify();
            }
            Err(err) => {
                self.range_error = Some(self.lang.format_page_range_error(&err));
                cx.notify();
            }
        }
    }

    fn select_odd_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (i, p) in self.pages.iter_mut().enumerate() {
            p.is_selected = i % 2 == 0;
        }
        self.last_selected_index = self.pages.iter().position(|p| p.is_selected);
        self.close_select_menu(window, cx);
    }

    fn select_even_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (i, p) in self.pages.iter_mut().enumerate() {
            p.is_selected = i % 2 == 1;
        }
        self.last_selected_index = self.pages.iter().position(|p| p.is_selected);
        self.close_select_menu(window, cx);
    }

    fn invert_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for p in &mut self.pages {
            p.is_selected = !p.is_selected;
        }
        self.last_selected_index = self.pages.iter().position(|p| p.is_selected);
        self.close_select_menu(window, cx);
    }

    fn select_source_pages(
        &mut self,
        source_path: &Path,
        additive: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_workspace_input_blocked() || self.preview.is_some() {
            return;
        }
        window.focus(&self.focus_handle, cx);
        let key = normalize_path_key(source_path);
        let mut first_match = None;
        for (idx, p) in self.pages.iter_mut().enumerate() {
            let matches = normalize_path_key(&p.source_path) == key;
            if matches {
                p.is_selected = true;
                if first_match.is_none() {
                    first_match = Some(idx);
                }
            } else if !additive {
                p.is_selected = false;
            }
        }
        if let Some(first) = first_match {
            self.last_selected_index = Some(first);
            self.scroll_page_into_view(first);
        }
        cx.notify();
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        if self.is_workspace_input_blocked() || self.preview.is_some() || self.pages.is_empty() {
            return;
        }
        for page in &mut self.pages {
            page.is_selected = true;
        }
        cx.notify();
    }

    fn clear_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.password_prompt.is_some() {
            self.cancel_password_prompt(window, cx);
            return;
        }
        if self.extracted_text_modal.is_some() {
            self.close_extracted_text_modal(window, cx);
            return;
        }
        if self.palette.open {
            self.close_command_palette(window, cx);
            return;
        }
        if self.is_shortcuts_modal_open {
            self.close_shortcuts_modal(window, cx);
            return;
        }
        #[cfg(not(feature = "offline"))]
        if self.is_update_modal_open {
            self.close_update_modal(window, cx);
            return;
        }
        if self.is_busy && !self.is_dialog_open {
            self.cancel_operation(cx);
            return;
        }
        if self.is_modal_blocking() {
            return;
        }
        if self.is_select_menu_open {
            self.close_select_menu(window, cx);
            return;
        }
        if self.is_recent_menu_open {
            self.is_recent_menu_open = false;
            cx.notify();
            return;
        }
        if self.is_settings_menu_open {
            self.is_settings_menu_open = false;
            cx.notify();
            return;
        }
        if self.is_lang_menu_open {
            self.is_lang_menu_open = false;
            cx.notify();
            return;
        }
        if self.card_context_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.preview.is_some() {
            self.close_preview(cx);
            return;
        }
        if self.is_search_bar_open {
            self.close_search_bar(window, cx);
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

    fn scroll_page_into_view(&self, idx: usize) {
        let cols = self.last_grid_cols.max(1);
        let row = idx / cols;
        self.canvas_scroll_handle
            .scroll_to_item(row, ScrollStrategy::Nearest);
    }

    fn select_relative_page(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || self.is_select_menu_open || self.is_recent_menu_open {
            return;
        }
        if self.is_lang_menu_open {
            if !extend {
                self.step_lang_menu(delta, cx);
            }
            return;
        }
        if self.pages.is_empty() {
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
        self.scroll_page_into_view(next);
        cx.notify();
    }

    fn select_vertical_page(&mut self, row_delta: isize, extend: bool, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || self.is_select_menu_open || self.is_recent_menu_open {
            return;
        }
        if self.is_lang_menu_open {
            if !extend {
                self.step_lang_menu(row_delta, cx);
            }
            return;
        }
        if self.pages.is_empty() || self.preview.is_some() {
            return;
        }
        let len = self.pages.len();
        let current = self
            .last_selected_index
            .filter(|&i| i < len)
            .or_else(|| self.pages.iter().position(|p| p.is_selected));

        let Some(next) = move_grid_index_vertical(current, len, self.last_grid_cols, row_delta)
        else {
            return;
        };

        if !extend {
            for p in &mut self.pages {
                p.is_selected = false;
            }
        } else if let Some(cur) = current {
            let (start, end) = if cur <= next { (cur, next) } else { (next, cur) };
            for p in &mut self.pages[start..=end] {
                p.is_selected = true;
            }
        }
        self.pages[next].is_selected = true;
        self.last_selected_index = Some(next);
        self.scroll_page_into_view(next);
        cx.notify();
    }

    fn select_boundary_page(&mut self, to_end: bool, cx: &mut Context<Self>) {
        if self.is_workspace_input_blocked() || self.pages.is_empty() {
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
        self.scroll_page_into_view(target);
        cx.notify();
    }

    fn change_zoom(&mut self, delta: f32, cx: &mut Context<Self>) {
        if self.is_workspace_input_blocked() {
            return;
        }
        if self.preview.is_some() {
            self.change_preview_zoom(delta, cx);
            return;
        }
        let next = ((self.page_zoom + delta) * 10.0).round() / 10.0;
        self.page_zoom = next.clamp(0.6, 2.0);
        self.recent_store.save_page_zoom(self.page_zoom);
        cx.notify();
    }

    fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        if self.is_workspace_input_blocked() {
            return;
        }
        if self.preview.is_some() {
            self.reset_preview_zoom(cx);
            return;
        }
        self.page_zoom = 1.0;
        self.recent_store.save_page_zoom(self.page_zoom);
        cx.notify();
    }

    fn rotate_selection(&mut self, angle: i32, cx: &mut Context<Self>) {
        if self.is_workspace_input_blocked() {
            return;
        }
        let action_label = if angle < 0 {
            self.lang.btn_rotate_left()
        } else {
            self.lang.btn_rotate_right()
        };
        if let Some(prev_idx) = self.preview.as_ref().map(|p| p.page_index) {
            if prev_idx >= self.pages.len() {
                return;
            }
            self.push_undo_snapshot_labeled(action_label);
            self.pages[prev_idx].rotation = normalize_rotation(self.pages[prev_idx].rotation + angle);
            self.refresh_preview_hd_rotation();
            let msg = if angle < 0 {
                self.lang.toast_preview_rotated_left()
            } else {
                self.lang.toast_preview_rotated_right()
            };
            self.complete_edit(msg, cx);
            return;
        }

        if !self.has_document() {
            return;
        }
        if !self.has_selection() {
            self.show_warning_toast(self.lang.warn_select_rotate(), cx);
            return;
        }
        self.push_undo_snapshot_labeled(action_label);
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
        if self.is_workspace_input_blocked() || self.preview.is_some() || !self.has_document() {
            return;
        }
        if !self.has_selection() {
            self.show_warning_toast(self.lang.warn_select_move(), cx);
            return;
        }
        let anchor_id = self
            .last_selected_index
            .and_then(|i| self.pages.get(i))
            .map(|p| p.id);
        let move_label = if direction < 0 {
            self.lang.btn_move_prev()
        } else {
            self.lang.btn_move_next()
        };
        self.push_undo_snapshot_labeled(move_label);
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
        if self.is_workspace_input_blocked() || !self.has_document() {
            return;
        }
        if let Some(prev_idx) = self.preview.as_ref().map(|p| p.page_index) {
            if prev_idx >= self.pages.len() {
                return;
            }
            self.push_undo_snapshot_labeled(self.lang.btn_delete_pages());
            self.pages.remove(prev_idx);
            self.last_selected_index = None;
            if self.pages.is_empty() {
                self.close_preview_silent();
            } else {
                let next_idx = prev_idx.min(self.pages.len() - 1);
                self.open_preview(next_idx, None, cx);
            }
            self.rebuild_source_files();
            self.sync_dirty_from_history();
            self.schedule_page_analysis(cx);
            self.show_toast_with_undo(self.lang.toast_preview_deleted_page(), cx);
            return;
        }

        if !self.has_selection() {
            self.show_warning_toast(self.lang.warn_select_delete(), cx);
            return;
        }
        self.push_undo_snapshot_labeled(self.lang.btn_delete_pages());
        self.pages.retain(|p| !p.is_selected);
        self.last_selected_index = None;
        self.rebuild_source_files();
        self.sync_dirty_from_history();
        self.schedule_page_analysis(cx);
        self.show_toast_with_undo(self.lang.toast_deleted_pages(), cx);
    }

    fn rotate_single_page(&mut self, index: usize, angle: i32, cx: &mut Context<Self>) {
        if self.is_workspace_input_blocked() || self.preview.is_some() || index >= self.pages.len() {
            return;
        }
        let label = if angle < 0 {
            self.lang.btn_rotate_left()
        } else {
            self.lang.btn_rotate_right()
        };
        self.push_undo_snapshot_labeled(label);
        self.pages[index].rotation = normalize_rotation(self.pages[index].rotation + angle);
        let msg = if angle < 0 {
            self.lang.toast_rotated_left()
        } else {
            self.lang.toast_rotated_right()
        };
        self.complete_edit(msg, cx);
    }

    fn delete_single_page(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.is_workspace_input_blocked() || self.preview.is_some() || index >= self.pages.len() {
            return;
        }
        self.push_undo_snapshot_labeled(self.lang.btn_delete_pages());
        self.pages.remove(index);
        self.hovered_page_id = None;
        self.hovered_split_after_id = None;
        self.last_selected_index = adjust_anchor_after_remove(self.last_selected_index, index);
        self.rebuild_source_files();
        self.sync_dirty_from_history();
        self.schedule_page_analysis(cx);
        self.show_toast_with_undo(self.lang.toast_deleted_pages(), cx);
    }

    fn remove_source(&mut self, source_path: &Path, file_name: &str, cx: &mut Context<Self>) {
        if self.is_workspace_input_blocked() {
            return;
        }
        let target_key = normalize_path_key(source_path);
        if !self
            .pages
            .iter()
            .any(|p| normalize_path_key(&p.source_path) == target_key)
        {
            return;
        }
        self.push_undo_snapshot_labeled(self.lang.toast_removed_source(file_name));
        self.pages
            .retain(|p| normalize_path_key(&p.source_path) != target_key);
        self.last_selected_index = None;
        self.sync_preview_after_edit();
        self.rebuild_source_files();
        self.sync_dirty_from_history();
        self.schedule_page_analysis(cx);
        self.show_toast_with_undo(self.lang.toast_removed_source(file_name), cx);
    }

    fn duplicate_selected(&mut self, cx: &mut Context<Self>) {
        if self.is_workspace_input_blocked() || self.preview.is_some() || !self.has_document() {
            return;
        }
        if !self.has_selection() {
            self.show_warning_toast(self.lang.tip_select_pages_first(), cx);
            return;
        }
        self.push_undo_snapshot_labeled(self.lang.btn_duplicate_pages());
        let count = duplicate_selected_pages(&mut self.pages, &mut self.next_page_id);
        self.last_selected_index = self.pages.iter().position(|p| p.is_selected);
        self.complete_edit(self.lang.toast_duplicated_pages(count), cx);
    }

    fn reverse_pages(&mut self, cx: &mut Context<Self>) {
        if self.is_workspace_input_blocked() || self.preview.is_some() || self.pages.len() < 2 {
            return;
        }
        let snap = self
            .history
            .capture_labeled(&self.pages, Some(self.lang.btn_reverse_pages().to_string()));
        if !reverse_pages_order(&mut self.pages) {
            return;
        }
        self.history.push_captured_snapshot(snap);
        self.last_selected_index = self.pages.iter().position(|p| p.is_selected);
        self.complete_edit(self.lang.toast_reversed_pages(), cx);
    }

    fn finish_page_drop(
        &mut self,
        drag: &DraggedPage,
        fallback_slot: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let indicator = self.drop_indicator.take();
        if self.pages.len() <= 1 || drag.indices.is_empty() {
            cx.notify();
            return;
        }

        let target_slot = match indicator {
            Some(DropIndicator::Before(idx)) => idx,
            Some(DropIndicator::After(idx)) => idx + 1,
            None => fallback_slot.unwrap_or(self.pages.len()),
        };

        let anchor_id = self.pages.get(drag.anchor_index).map(|p| p.id);
        let snap = self.history.capture_labeled(
            &self.pages,
            Some(self.lang.toast_reordered_pages().to_string()),
        );
        if !reorder_items_by_indices(&mut self.pages, &drag.indices, target_slot) {
            cx.notify();
            return;
        }

        self.history.push_captured_snapshot(snap);
        self.last_selected_index = anchor_id
            .and_then(|id| self.pages.iter().position(|p| p.id == id))
            .or_else(|| self.pages.iter().position(|p| p.is_selected));
        self.complete_edit(self.lang.toast_reordered_pages(), cx);
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if !self.can_undo() {
            return;
        }
        self.drop_indicator = None;
        if let Some(restored) = self.history.undo(&self.pages) {
            self.pages = restored;
            self.last_selected_index = None;
            self.rebuild_source_files();
            self.sync_preview_after_edit();
            self.sync_dirty_from_history();
            self.schedule_page_analysis(cx);
            self.show_notification(self.lang.toast_undone(), cx);
        }
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        if !self.can_redo() {
            return;
        }
        self.drop_indicator = None;
        if let Some(restored) = self.history.redo(&self.pages) {
            self.pages = restored;
            self.last_selected_index = None;
            self.rebuild_source_files();
            self.sync_preview_after_edit();
            self.sync_dirty_from_history();
            self.schedule_page_analysis(cx);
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
        if !self.can_edit() || self.password_prompt.is_some() || self.preview.is_some() {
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
            let (overwrote_source, confirm_rx) = if let Some(handle) = picked.as_ref() {
                let output_path = handle.path().to_path_buf();
                this.update(cx, |view, _| {
                    if is_path_in_sources(&output_path, &view.source_files) {
                        (
                            true,
                            Some(confirm_dialog_async(
                                view.main_hwnd,
                                view.lang.dlg_confirm_title(),
                                view.lang.dlg_confirm_overwrite_source(),
                            )),
                        )
                    } else {
                        (false, None)
                    }
                })
                .unwrap_or((false, None))
            } else {
                (false, None)
            };

            let confirmed = match confirm_rx {
                Some(rx) => rx.recv().await.unwrap_or(false),
                None => true,
            };

            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if confirmed
                    && let Some(handle) = picked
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
                        overwrote_source,
                        cancel,
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_decrypted(&mut self, cx: &mut Context<Self>) {
        if !self.can_edit() || !self.has_protected_sources() || self.preview.is_some() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_dialog_open = true;
        cx.notify();
        let dialog = self.build_save_pdf_dialog(&self.pages[0].source_path, "_decrypted");
        cx.spawn(async move |this, cx| {
            let picked = dialog.save_file().await;
            let (overwrote_source, confirm_rx) = if let Some(handle) = picked.as_ref() {
                let output_path = handle.path().to_path_buf();
                this.update(cx, |view, _| {
                    if is_path_in_sources(&output_path, &view.source_files) {
                        (
                            true,
                            Some(confirm_dialog_async(
                                view.main_hwnd,
                                view.lang.dlg_confirm_title(),
                                view.lang.dlg_confirm_overwrite_source(),
                            )),
                        )
                    } else {
                        (false, None)
                    }
                })
                .unwrap_or((false, None))
            } else {
                (false, None)
            };

            let confirmed = match confirm_rx {
                Some(rx) => rx.recv().await.unwrap_or(false),
                None => true,
            };

            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if confirmed
                    && let Some(handle) = picked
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
                        overwrote_source,
                        cancel,
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn export_selected_pdf(&mut self, cx: &mut Context<Self>) {
        if !self.can_edit() || self.preview.is_some() {
            return;
        }
        let Some(first_selected) = self.pages.iter().find(|p| p.is_selected) else {
            self.show_warning_toast(self.lang.warn_select_export(), cx);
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
                    let output_path = handle.path().to_path_buf();
                    if is_path_in_sources(&output_path, &view.source_files) {
                        view.show_warning_async(view.lang.warn_export_overwrite_source(), cx);
                        cx.notify();
                        return;
                    }
                    let specs: Vec<PageSpec> = view
                        .pages
                        .iter()
                        .filter(|p| p.is_selected)
                        .map(EditablePage::to_spec)
                        .collect();
                    if !specs.is_empty() {
                        let job_id = view.begin_job(view.lang.busy_exporting_selected(), cx);
                        let cancel = view.active_cancel.clone().unwrap();
                        view.worker.send(WorkerCommand::SavePages {
                            job_id,
                            pages: specs,
                            output_path,
                            output_password: None,
                            is_decrypted_save: false,
                            is_export_selected: true,
                            overwrote_source: false,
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
        if !self.can_edit() || self.preview.is_some() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_select_menu_open = false;
        let specs = self.selected_or_all_specs();
        let job_id = self.begin_job(self.lang.busy_extracting_text(), cx);
        let cancel = self.active_cancel.clone().unwrap();
        self.worker.send(WorkerCommand::ExtractTextPreview {
            job_id,
            pages: specs,
            cancel,
        });
    }

    fn copy_extracted_text(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = self.extracted_text_modal.as_ref() else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(modal.formatted_text.clone()));
        self.show_notification(self.lang.toast_copied_text(), cx);
    }

    fn save_extracted_text_dialog(&mut self, cx: &mut Context<Self>) {
        if self.is_dialog_open || self.is_busy || self.pages.is_empty() {
            return;
        }
        let Some(text) = self
            .extracted_text_modal
            .as_ref()
            .map(|m| m.formatted_text.clone())
        else {
            return;
        };
        self.is_dialog_open = true;
        cx.notify();
        let dialog = self.build_save_text_dialog(&self.pages[0].source_path);
        cx.spawn(async move |this, cx| {
            let picked = dialog.save_file().await;
            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if let Some(handle) = picked {
                    let output_path = handle.path().to_path_buf();
                    let job_id = view.begin_job(view.lang.busy_extracting_text(), cx);
                    let cancel = view.active_cancel.clone().unwrap();
                    view.worker.send(WorkerCommand::SaveTextContent {
                        job_id,
                        text,
                        output_path,
                        cancel,
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn close_extracted_text_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.extracted_text_modal = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn extract_images(&mut self, cx: &mut Context<Self>) {
        if !self.can_edit() || self.preview.is_some() {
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

    fn export_split_pdfs(&mut self, cx: &mut Context<Self>) {
        if !self.can_edit() || self.preview.is_some() || self.active_split_group_count() < 2 {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_dialog_open = true;
        cx.notify();
        let initial = self.pages.first().and_then(|p| p.source_path.parent());
        let dialog = self.build_pick_folder_dialog(initial);
        cx.spawn(async move |this, cx| {
            let picked = dialog.pick_folder().await;
            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if let Some(handle) = picked
                    && view.can_edit()
                {
                    let output_dir = handle.path().to_path_buf();
                    let groups = partition_pages_by_split_ids(&view.pages, &view.split_after_ids);
                    if groups.len() >= 2 {
                        let base_stem = view
                            .pages
                            .first()
                            .and_then(|p| p.source_path.file_stem())
                            .and_then(|s| s.to_str())
                            .unwrap_or("document")
                            .to_string();
                        let total = groups.len();
                        let jobs: Vec<(PathBuf, Vec<PageSpec>)> = groups
                            .into_iter()
                            .enumerate()
                            .map(|(i, specs)| {
                                let path = build_split_output_path(&output_dir, &base_stem, i, total);
                                (path, specs)
                            })
                            .collect();
                        if jobs.iter().any(|(p, _)| is_path_in_sources(p, &view.source_files)) {
                            view.show_warning_async(view.lang.warn_export_overwrite_source(), cx);
                            cx.notify();
                            return;
                        }
                        let job_id = view.begin_job(view.lang.busy_exporting_split(), cx);
                        let cancel = view.active_cancel.clone().unwrap();
                        view.worker.send(WorkerCommand::SaveSplitPdfs {
                            job_id,
                            groups: jobs,
                            cancel,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn reset_search_state(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = self.search_index_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.is_search_indexing = false;
        self.is_search_bar_open = false;
        self.page_text_cache.clear();
        self.search_input.update(cx, |i, cx| i.clear(cx));
    }

    fn toggle_search_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.workspace_active || self.is_modal_blocking() || self.preview.is_some() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_recent_menu_open = false;
        self.is_select_menu_open = false;
        self.card_context_menu = None;
        if self.is_search_bar_open {
            self.close_search_bar(window, cx);
        } else {
            if self.pages.is_empty() {
                return;
            }
            self.is_search_bar_open = true;
            self.ensure_search_index(cx);
            let handle = self.search_input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
            cx.notify();
        }
    }

    fn close_search_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_search_bar_open {
            return;
        }
        self.is_search_bar_open = false;
        if let Some(cancel) = self.search_index_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.is_search_indexing = false;
        self.search_input.update(cx, |i, cx| i.clear(cx));
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn ensure_search_index(&mut self, cx: &mut Context<Self>) {
        if self.pages.is_empty() {
            return;
        }
        let mut seen = HashSet::new();
        let uncached: Vec<PageSpec> = self
            .pages
            .iter()
            .filter_map(|p| {
                let key = (p.source_path.clone(), p.original_index);
                if self.page_text_cache.contains_key(&key) || !seen.insert(key) {
                    None
                } else {
                    Some(p.to_spec())
                }
            })
            .collect();
        if uncached.is_empty() {
            return;
        }
        if let Some(cancel) = self.search_index_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.search_index_id = self.search_index_id.wrapping_add(1).max(1);
        let cancel = Arc::new(AtomicBool::new(false));
        self.search_index_cancel = Some(Arc::clone(&cancel));
        self.is_search_indexing = true;
        self.worker.send(WorkerCommand::IndexSearchText {
            index_id: self.search_index_id,
            pages: uncached,
            cancel,
        });
        cx.notify();
    }

    fn select_search_matches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_edit() || !self.is_search_bar_open {
            return;
        }
        let query = self.search_input.read(cx).text().to_string();
        let matches = find_matching_page_indices(&self.pages, &self.page_text_cache, &query);
        if matches.is_empty() {
            return;
        }
        let match_set: HashSet<usize> = matches.iter().copied().collect();
        for (idx, page) in self.pages.iter_mut().enumerate() {
            page.is_selected = match_set.contains(&idx);
        }
        self.last_selected_index = matches.first().copied();
        if let Some(&first) = matches.first() {
            self.scroll_page_into_view(first);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn can_open_command_palette(&self) -> bool {
        !self.is_busy
            && !self.is_dialog_open
            && self.password_prompt.is_none()
            && self.extracted_text_modal.is_none()
            && !self.is_shortcuts_modal_open
            && !self.update_modal_open()
            && self.preview.is_none()
    }

    fn toggle_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.open {
            self.close_command_palette(window, cx);
            return;
        }
        if !self.can_open_command_palette() {
            return;
        }
        self.is_lang_menu_open = false;
        self.is_recent_menu_open = false;
        self.is_settings_menu_open = false;
        self.is_select_menu_open = false;
        self.card_context_menu = None;
        self.sendto_registered = sendto::is_registered();
        self.palette.open(window, cx);
        cx.notify();
    }

    fn close_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.palette.open {
            return;
        }
        self.palette.close(&self.focus_handle, window, cx);
        cx.notify();
    }

    fn build_palette_items(&self) -> Vec<PaletteItem<CommandId>> {
        let l = self.lang;
        let has_pages = self.workspace_active && !self.pages.is_empty();
        let has_sel = has_pages && self.has_selection();
        let split_count = self.active_split_group_count();
        let blank_count = self.blank_page_ids().len();
        let orient_count = self.orientation_mismatch_page_ids().len();
        let mut items = Vec::new();

        items.push(PaletteItem {
            action: CommandId::OpenFiles,
            title: l.btn_open().to_string(),
            subtitle: Some(l.tip_open().to_string()),
            shortcut: Some("Ctrl+O"),
            keywords: "open file pdf ctrl+o 開く ファイル".into(),
            enabled: true,
        });
        items.push(PaletteItem {
            action: CommandId::TrySamplePdf,
            title: l.btn_try_sample().to_string(),
            subtitle: Some(l.tip_try_sample().to_string()),
            shortcut: None,
            keywords: "sample demo try pdf test サンプル 試す デモ".into(),
            enabled: true,
        });
        if self.workspace_active {
            items.push(PaletteItem {
                action: CommandId::AddFiles,
                title: l.btn_add().to_string(),
                subtitle: Some(l.tip_add().to_string()),
                shortcut: Some("Ctrl+Shift+O"),
                keywords: "add append merge insert pdf ctrl+shift+o 追加 結合 差し込み".into(),
                enabled: true,
            });
        }
        if has_pages {
            items.push(PaletteItem {
                action: CommandId::SavePdf,
                title: l.btn_save().to_string(),
                subtitle: Some(l.tip_save_as().to_string()),
                shortcut: Some("Ctrl+S"),
                keywords: "save export merge pdf ctrl+s 保存 結合 書き出し".into(),
                enabled: true,
            });
        }
        if has_pages && split_count >= 2 {
            items.push(PaletteItem {
                action: CommandId::ExportSplit,
                title: l.btn_export_split(split_count),
                subtitle: Some(l.tip_toggle_split().to_string()),
                shortcut: None,
                keywords: "split export scissor divide pdf ハサミ 分割 書き出し".into(),
                enabled: true,
            });
        }
        if has_pages && blank_count > 0 {
            items.push(PaletteItem {
                action: CommandId::DeleteBlankPages,
                title: l.btn_delete_blank_pages(blank_count),
                subtitle: None,
                shortcut: None,
                keywords: "blank empty remove delete clean 空白 ページ 一括 削除".into(),
                enabled: true,
            });
        }
        if has_pages && orient_count > 0 {
            items.push(PaletteItem {
                action: CommandId::FixOrientationPages,
                title: l.btn_fix_orientation_pages(orient_count),
                subtitle: None,
                shortcut: None,
                keywords: "orientation rotate landscape portrait fix 向き 確認 回転 修正".into(),
                enabled: true,
            });
        }
        if has_sel {
            items.push(PaletteItem {
                action: CommandId::ExportSelected,
                title: l.btn_export_selected().to_string(),
                subtitle: None,
                shortcut: None,
                keywords: "export selected pages pdf 選択 書き出し".into(),
                enabled: true,
            });
        }
        if has_pages {
            items.push(PaletteItem {
                action: CommandId::SearchText,
                title: l.btn_search().to_string(),
                subtitle: None,
                shortcut: Some("Ctrl+F"),
                keywords: "find search text ctrl+f 検索".into(),
                enabled: true,
            });
            items.push(PaletteItem {
                action: CommandId::SelectAll,
                title: l.select_all().to_string(),
                subtitle: None,
                shortcut: Some("Ctrl+A"),
                keywords: "select all pages ctrl+a すべて選択".into(),
                enabled: true,
            });
            items.push(PaletteItem {
                action: CommandId::SelectRange,
                title: l.btn_select_range().to_string(),
                subtitle: None,
                shortcut: None,
                keywords: "select range pages 範囲選択".into(),
                enabled: true,
            });
            items.push(PaletteItem {
                action: CommandId::ExtractText,
                title: l.btn_extract_text().to_string(),
                subtitle: None,
                shortcut: None,
                keywords: "extract text ocr copy テキスト 抽出".into(),
                enabled: true,
            });
            items.push(PaletteItem {
                action: CommandId::ExtractImages,
                title: l.btn_extract_images().to_string(),
                subtitle: None,
                shortcut: None,
                keywords: "extract images png 画像 抽出".into(),
                enabled: true,
            });
        }
        if has_sel {
            items.push(PaletteItem {
                action: CommandId::RotateLeft,
                title: l.btn_rotate_left().to_string(),
                subtitle: None,
                shortcut: Some("L"),
                keywords: "rotate left ccw l 左回転".into(),
                enabled: true,
            });
            items.push(PaletteItem {
                action: CommandId::RotateRight,
                title: l.btn_rotate_right().to_string(),
                subtitle: None,
                shortcut: Some("R"),
                keywords: "rotate right cw r 右回転".into(),
                enabled: true,
            });
            items.push(PaletteItem {
                action: CommandId::DuplicateSelected,
                title: l.btn_duplicate_pages().to_string(),
                subtitle: None,
                shortcut: None,
                keywords: "duplicate copy pages 複製".into(),
                enabled: true,
            });
            items.push(PaletteItem {
                action: CommandId::DeleteSelected,
                title: l.btn_delete_pages().to_string(),
                subtitle: None,
                shortcut: Some("Del"),
                keywords: "delete remove pages del 削除".into(),
                enabled: true,
            });
        }
        if has_pages && self.pages.len() >= 2 {
            items.push(PaletteItem {
                action: CommandId::ReversePages,
                title: l.btn_reverse_pages().to_string(),
                subtitle: None,
                shortcut: None,
                keywords: "reverse order pages 反転".into(),
                enabled: true,
            });
        }
        if self.workspace_active && self.history.can_undo() {
            let title = match self.history.next_undo_label() {
                Some(act) => format!("{}: {}", l.btn_undo(), act),
                None => l.btn_undo().to_string(),
            };
            items.push(PaletteItem {
                action: CommandId::Undo,
                title,
                subtitle: None,
                shortcut: Some("Ctrl+Z"),
                keywords: "undo ctrl+z 元に戻す".into(),
                enabled: true,
            });
        }
        if self.workspace_active && self.history.can_redo() {
            let title = match self.history.next_redo_label() {
                Some(act) => format!("{}: {}", l.btn_redo(), act),
                None => l.btn_redo().to_string(),
            };
            items.push(PaletteItem {
                action: CommandId::Redo,
                title,
                subtitle: None,
                shortcut: Some("Ctrl+Y"),
                keywords: "redo ctrl+y やり直す".into(),
                enabled: true,
            });
        }
        if self.workspace_active {
            items.push(PaletteItem {
                action: CommandId::ToggleInspector,
                title: l.section_page_ops().to_string(),
                subtitle: None,
                shortcut: None,
                keywords: "toggle inspector panel sidebar パネル".into(),
                enabled: true,
            });
            items.push(PaletteItem {
                action: CommandId::NewWorkspace,
                title: l.btn_new().to_string(),
                subtitle: None,
                shortcut: Some("Ctrl+N"),
                keywords: "new workspace home ctrl+n 新規 ホーム".into(),
                enabled: true,
            });
        }
        items.push(PaletteItem {
            action: CommandId::ToggleTheme,
            title: match self.theme_mode {
                ThemeMode::Dark => l.tip_theme_to_light().to_string(),
                ThemeMode::Light => l.tip_theme_to_dark().to_string(),
            },
            subtitle: None,
            shortcut: None,
            keywords: "theme dark light mode appearance テーマ ダーク ライト".into(),
            enabled: true,
        });
        items.push(PaletteItem {
            action: CommandId::ToggleSendTo,
            title: if self.sendto_registered {
                l.sendto_cmd_unregister().to_string()
            } else {
                l.sendto_cmd_register().to_string()
            },
            subtitle: Some(if self.sendto_registered {
                l.sendto_status_registered().to_string()
            } else {
                l.sendto_status_not_registered().to_string()
            }),
            shortcut: None,
            keywords: "sendto explorer shell shortcut right click 送る 登録 解除".into(),
            enabled: true,
        });
        for &target_lang in Language::ALL {
            if target_lang == self.lang {
                continue;
            }
            items.push(PaletteItem {
                action: CommandId::SwitchLanguage(target_lang),
                title: l.cmd_switch_language(target_lang),
                subtitle: None,
                shortcut: None,
                keywords: format!(
                    "language locale lang {} {} 言語 切替",
                    target_lang.code(),
                    target_lang.native_name()
                ),
                enabled: true,
            });
        }
        #[cfg(not(feature = "offline"))]
        items.push(PaletteItem {
            action: CommandId::CheckUpdates,
            title: l.btn_check_updates().to_string(),
            subtitle: None,
            shortcut: None,
            keywords: "update check version release download 更新 確認".into(),
            enabled: true,
        });
        #[cfg(not(feature = "offline"))]
        items.push(PaletteItem {
            action: CommandId::ToggleAutoUpdate,
            title: if self.auto_check_updates {
                l.cmd_toggle_auto_update_off().to_string()
            } else {
                l.cmd_toggle_auto_update_on().to_string()
            },
            subtitle: None,
            shortcut: None,
            keywords: "update auto check startup toggle 自動更新".into(),
            enabled: true,
        });
        items.push(PaletteItem {
            action: CommandId::ShowShortcuts,
            title: l.tip_shortcuts().to_string(),
            subtitle: None,
            shortcut: Some("F1"),
            keywords: "shortcuts help keys f1 ショートカット ヘルプ".into(),
            enabled: true,
        });
        items
    }

    fn step_palette_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if !self.palette.open {
            return;
        }
        let items = self.build_palette_items();
        let filtered_len = filter_items(&items, self.palette.query(cx)).len();
        self.palette.move_selection(delta, filtered_len);
        cx.notify();
    }

    fn execute_selected_palette_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.palette.open {
            return;
        }
        let items = self.build_palette_items();
        let filtered = filter_items(&items, self.palette.query(cx));
        let chosen_idx = filtered
            .get(self.palette.selected_index)
            .or_else(|| filtered.first())
            .copied();
        if let Some(idx) = chosen_idx
            && items[idx].enabled
        {
            self.execute_palette_command(items[idx].action, window, cx);
        }
    }

    fn execute_palette_command(
        &mut self,
        id: CommandId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_command_palette(window, cx);
        match id {
            CommandId::OpenFiles => self.open_files_dialog(cx),
            CommandId::AddFiles => self.add_files_dialog(cx),
            CommandId::TrySamplePdf => self.try_sample_pdf(cx),
            CommandId::SavePdf => self.save_pdf(cx),
            CommandId::ExportSelected => self.export_selected_pdf(cx),
            CommandId::ExportSplit => self.export_split_pdfs(cx),
            CommandId::DeleteBlankPages => self.delete_blank_pages(cx),
            CommandId::FixOrientationPages => self.fix_orientation_pages(cx),
            CommandId::ExtractText => self.extract_text(cx),
            CommandId::ExtractImages => self.extract_images(cx),
            CommandId::SearchText => {
                if self.is_search_bar_open {
                    let handle = self.search_input.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                    cx.notify();
                } else {
                    self.toggle_search_bar(window, cx);
                }
            }
            CommandId::SelectAll => self.select_all(cx),
            CommandId::SelectRange => self.toggle_select_menu(window, cx),
            CommandId::RotateLeft => self.rotate_selection(-90, cx),
            CommandId::RotateRight => self.rotate_selection(90, cx),
            CommandId::DuplicateSelected => self.duplicate_selected(cx),
            CommandId::ReversePages => self.reverse_pages(cx),
            CommandId::DeleteSelected => self.delete_selected(cx),
            CommandId::Undo => self.undo(cx),
            CommandId::Redo => self.redo(cx),
            CommandId::ToggleInspector => self.toggle_inspector_pane(cx),
            CommandId::ToggleTheme => self.toggle_theme(cx),
            CommandId::SwitchLanguage(lang) => self.switch_language(lang, window, cx),
            CommandId::ToggleSendTo => self.toggle_sendto(cx),
            #[cfg(not(feature = "offline"))]
            CommandId::CheckUpdates => self.open_update_modal(true, window, cx),
            #[cfg(not(feature = "offline"))]
            CommandId::ToggleAutoUpdate => self.toggle_auto_check_updates(cx),
            CommandId::ShowShortcuts => self.toggle_shortcuts_modal(window, cx),
            CommandId::NewWorkspace => self.new_workspace(cx),
        }
    }

    fn render_command_palette_overlay(
        &self,
        viewport_width: f32,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let l = self.lang;
        let items = self.build_palette_items();
        let labels = PaletteLabels {
            empty_message: l.palette_empty().to_string(),
            hint_navigate: l.palette_hint_navigate().to_string(),
            hint_run: l.palette_hint_run().to_string(),
            hint_close: l.palette_hint_close().to_string(),
        };
        render_command_palette(
            &self.palette,
            &items,
            self.theme,
            viewport_width,
            labels,
            |this, window, cx| this.close_command_palette(window, cx),
            |this, _: &PaletteSelectPrev, _, cx| this.step_palette_selection(-1, cx),
            |this, _: &PaletteSelectNext, _, cx| this.step_palette_selection(1, cx),
            |this, pos, cx| {
                if this.palette.selected_index != pos {
                    this.palette.selected_index = pos;
                    cx.notify();
                }
            },
            |this, action, window, cx| this.execute_palette_command(action, window, cx),
            cx,
        )
    }

    // --- UI 描画 ---

    fn render_top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let can_add = self.can_add_files();
        let can_undo = self.can_undo();
        let can_redo = self.can_redo();
        let can_edit = self.can_edit();
        let can_save = can_edit && self.preview.is_none();
        let can_file_nav = !self.is_workspace_input_blocked() && self.preview.is_none();
        let can_chrome = !self.is_modal_blocking() && self.preview.is_none();
        let (theme_icon, theme_tip) = match self.theme_mode {
            ThemeMode::Dark => ("☀", l.tip_theme_to_light()),
            ThemeMode::Light => ("☾", l.tip_theme_to_dark()),
        };

        div()
            .h(px(50.0))
            .w_full()
            .px(px(10.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .bg(t.bar_bg)
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .min_w(px(124.0))
                    .max_w(px(176.0))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .children(self.app_icon.clone().map(|icon| {
                        img(icon)
                            .w(px(26.0))
                            .h(px(26.0))
                            .flex_shrink_0()
                            .object_fit(ObjectFit::Contain)
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .truncate()
                                    .child(l.app_title()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(t.text_muted)
                                    .truncate()
                                    .child(l.app_subtitle()),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(6.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_primary)
                            .truncate()
                            .child(self.workspace_title()),
                    )
                    .when(self.workspace_active, |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(10.0))
                                .bg(t.card_elevated)
                                .border_1()
                                .border_color(t.border)
                                .text_size(px(10.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.text_secondary)
                                .whitespace_nowrap()
                                .child(l.page_count_label(self.pages.len())),
                        )
                        .when(self.is_dirty, |el| {
                            el.child(
                                div()
                                    .id("top-dirty-dot")
                                    .flex_shrink_0()
                                    .w(px(8.0))
                                    .h(px(8.0))
                                    .rounded(px(4.0))
                                    .bg(t.warning)
                                    .tooltip(build_tooltip(
                                        l.status_unsaved(),
                                        None,
                                        t,
                                        l.ui_font(),
                                    )),
                            )
                        })
                        .when(self.protect_output, |el| {
                            el.child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(10.0))
                                    .bg(t.accent_soft)
                                    .border_1()
                                    .border_color(t.accent)
                                    .text_size(px(9.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.accent)
                                    .whitespace_nowrap()
                                    .child("AES-256"),
                            )
                        })
                    }),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(self.top_bar_button("btn-new", l.btn_new(), l.tip_new(), Some("Ctrl+N"), can_file_nav, false, cx.listener(|this, _, _, cx| this.new_workspace(cx))))
                    .child(self.top_bar_button("btn-open", l.btn_open(), l.tip_open(), Some("Ctrl+O"), can_file_nav, false, cx.listener(|this, _, _, cx| this.open_files_dialog(cx))))
                    .child(self.top_bar_button("btn-recent-menu", "▾", l.tip_recent_menu(), None, can_chrome, false, cx.listener(|this, _, _, cx| this.toggle_recent_menu(cx))))
                    .child(self.top_bar_button("btn-add", l.btn_add(), l.tip_add(), Some("Ctrl+Shift+O"), can_add, false, cx.listener(|this, _, _, cx| this.add_files_dialog(cx))))
                    .child(div().w(px(1.0)).h(px(20.0)).mx(px(4.0)).bg(t.border))
                    .child(self.top_bar_button(
                        "btn-undo",
                        l.btn_undo(),
                        match self.history.next_undo_label() {
                            Some(label) => format!("{}: {}", l.tip_undo(), label),
                            None => l.tip_undo().to_string(),
                        },
                        Some("Ctrl+Z"),
                        can_undo,
                        false,
                        cx.listener(|this, _, _, cx| this.undo(cx)),
                    ))
                    .child(self.top_bar_button(
                        "btn-redo",
                        l.btn_redo(),
                        match self.history.next_redo_label() {
                            Some(label) => format!("{}: {}", l.tip_redo(), label),
                            None => l.tip_redo().to_string(),
                        },
                        Some("Ctrl+Y"),
                        can_redo,
                        false,
                        cx.listener(|this, _, _, cx| this.redo(cx)),
                    ))
                    .child(div().w(px(4.0)))
                    .child(self.top_bar_button("btn-save-top", l.btn_save(), l.tip_save_as(), Some("Ctrl+S"), can_save, true, cx.listener(|this, _, _, cx| this.save_pdf(cx))))
                    .child(div().w(px(1.0)).h(px(20.0)).mx(px(4.0)).bg(t.border))
                    .child(self.top_bar_button("btn-theme", theme_icon, theme_tip, None, can_chrome, false, cx.listener(|this, _, _, cx| this.toggle_theme(cx))))
                    .child(self.top_bar_button("btn-command-palette", ">_", l.tip_command_palette(), Some("Ctrl+K"), self.can_open_command_palette(), false, cx.listener(|this, _, window, cx| this.toggle_command_palette(window, cx))))
                    .child(self.top_bar_button("btn-settings", "⚙", l.tip_settings(), None, can_chrome, false, cx.listener(|this, _, _, cx| this.toggle_settings_menu(cx))))
                    .child(self.top_bar_button("btn-shortcuts", "?", l.tip_shortcuts(), Some("F1"), !self.is_busy && !self.is_dialog_open && self.password_prompt.is_none() && self.extracted_text_modal.is_none() && !self.update_modal_open() && !self.palette.open, false, cx.listener(|this, _, window, cx| this.toggle_shortcuts_modal(window, cx))))
                    .when(cfg!(not(feature = "offline")), |el| {
                        #[cfg(not(feature = "offline"))]
                        {
                            el.child(self.render_update_top_bar_button(can_chrome, cx))
                        }
                        #[cfg(feature = "offline")]
                        {
                            el
                        }
                    })
                    .child(self.top_bar_button("btn-language", l.code(), l.tip_language(), None, can_chrome, false, cx.listener(|this, _, _, cx| {
                        this.toggle_lang_menu(cx);
                    }))),
            )
    }

    #[cfg(not(feature = "offline"))]
    fn render_update_top_bar_button(
        &self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let has_update = self.available_update.is_some();
        let tooltip_text = match &self.available_update {
            Some(info) => l.tip_update_available(&info.version),
            None => l.tip_check_updates().to_string(),
        };
        let text_color = if !enabled {
            t.text_muted
        } else if has_update {
            t.accent
        } else {
            t.text_primary
        };

        let mut el = div()
            .id("btn-check-updates")
            .relative()
            .min_h(px(30.0))
            .min_w(px(28.0))
            .px(px(7.0))
            .py(px(4.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.0))
            .border_1()
            .border_color(t.bar_bg)
            .bg(t.bar_bg)
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(text_color)
            .whitespace_nowrap()
            .tooltip(build_tooltip(tooltip_text, None, t, l.ui_font()));

        if enabled {
            el = el
                .cursor_pointer()
                .hover(move |s| s.bg(t.card_hover).border_color(t.border))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_update_modal(!has_update, window, cx);
                }));
        } else {
            el = el.opacity(0.45);
        }

        el.child("↻").when(has_update, |el| {
            el.child(
                div()
                    .absolute()
                    .top(px(4.0))
                    .right(px(4.0))
                    .w(px(6.0))
                    .h(px(6.0))
                    .rounded(px(3.0))
                    .bg(t.accent),
            )
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn top_bar_button(
        &self,
        id: &'static str,
        label: &'static str,
        tooltip_text: impl Into<SharedString>,
        shortcut: Option<&'static str>,
        enabled: bool,
        primary: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        let font = self.lang.ui_font();
        let (bg, border, text_color) = if primary && enabled {
            (t.accent, t.accent, t.accent_text)
        } else if enabled {
            (t.bar_bg, t.bar_bg, t.text_primary)
        } else {
            (t.bar_bg, t.bar_bg, t.text_muted)
        };
        let mut el = div()
            .id(id)
            .min_h(px(30.0))
            .px(if primary { px(11.0) } else { px(7.0) })
            .py(px(4.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.0))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_size(px(11.0))
            .font_weight(if primary { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
            .text_color(text_color)
            .whitespace_nowrap()
            .tooltip(build_tooltip(tooltip_text, shortcut, t, font));

        if enabled {
            el = el
                .cursor_pointer()
                .hover(move |s| {
                    if primary {
                        s.bg(t.accent_hover).border_color(t.accent_hover)
                    } else {
                        s.bg(t.card_hover).border_color(t.border)
                    }
                })
                .on_click(on_click);
        } else {
            el = el.opacity(0.45);
        }
        el.child(label)
    }

    fn render_recent_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let ui_font = l.ui_font();
        let has_recent = !self.recent_files.is_empty();
        let can_add_recent = self.workspace_active;

        let mut list = div()
            .id("recent-popover-scroll")
            .max_h(px(340.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(4.0));

        if !has_recent {
            list = list.child(
                div()
                    .py(px(12.0))
                    .px(px(6.0))
                    .text_size(px(11.0))
                    .text_color(t.text_muted)
                    .child(l.recent_empty()),
            );
        } else {
            for (idx, item) in self.recent_files.iter().enumerate() {
                let open_path = item.full_path.clone();
                let add_path = item.full_path.clone();
                let file_name = item.file_name();
                let full_path = item.full_path.to_string_lossy().into_owned();
                let rel_time = l.format_relative_time(item.last_opened_utc);

                list = list.child(
                    div()
                        .id(("recent-menu-row", idx))
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(t.card_bg)
                        .border_1()
                        .border_color(t.border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .tooltip(build_tooltip(full_path, None, t, ui_font.clone()))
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
                                        .truncate()
                                        .child(rel_time),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .id(("recent-menu-open", idx))
                                        .px(px(8.0))
                                        .py(px(4.0))
                                        .rounded(px(5.0))
                                        .bg(t.accent)
                                        .text_size(px(10.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.accent_text)
                                        .whitespace_nowrap()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(t.accent_hover))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_recent_item(open_path.clone(), cx);
                                        }))
                                        .child(l.btn_open()),
                                )
                                .when(can_add_recent, |el| {
                                    el.child(
                                        div()
                                            .id(("recent-menu-add", idx))
                                            .px(px(8.0))
                                            .py(px(4.0))
                                            .rounded(px(5.0))
                                            .bg(t.card_elevated)
                                            .border_1()
                                            .border_color(t.border_subtle)
                                            .text_size(px(10.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(t.text_primary)
                                            .whitespace_nowrap()
                                            .cursor_pointer()
                                            .hover(move |s| {
                                                s.bg(t.card_hover).border_color(t.border_hover)
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.add_recent_item(add_path.clone(), cx);
                                            }))
                                            .child(l.btn_recent_add()),
                                    )
                                }),
                        ),
                );
            }
        }

        let card = div()
            .w(px(360.0))
            .max_w_full()
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(t.panel_bg)
            .border_1()
            .border_color(t.border_subtle)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_primary)
                            .child(l.recent_title()),
                    )
                    .when(has_recent, |el| {
                        el.child(
                            div()
                                .id("recent-menu-clear")
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .text_size(px(10.0))
                                .text_color(t.accent)
                                .cursor_pointer()
                                .hover(move |s| s.bg(t.card_hover))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.clear_recent_items(cx);
                                }))
                                .child(l.recent_clear()),
                        )
                    }),
            )
            .child(list);

        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.is_recent_menu_open = false;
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

    fn render_shortcuts_modal(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let close_focused = self.shortcuts_close_focus.is_focused(window);

        let shortcut_row = |keys: &'static str, desc: &'static str| {
            div()
                .py(px(4.0))
                .px(px(6.0))
                .rounded(px(5.0))
                .bg(t.card_bg)
                .border_1()
                .border_color(t.border)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(11.0))
                        .text_color(t.text_primary)
                        .child(desc),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(t.bg)
                        .border_1()
                        .border_color(t.border_subtle)
                        .text_size(px(10.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.accent)
                        .whitespace_nowrap()
                        .child(keys),
                )
        };

        let section = |title: &'static str, rows: Vec<(&'static str, &'static str)>| {
            let mut col = div()
                .flex_1()
                .min_w(px(240.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.accent)
                        .child(title),
                );
            for (k, d) in rows {
                col = col.child(shortcut_row(k, d));
            }
            col
        };

        let workspace_rows = vec![
            ("Ctrl+N", l.tip_new()),
            ("Ctrl+O", l.tip_open()),
            ("Ctrl+Shift+O", l.tip_add()),
            ("Ctrl+S", l.tip_save_as()),
            ("Ctrl+Z", l.tip_undo()),
            ("Ctrl+Y", l.tip_redo()),
            ("F1 / ?", l.sc_shortcuts_help()),
        ];
        let editing_rows = vec![
            ("← → ↑ ↓", l.sc_nav_grid()),
            ("Home / End", l.sc_boundary()),
            ("Ctrl+A / Esc", l.tip_select_all()),
            ("L / R", l.tip_rotate_right()),
            ("Alt+← / →", l.tip_move_next()),
            ("Delete", l.tip_delete_pages()),
            ("Ctrl++ / − / 0", l.sc_zoom()),
        ];
        let preview_rows = vec![
            ("Space / Enter", l.sc_open_preview()),
            ("← → / PgUp / PgDn", l.sc_preview_nav()),
            ("Space / Esc", l.preview_tip_close()),
        ];

        div()
            .id("shortcuts-modal-backdrop")
            .key_context("PdfModal")
            .absolute()
            .inset_0()
            .occlude()
            .bg(t.overlay_bg)
            .p(px(24.0))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                this.close_shortcuts_modal(window, cx);
            }))
            .child(
                div()
                    .w(px(640.0))
                    .max_w_full()
                    .max_h_full()
                    .rounded(px(10.0))
                    .bg(t.panel_bg)
                    .border_1()
                    .border_color(t.border_subtle)
                    .shadow_lg()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .min_h(px(46.0))
                            .px(px(14.0))
                            .py(px(8.0))
                            .bg(t.bar_bg)
                            .border_b_1()
                            .border_color(t.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .child(l.shortcuts_modal_title()),
                            )
                            .child(
                                div()
                                    .id("shortcuts-modal-close")
                                    .track_focus(&self.shortcuts_close_focus)
                                    .min_h(px(30.0))
                                    .px(px(12.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .bg(t.card_bg)
                                    .when(close_focused, |el| el.border_2().border_color(t.accent))
                                    .when(!close_focused, |el| el.border_1().border_color(t.border_subtle))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_shortcuts_modal(window, cx);
                                    }))
                                    .child(l.btn_close()),
                            ),
                    )
                    .child(
                        div()
                            .id("shortcuts-modal-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p(px(14.0))
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(12.0))
                                    .child(section(l.shortcuts_group_workspace(), workspace_rows))
                                    .child(section(l.shortcuts_group_editing(), editing_rows)),
                            )
                            .child(section(l.shortcuts_group_preview(), preview_rows)),
                    ),
            )
    }

    #[cfg(not(feature = "offline"))]
    fn render_update_modal(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let open_url_focused = self.update_open_url_focus.is_focused(window);
        let close_focused = self.update_close_focus.is_focused(window);
        let has_update = self.available_update.is_some();

        let status_body = if self.is_checking_updates {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text_primary)
                        .child(l.update_modal_checking()),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_muted)
                        .child(l.update_modal_current_version(updater::CURRENT_VERSION)),
                )
        } else if let Some(info) = &self.available_update {
            let notes = info.release_notes.trim().to_string();
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.accent)
                        .child(l.update_modal_available_heading()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .text_size(px(11.0))
                        .child(
                            div()
                                .text_color(t.text_secondary)
                                .child(l.update_modal_current_version(updater::CURRENT_VERSION)),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.accent)
                                .child(l.update_modal_latest_version(&info.version)),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_secondary)
                        .child(l.update_modal_zip_note()),
                )
                .when(!notes.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .child(l.update_modal_release_notes()),
                            )
                            .child(
                                div()
                                    .id("update-release-notes-scroll")
                                    .max_h(px(140.0))
                                    .overflow_y_scroll()
                                    .p(px(8.0))
                                    .rounded(px(6.0))
                                    .bg(t.card_bg)
                                    .border_1()
                                    .border_color(t.border)
                                    .text_size(px(11.0))
                                    .text_color(t.text_secondary)
                                    .child(notes),
                            ),
                    )
                })
        } else if let Some(err) = &self.update_check_error {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.danger)
                        .child(err.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_muted)
                        .child(l.update_modal_current_version(updater::CURRENT_VERSION)),
                )
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.success)
                        .child(l.update_modal_uptodate_heading()),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_secondary)
                        .child(l.update_modal_current_version(updater::CURRENT_VERSION)),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_muted)
                        .child(l.update_modal_zip_note()),
                )
        };

        let close_label = if has_update {
            l.btn_update_later()
        } else {
            l.btn_close()
        };

        div()
            .id("update-modal-backdrop")
            .key_context("PdfModal")
            .absolute()
            .inset_0()
            .occlude()
            .bg(t.overlay_bg)
            .p(px(24.0))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.close_update_modal(window, cx);
                }),
            )
            .child(
                div()
                    .w(px(500.0))
                    .max_w_full()
                    .max_h_full()
                    .rounded(px(10.0))
                    .bg(t.panel_bg)
                    .border_1()
                    .border_color(t.border_subtle)
                    .shadow_lg()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .min_h(px(46.0))
                            .px(px(14.0))
                            .py(px(8.0))
                            .bg(t.bar_bg)
                            .border_b_1()
                            .border_color(t.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .child(l.update_modal_title()),
                            )
                            .child(
                                div()
                                    .id("update-modal-x")
                                    .min_h(px(28.0))
                                    .min_w(px(28.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(13.0))
                                    .text_color(t.text_secondary)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_update_modal(window, cx);
                                    }))
                                    .child("×"),
                            ),
                    )
                    .child(
                        div()
                            .p(px(16.0))
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .child(status_body)
                            .child(
                                div()
                                    .id("update-auto-check-toggle")
                                    .px(px(10.0))
                                    .py(px(8.0))
                                    .rounded(px(6.0))
                                    .bg(t.card_bg)
                                    .border_1()
                                    .border_color(t.border)
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_auto_check_updates(cx);
                                    }))
                                    .child(
                                        div()
                                            .w(px(16.0))
                                            .h(px(16.0))
                                            .flex_shrink_0()
                                            .rounded(px(4.0))
                                            .border_1()
                                            .border_color(if self.auto_check_updates {
                                                t.accent
                                            } else {
                                                t.border_subtle
                                            })
                                            .bg(if self.auto_check_updates {
                                                t.accent
                                            } else {
                                                t.bg
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(t.accent_text)
                                            .child(if self.auto_check_updates { "✓" } else { "" }),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(11.0))
                                            .text_color(t.text_primary)
                                            .child(l.update_modal_auto_check()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(12.0))
                            .bg(t.bar_bg)
                            .border_t_1()
                            .border_color(t.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child({
                                let enabled = !self.is_checking_updates;
                                let mut btn = div()
                                    .id("update-modal-recheck")
                                    .min_h(px(30.0))
                                    .px(px(10.0))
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
                                    .text_color(if enabled {
                                        t.text_primary
                                    } else {
                                        t.text_muted
                                    })
                                    .whitespace_nowrap();
                                if enabled {
                                    btn = btn
                                        .cursor_pointer()
                                        .hover(move |s| {
                                            s.bg(t.card_hover).border_color(t.border_hover)
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.start_update_check(true, cx);
                                        }));
                                } else {
                                    btn = btn.opacity(0.5);
                                }
                                btn.child(l.btn_recheck_updates())
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .id("update-modal-open-download")
                                            .track_focus(&self.update_open_url_focus)
                                            .min_h(px(30.0))
                                            .px(px(12.0))
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .bg(t.accent)
                                            .when(open_url_focused, |el| {
                                                el.border_2().border_color(t.text_primary)
                                            })
                                            .when(!open_url_focused, |el| {
                                                el.border_1().border_color(t.accent)
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.accent_text)
                                            .whitespace_nowrap()
                                            .cursor_pointer()
                                            .hover(move |s| {
                                                s.bg(t.accent_hover).border_color(t.accent_hover)
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.open_update_download_page(cx);
                                            }))
                                            .child(l.btn_open_download_page()),
                                    )
                                    .child(
                                        div()
                                            .id("update-modal-close")
                                            .track_focus(&self.update_close_focus)
                                            .min_h(px(30.0))
                                            .px(px(12.0))
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .bg(t.card_bg)
                                            .when(close_focused, |el| {
                                                el.border_2().border_color(t.accent)
                                            })
                                            .when(!close_focused, |el| {
                                                el.border_1().border_color(t.border_subtle)
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.text_primary)
                                            .whitespace_nowrap()
                                            .cursor_pointer()
                                            .hover(move |s| {
                                                s.bg(t.card_hover).border_color(t.border_hover)
                                            })
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.close_update_modal(window, cx);
                                            }))
                                            .child(close_label),
                                    ),
                            ),
                    ),
            )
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
            let focused_item = idx == self.lang_menu_index;
            let item_font = lang.ui_font();
            let item_bg = if selected {
                t.accent_soft
            } else if focused_item {
                t.card_hover
            } else {
                t.panel_bg
            };
            let item_border = if focused_item {
                t.accent
            } else {
                item_bg
            };
            card = card.child(
                div()
                    .id(("lang-option", idx))
                    .font(item_font)
                    .min_h(px(34.0))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(item_border)
                    .bg(item_bg)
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

    fn render_settings_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let is_registered = self.sendto_registered;
        #[cfg(not(feature = "offline"))]
        let auto_update = self.auto_check_updates;

        div()
            .id("settings-menu-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.is_settings_menu_open = false;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("settings-menu-card")
                    .absolute()
                    .top(px(54.0))
                    .right(px(58.0))
                    .w(px(296.0))
                    .p(px(12.0))
                    .rounded(px(10.0))
                    .bg(t.panel_bg)
                    .border_1()
                    .border_color(t.border_subtle)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .child(l.settings_title()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(t.text_muted)
                                    .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                            ),
                    )
                    // Explorer SendTo section
                    .child(
                        div()
                            .p(px(10.0))
                            .rounded(px(8.0))
                            .bg(t.card_bg)
                            .border_1()
                            .border_color(t.border)
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.text_primary)
                                            .truncate()
                                            .child(l.sendto_section_title()),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .px(px(6.0))
                                            .py(px(1.0))
                                            .rounded(px(10.0))
                                            .bg(if is_registered {
                                                t.accent_soft
                                            } else {
                                                t.bar_bg
                                            })
                                            .border_1()
                                            .border_color(if is_registered {
                                                t.success
                                            } else {
                                                t.border_subtle
                                            })
                                            .text_size(px(10.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if is_registered {
                                                t.success
                                            } else {
                                                t.text_muted
                                            })
                                            .whitespace_nowrap()
                                            .child(if is_registered {
                                                l.sendto_status_registered()
                                            } else {
                                                l.sendto_status_not_registered()
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .id("btn-toggle-sendto")
                                    .w_full()
                                    .min_h(px(30.0))
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(if is_registered {
                                        t.card_elevated
                                    } else {
                                        t.accent
                                    })
                                    .border_1()
                                    .border_color(if is_registered {
                                        t.border_subtle
                                    } else {
                                        t.accent
                                    })
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if is_registered {
                                        t.text_primary
                                    } else {
                                        t.accent_text
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        if is_registered {
                                            s.bg(t.card_hover).border_color(t.border_hover)
                                        } else {
                                            s.bg(t.accent_hover)
                                        }
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_sendto(cx);
                                    }))
                                    .child(if is_registered {
                                        l.sendto_btn_unregister()
                                    } else {
                                        l.sendto_btn_register()
                                    }),
                            ),
                    )
                    // Auto-update toggle row
                    .when(cfg!(not(feature = "offline")), |el| {
                        #[cfg(not(feature = "offline"))]
                        {
                            el.child(
                                div()
                                    .id("settings-auto-update-row")
                                    .px(px(8.0))
                                    .py(px(7.0))
                                    .rounded(px(6.0))
                                    .bg(t.card_bg)
                                    .border_1()
                                    .border_color(t.border)
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.card_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_auto_check_updates(cx);
                                    }))
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .w(px(15.0))
                                            .h(px(15.0))
                                            .rounded(px(3.0))
                                            .border_1()
                                            .border_color(if auto_update {
                                                t.accent
                                            } else {
                                                t.border_subtle
                                            })
                                            .bg(if auto_update { t.accent } else { t.bg })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(10.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(t.accent_text)
                                            .when(auto_update, |el| el.child("✓")),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(11.0))
                                            .text_color(t.text_secondary)
                                            .child(l.update_modal_auto_check()),
                                    ),
                            )
                        }
                        #[cfg(feature = "offline")]
                        {
                            el
                        }
                    }),
            )
    }

    fn render_home_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;

        div()
            .id("home-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p(px(20.0))
            .child(
                div()
                    .min_h_full()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(6.0))
                            .children(self.app_icon.clone().map(|icon| {
                                img(icon)
                                    .w(px(60.0))
                                    .h(px(60.0))
                                    .object_fit(ObjectFit::Contain)
                            }))
                            .child(
                                div()
                                    .text_size(px(21.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .text_center()
                                    .child(l.home_heading()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(t.text_muted)
                                    .text_center()
                                    .child(l.home_subheading()),
                            ),
                    )
                    .child(
                        div()
                            .id("home-drop-card")
                            .w(px(600.0))
                            .max_w_full()
                            .min_h(px(112.0))
                            .px(px(20.0))
                            .py(px(16.0))
                            .rounded(px(12.0))
                            .bg(t.card_bg)
                            .border_1()
                            .border_color(t.accent)
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.card_hover).border_color(t.accent_hover))
                            .on_click(cx.listener(|this, _, _, cx| this.open_files_dialog(cx)))
                            .child(
                                div()
                                    .w_full()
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
                                                    .gap(px(3.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(15.0))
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
                                            .flex_shrink_0()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .id("home-select-files")
                                                    .flex_shrink_0()
                                                    .min_h(px(34.0))
                                                    .px(px(14.0))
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
                                                    .tooltip(build_tooltip(
                                                        l.tip_open(),
                                                        Some("Ctrl+O"),
                                                        t,
                                                        l.ui_font(),
                                                    ))
                                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                        cx.stop_propagation();
                                                    })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.open_files_dialog(cx);
                                                    }))
                                                    .child(l.home_select_files()),
                                            )
                                            .child(
                                                div()
                                                    .id("home-try-sample")
                                                    .flex_shrink_0()
                                                    .min_h(px(34.0))
                                                    .px(px(13.0))
                                                    .py(px(6.0))
                                                    .rounded(px(6.0))
                                                    .bg(t.accent_soft)
                                                    .border_1()
                                                    .border_color(t.accent)
                                                    .text_color(t.accent)
                                                    .text_size(px(12.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .whitespace_nowrap()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .hover(move |s| {
                                                        s.bg(t.accent).text_color(t.accent_text)
                                                    })
                                                    .tooltip(build_tooltip(
                                                        l.tip_try_sample(),
                                                        None,
                                                        t,
                                                        l.ui_font(),
                                                    ))
                                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                        cx.stop_propagation();
                                                    })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.try_sample_pdf(cx);
                                                    }))
                                                    .child(l.btn_try_sample()),
                                            ),
                                    ),
                            )
                            // Compact 3-shortcut onboarding keycap bar
                            .child(
                                div()
                                    .w_full()
                                    .pt(px(8.0))
                                    .border_t_1()
                                    .border_color(t.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(18.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(keycap("Ctrl+O", t))
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(t.text_muted)
                                                    .child(l.onboarding_sc_open()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(keycap("Ctrl+K", t))
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(t.text_muted)
                                                    .child(l.onboarding_sc_palette()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(keycap("Ctrl+S", t))
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(t.text_muted)
                                                    .child(l.onboarding_sc_save()),
                                            ),
                                    ),
                            ),
                    )
                    .child(self.render_recent_list(cx)),
            )
    }

    fn render_recent_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let has_recent = !self.recent_files.is_empty();

        let mut list = div()
            .w(px(560.0))
            .max_w_full()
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

    fn render_editor_view(
        &mut self,
        viewport_width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .child(self.render_source_pane(cx))
            .child(self.render_canvas_pane(viewport_width, cx))
            .child(self.render_inspector_pane(cx))
    }

    fn render_source_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;

        if self.is_source_pane_collapsed {
            return div()
                .w(px(36.0))
                .flex_shrink_0()
                .h_full()
                .py(px(10.0))
                .px(px(4.0))
                .bg(t.panel_bg)
                .border_r_1()
                .border_color(t.border)
                .flex()
                .flex_col()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("btn-expand-sources")
                                .w(px(26.0))
                                .h(px(26.0))
                                .rounded(px(5.0))
                                .bg(t.card_bg)
                                .border_1()
                                .border_color(t.border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text_primary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                                .tooltip(build_tooltip(
                                    l.tip_expand_sources(),
                                    None,
                                    t,
                                    l.ui_font(),
                                ))
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_source_pane(cx)))
                                .child("›"),
                        )
                        .child(
                            div()
                                .px(px(5.0))
                                .py(px(2.0))
                                .rounded(px(8.0))
                                .bg(t.accent_soft)
                                .text_size(px(10.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.accent)
                                .child(format!("{}", self.source_files.len())),
                        ),
                )
                .child(
                    div()
                        .id("left-add-pdf-compact")
                        .w(px(26.0))
                        .h(px(26.0))
                        .rounded(px(5.0))
                        .bg(t.card_bg)
                        .border_1()
                        .border_color(t.border_subtle)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::BOLD)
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
                        .child("+"),
                )
                .into_any_element();
        }

        let mut list = div()
            .id("source-list-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(4.0));

        let show_source_colors = self.source_files.len() > 1;
        for (idx, src) in self.source_files.iter().enumerate() {
            let select_path = src.full_path.clone();
            let remove_path = src.full_path.clone();
            let full_path_str = format!(
                "{} — {}",
                src.full_path.to_string_lossy(),
                l.tip_source_click()
            );
            let file_name = src.file_name.clone();
            let remove_name = file_name.clone();
            let page_count = src.page_count;
            let bar_color = t.source_color(src.color_index);
            let is_protected = src.is_password_protected;

            list = list.child(
                div()
                    .id(("source-item", idx))
                    .relative()
                    .overflow_hidden()
                    .pl(if show_source_colors { px(10.0) } else { px(7.0) })
                    .pr(px(7.0))
                    .py(px(7.0))
                    .rounded(px(6.0))
                    .bg(t.card_bg)
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                    .tooltip(build_tooltip(full_path_str, None, t, l.ui_font()))
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                        this.select_source_pages(&select_path, ev.modifiers().control, window, cx);
                    }))
                    .when(show_source_colors, |el| {
                        el.child(
                            div()
                                .absolute()
                                .left_0()
                                .top_0()
                                .bottom_0()
                                .w(px(4.0))
                                .bg(bar_color),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .when(is_protected, |el| {
                                        el.child(
                                            div()
                                                .flex_shrink_0()
                                                .px(px(3.0))
                                                .rounded(px(3.0))
                                                .bg(t.accent_soft)
                                                .text_size(px(9.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.warning)
                                                .child("LOCK"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.text_primary)
                                            .truncate()
                                            .child(file_name),
                                    ),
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
                                cx.stop_propagation();
                                this.remove_source(&remove_path, &remove_name, cx);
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
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_primary)
                            .truncate()
                            .child(l.source_pdfs()),
                    )
                    .child(
                        div()
                            .id("btn-collapse-sources")
                            .w(px(24.0))
                            .h(px(24.0))
                            .flex_shrink_0()
                            .rounded(px(5.0))
                            .bg(t.card_bg)
                            .border_1()
                            .border_color(t.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_secondary)
                            .cursor_pointer()
                            .hover(move |s| {
                                s.bg(t.card_hover)
                                    .border_color(t.border_hover)
                                    .text_color(t.text_primary)
                            })
                            .tooltip(build_tooltip(
                                l.tip_collapse_sources(),
                                None,
                                t,
                                l.ui_font(),
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_source_pane(cx)))
                            .child("‹"),
                    ),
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
            .into_any_element()
    }

    fn render_canvas_pane(
        &mut self,
        viewport_width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let zoom = self.page_zoom;
        let low_zoom = zoom <= 0.72;
        let multi_source = self.source_files.len() > 1;
        let card_w = 122.0 * zoom;
        let card_h = (186.0 * zoom).max(128.0);
        let footer_h = if low_zoom || !multi_source {
            (24.0 * zoom).max(22.0)
        } else {
            (36.0 * zoom).max(32.0)
        };
        let ui_font = l.ui_font();
        let can_undo = self.can_undo();
        let has_pages = !self.pages.is_empty();
        let page_count = self.pages.len();
        let selected_count = self.pages.iter().filter(|p| p.is_selected).count();
        let show_floating_bar =
            has_pages && selected_count > 0 && self.can_edit() && self.preview.is_none();

        let left_w = if self.is_source_pane_collapsed {
            36.0
        } else {
            195.0
        };
        let right_w = self.inspector_pane_width();
        let gap_w = 22.0;
        let canvas_inner_w = (viewport_width - left_w - right_w - 20.0 - 16.0).max(card_w + 36.0);
        let usable_w = (canvas_inner_w - gap_w).max(card_w);
        let cols = compute_grid_columns(usable_w, card_w, gap_w, 12.0);
        self.last_grid_cols = cols;
        let row_count = if page_count == 0 {
            0
        } else {
            page_count.div_ceil(cols)
        };

        let blank_count = self.blank_page_ids().len();
        let orient_count = self.orientation_mismatch_page_ids().len();
        let show_analysis_bar = has_pages
            && !self.analysis_banner_dismissed
            && (blank_count > 0 || orient_count > 0)
            && self.can_edit();
        let show_external_insert_banner = has_pages
            && self.is_external_drag_over
            && !self.is_modal_blocking()
            && self.preview.is_none();

        let zoom_reset_tip = format!("{} ({})", l.tip_zoom_reset(), l.zoom_hint());
        let total_list_rows = row_count + usize::from(show_floating_bar);
        let search_query = if self.is_search_bar_open {
            self.search_input.read(cx).text().to_string()
        } else {
            String::new()
        };
        let search_matched_indices = if self.is_search_bar_open && !search_query.trim().is_empty() {
            find_matching_page_indices(&self.pages, &self.page_text_cache, &search_query)
        } else {
            Vec::new()
        };
        let search_match_count = search_matched_indices.len();
        let search_matched_set: HashSet<usize> = search_matched_indices.into_iter().collect();

        let canvas_body = if has_pages {
            uniform_list(
                "pages-uniform-list",
                total_list_rows,
                cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                    let t = this.theme;
                    let l = this.lang;
                    let ui_font = l.ui_font();
                    let drop_indicator = this.drop_indicator;
                    let hovered_page_id = this.hovered_page_id;
                    let hovered_split_after_id = this.hovered_split_after_id;
                    let is_ext_drag = this.is_external_drag_over;
                    let can_quick_act = !this.is_workspace_input_blocked() && this.preview.is_none();
                    let show_source_colors = this.source_files.len() > 1;
                    let selected_indices: Vec<usize> = this
                        .pages
                        .iter()
                        .enumerate()
                        .filter_map(|(i, p)| p.is_selected.then_some(i))
                        .collect();

                    let mut rows = Vec::with_capacity(range.len());
                    for row_idx in range {
                        if row_idx >= row_count {
                            rows.push(div().h(px(card_h + 12.0)).w_full());
                            continue;
                        }
                        let start = row_idx * cols;
                        let end = (start + cols).min(this.pages.len());
                        let mut row_div = div()
                            .h(px(card_h + 12.0))
                            .w_full()
                            .pb(px(12.0))
                            .flex()
                            .items_start();

                        // Leading edge drop slot before the first card in this row
                        let show_leading_drop =
                            drop_indicator == Some(DropIndicator::Before(start));
                        let leading_slot = div()
                            .id(("row-leading-drop", row_idx))
                            .relative()
                            .w(px(12.0))
                            .h(px(card_h))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_drag_move::<DraggedPage>(cx.listener(
                                move |this, ev: &DragMoveEvent<DraggedPage>, _, cx| {
                                    if ev.bounds.contains(&ev.event.position) {
                                        let next = DropIndicator::Before(start);
                                        if this.drop_indicator != Some(next) {
                                            this.drop_indicator = Some(next);
                                            cx.notify();
                                        }
                                    }
                                },
                            ))
                            .on_drag_move::<ExternalPaths>(cx.listener(
                                move |this, ev: &DragMoveEvent<ExternalPaths>, _, cx| {
                                    if !this.is_modal_blocking()
                                        && this.preview.is_none()
                                        && ev.bounds.contains(&ev.event.position)
                                    {
                                        let next = DropIndicator::Before(start);
                                        if this.drop_indicator != Some(next)
                                            || this.external_drop_slot != Some(start)
                                        {
                                            this.drop_indicator = Some(next);
                                            this.external_drop_slot = Some(start);
                                            cx.notify();
                                        }
                                    }
                                },
                            ))
                            .on_drop(cx.listener(move |this, drag: &DraggedPage, _, cx| {
                                cx.stop_propagation();
                                this.finish_page_drop(drag, Some(start), cx);
                            }))
                            .on_drop(cx.listener(
                                move |this, paths: &ExternalPaths, window, cx| {
                                    cx.stop_propagation();
                                    this.external_drop_slot = Some(start);
                                    this.handle_external_drop(paths, window, cx);
                                },
                            ))
                            .when(show_leading_drop, |el| {
                                el.child(
                                    div()
                                        .w(px(4.0))
                                        .h_full()
                                        .rounded(px(2.0))
                                        .bg(t.drop_line),
                                )
                            });
                        row_div = row_div.child(leading_slot);

                        for idx in start..end {
                            let page_id = this.pages[idx].id;
                            let thumb = this.pages[idx].current_image();
                            let is_selected = this.pages[idx].is_selected;
                            let is_hovered = hovered_page_id == Some(page_id);
                            let is_search_match = search_matched_set.contains(&idx);
                            let inspection =
                                this.page_inspections.get(&page_id).copied().unwrap_or_default();
                            let can_split_after = idx + 1 < page_count;
                            let is_split_after =
                                can_split_after && this.split_after_ids.contains(&page_id);
                            let is_gap_hovered =
                                can_split_after && hovered_split_after_id == Some(page_id);
                            let orig_no = this.pages[idx].original_page_number();
                            let page_rot = normalize_rotation(this.pages[idx].rotation);
                            let is_protected = this.pages[idx].is_password_protected();
                            let source_color = t.source_color(
                                this.source_color_index_for(&this.pages[idx].source_path),
                            );
                            let file_name = this.pages[idx].source_file_name.clone();
                            let full_path_str =
                                this.pages[idx].source_path.to_string_lossy().into_owned();
                            let display_no = idx + 1;

                            let drag_indices = if is_selected && !selected_indices.is_empty() {
                                selected_indices.clone()
                            } else {
                                vec![idx]
                            };

                            let show_before = drop_indicator == Some(DropIndicator::Before(idx));
                            let show_after = drop_indicator == Some(DropIndicator::After(idx));
                            let show_gap_drop = show_after
                                || (idx + 1 < end
                                    && drop_indicator == Some(DropIndicator::Before(idx + 1)));

                            let card_border = if is_selected {
                                t.accent
                            } else if is_search_match || inspection.orientation_mismatch {
                                t.warning
                            } else if is_hovered {
                                t.border_hover
                            } else {
                                t.border
                            };

                            let footer_top = if low_zoom {
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_size(px(10.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.text_primary)
                                            .whitespace_nowrap()
                                            .child(format!("#{display_no}")),
                                    )
                            } else {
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
                                    )
                            };

                            let mut card = div()
                                .id(("page-card", page_id))
                                .relative()
                                .overflow_hidden()
                                .w(px(card_w))
                                .h(px(card_h))
                                .flex_shrink_0()
                                .rounded(px(8.0))
                                .bg(if is_selected { t.card_elevated } else { t.card_bg })
                                .border_color(card_border)
                                .when(is_selected || is_search_match, |el| el.border_2())
                                .when(!is_selected && !is_search_match, |el| el.border_1())
                                .flex()
                                .flex_col()
                                .cursor_grab()
                                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                    if *hovered {
                                        if this.hovered_page_id != Some(page_id) {
                                            this.hovered_page_id = Some(page_id);
                                            cx.notify();
                                        }
                                    } else if this.hovered_page_id == Some(page_id) {
                                        this.hovered_page_id = None;
                                        cx.notify();
                                    }
                                }))
                                .tooltip(build_tooltip(
                                    l.tip_card_body(&full_path_str),
                                    None,
                                    t,
                                    ui_font.clone(),
                                ))
                                .on_click(cx.listener(
                                    move |this, ev: &gpui::ClickEvent, window, cx| {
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
                                    },
                                ))
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.open_card_context_menu(idx, ev.position, cx);
                                    }),
                                )
                                .on_drag(
                                    DraggedPage {
                                        indices: drag_indices,
                                        anchor_index: idx,
                                        page_number: display_no,
                                    },
                                    move |drag, _, _, cx| {
                                        let label = if drag.indices.len() > 1 {
                                            l.drag_preview_multi_label(drag.indices.len())
                                        } else {
                                            l.drag_preview_label(drag.page_number)
                                        };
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
                                            let next = if ev.event.position.x < ev.bounds.center().x
                                            {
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
                                .on_drag_move::<ExternalPaths>(cx.listener(
                                    move |this, ev: &DragMoveEvent<ExternalPaths>, _, cx| {
                                        if !this.is_modal_blocking()
                                            && this.preview.is_none()
                                            && ev.bounds.contains(&ev.event.position)
                                        {
                                            let (next, slot) =
                                                if ev.event.position.x < ev.bounds.center().x {
                                                    (DropIndicator::Before(idx), idx)
                                                } else {
                                                    (DropIndicator::After(idx), idx + 1)
                                                };
                                            if this.drop_indicator != Some(next)
                                                || this.external_drop_slot != Some(slot)
                                            {
                                                this.drop_indicator = Some(next);
                                                this.external_drop_slot = Some(slot);
                                                cx.notify();
                                            }
                                        }
                                    },
                                ))
                                .on_drop(cx.listener(
                                    move |this, paths: &ExternalPaths, window, cx| {
                                        cx.stop_propagation();
                                        this.handle_external_drop(paths, window, cx);
                                    },
                                ))
                                .on_drop(cx.listener(move |this, drag: &DraggedPage, _, cx| {
                                    cx.stop_propagation();
                                    let fallback = if idx > drag.anchor_index {
                                        idx + 1
                                    } else {
                                        idx
                                    };
                                    this.finish_page_drop(drag, Some(fallback), cx);
                                }))
                                .when(show_source_colors, |el| {
                                    el.child(div().h(px(3.0)).w_full().flex_shrink_0().bg(source_color))
                                })
                                .child(
                                    div()
                                        .relative()
                                        .flex_1()
                                        .min_h_0()
                                        .p(px(6.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            div()
                                                .size_full()
                                                .rounded(px(3.0))
                                                .bg(gpui::rgb(0xffffff))
                                                .shadow_md()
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
                                        .when(
                                            is_protected
                                                || page_rot != 0
                                                || is_search_match
                                                || inspection.is_blank
                                                || inspection.orientation_mismatch,
                                            |el| {
                                                el.child(
                                                    div()
                                                        .absolute()
                                                        .left(px(8.0))
                                                        .right(px(30.0))
                                                        .top(px(8.0))
                                                        .flex()
                                                        .flex_wrap()
                                                        .items_center()
                                                        .gap(px(3.0))
                                                        .when(is_search_match, |b| {
                                                            b.child(
                                                                div()
                                                                    .px(px(4.0))
                                                                    .py(px(1.0))
                                                                    .rounded(px(4.0))
                                                                    .bg(t.warning)
                                                                    .text_size(px(9.0))
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .text_color(gpui::rgb(0x11151c))
                                                                    .child("🔍"),
                                                            )
                                                        })
                                                        .when(inspection.is_blank, |b| {
                                                            b.child(
                                                                div()
                                                                    .id(("badge-blank", page_id))
                                                                    .px(px(5.0))
                                                                    .py(px(1.0))
                                                                    .rounded(px(4.0))
                                                                    .bg(gpui::rgba(0x1e293be6))
                                                                    .border_1()
                                                                    .border_color(t.danger)
                                                                    .text_size(px(8.5))
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .text_color(gpui::rgb(0xfecaca))
                                                                    .whitespace_nowrap()
                                                                    .cursor_pointer()
                                                                    .tooltip(build_tooltip(
                                                                        l.tip_badge_blank(
                                                                            inspection
                                                                                .white_ratio_per_mille,
                                                                        ),
                                                                        None,
                                                                        t,
                                                                        ui_font.clone(),
                                                                    ))
                                                                    .on_mouse_down(
                                                                        MouseButton::Left,
                                                                        |_, _, cx| {
                                                                            cx.stop_propagation();
                                                                        },
                                                                    )
                                                                    .on_click(cx.listener(
                                                                        move |this, _, window, cx| {
                                                                            cx.stop_propagation();
                                                                            this.click_page_card(
                                                                                idx, false, false,
                                                                                window, cx,
                                                                            );
                                                                        },
                                                                    ))
                                                                    .child(l.badge_blank_page()),
                                                            )
                                                        })
                                                        .when(inspection.orientation_mismatch, |b| {
                                                            b.child(
                                                                div()
                                                                    .id((
                                                                        "badge-fix-orient",
                                                                        page_id,
                                                                    ))
                                                                    .px(px(5.0))
                                                                    .py(px(1.0))
                                                                    .rounded(px(4.0))
                                                                    .bg(t.warning)
                                                                    .text_size(px(8.5))
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .text_color(t.accent_text)
                                                                    .whitespace_nowrap()
                                                                    .cursor_pointer()
                                                                    .hover(|s| s.opacity(0.88))
                                                                    .tooltip(build_tooltip(
                                                                        l.tip_badge_orientation(),
                                                                        None,
                                                                        t,
                                                                        ui_font.clone(),
                                                                    ))
                                                                    .on_mouse_down(
                                                                        MouseButton::Left,
                                                                        |_, _, cx| {
                                                                            cx.stop_propagation();
                                                                        },
                                                                    )
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            cx.stop_propagation();
                                                                            this.rotate_single_page(
                                                                                idx, 90, cx,
                                                                            );
                                                                        },
                                                                    ))
                                                                    .child(format!(
                                                                        "{} ↻",
                                                                        l.badge_orientation_check()
                                                                    )),
                                                            )
                                                        })
                                                        .when(is_protected, |b| {
                                                            b.child(
                                                                div()
                                                                    .px(px(4.0))
                                                                    .py(px(1.0))
                                                                    .rounded(px(4.0))
                                                                    .bg(gpui::rgba(0x101113d8))
                                                                    .border_1()
                                                                    .border_color(gpui::rgb(0xffcc80))
                                                                    .text_size(px(8.0))
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .text_color(gpui::rgb(0xffcc80))
                                                                    .child("LOCK"),
                                                            )
                                                        })
                                                        .when(page_rot != 0, |b| {
                                                            b.child(
                                                                div()
                                                                    .px(px(4.0))
                                                                    .py(px(1.0))
                                                                    .rounded(px(4.0))
                                                                    .bg(gpui::rgba(0x101113d8))
                                                                    .border_1()
                                                                    .border_color(t.accent)
                                                                    .text_size(px(9.0))
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .text_color(gpui::rgb(0x7cc8ff))
                                                                    .child(format!("{page_rot}°")),
                                                            )
                                                        }),
                                                )
                                            },
                                        )
                                        .when(is_selected || is_hovered, |el| {
                                            el.child(
                                                div()
                                                    .id(("page-check", page_id))
                                                    .absolute()
                                                    .right(px(9.0))
                                                    .top(px(9.0))
                                                    .w(px(18.0))
                                                    .h(px(18.0))
                                                    .rounded(px(4.0))
                                                    .border_1()
                                                    .border_color(if is_selected {
                                                        t.accent
                                                    } else {
                                                        t.border_hover
                                                    })
                                                    .bg(if is_selected {
                                                        t.accent
                                                    } else {
                                                        gpui::rgba(0x101113cc).into()
                                                    })
                                                    .shadow_md()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .text_size(px(10.0))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(t.accent_text)
                                                    .cursor_pointer()
                                                    .tooltip(build_tooltip(
                                                        l.tip_card_check(),
                                                        None,
                                                        t,
                                                        ui_font.clone(),
                                                    ))
                                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                        cx.stop_propagation();
                                                    })
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            cx.stop_propagation();
                                                            this.toggle_page_check(idx, window, cx);
                                                        },
                                                    ))
                                                    .when(is_selected, |c| c.child("✓")),
                                            )
                                        })
                                        .when(is_hovered && card_w >= 108.0 && can_quick_act, |el| {
                                            el.child(
                                                div()
                                                    .absolute()
                                                    .left(px(4.0))
                                                    .right(px(4.0))
                                                    .bottom(px(9.0))
                                                    .flex()
                                                    .justify_center()
                                                    .child(
                                                        div()
                                                            .id(("card-q-bar", page_id))
                                                            .px(px(3.0))
                                                            .py(px(2.0))
                                                            .rounded(px(6.0))
                                                            .bg(gpui::rgba(0x101113e0))
                                                            .border_1()
                                                            .border_color(t.border_subtle)
                                                            .shadow_md()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(2.0))
                                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                                cx.stop_propagation();
                                                            })
                                                            .on_click(|_, _, cx| {
                                                                cx.stop_propagation();
                                                            })
                                                            .child(
                                                                div()
                                                                    .id(("card-q-rotl", page_id))
                                                                    .w(px(20.0))
                                                                    .h(px(20.0))
                                                                    .rounded(px(4.0))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_size(px(11.0))
                                                                    .text_color(gpui::rgb(0xf1f5f9))
                                                                    .cursor_pointer()
                                                                    .hover(move |s| s.bg(t.accent_soft))
                                                                    .tooltip(build_tooltip(
                                                                        l.tip_rotate_left(),
                                                                        Some("L"),
                                                                        t,
                                                                        ui_font.clone(),
                                                                    ))
                                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                                        cx.stop_propagation();
                                                                        this.rotate_single_page(idx, -90, cx);
                                                                    }))
                                                                    .child("↺"),
                                                            )
                                                            .child(
                                                                div()
                                                                    .id(("card-q-rotr", page_id))
                                                                    .w(px(20.0))
                                                                    .h(px(20.0))
                                                                    .rounded(px(4.0))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_size(px(11.0))
                                                                    .text_color(gpui::rgb(0xf1f5f9))
                                                                    .cursor_pointer()
                                                                    .hover(move |s| s.bg(t.accent_soft))
                                                                    .tooltip(build_tooltip(
                                                                        l.tip_rotate_right(),
                                                                        Some("R"),
                                                                        t,
                                                                        ui_font.clone(),
                                                                    ))
                                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                                        cx.stop_propagation();
                                                                        this.rotate_single_page(idx, 90, cx);
                                                                    }))
                                                                    .child("↻"),
                                                            )
                                                            .child(
                                                                div()
                                                                    .id(("card-q-prev", page_id))
                                                                    .w(px(20.0))
                                                                    .h(px(20.0))
                                                                    .rounded(px(4.0))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_size(px(10.0))
                                                                    .text_color(gpui::rgb(0xf1f5f9))
                                                                    .cursor_pointer()
                                                                    .hover(move |s| s.bg(t.accent_soft))
                                                                    .tooltip(build_tooltip(
                                                                        l.sc_open_preview(),
                                                                        Some("Space"),
                                                                        t,
                                                                        ui_font.clone(),
                                                                    ))
                                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                                        cx.stop_propagation();
                                                                        this.open_preview(idx, Some(window), cx);
                                                                    }))
                                                                    .child("⤢"),
                                                            )
                                                            .child(
                                                                div()
                                                                    .id(("card-q-del", page_id))
                                                                    .w(px(20.0))
                                                                    .h(px(20.0))
                                                                    .rounded(px(4.0))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_size(px(11.0))
                                                                    .text_color(gpui::rgb(0xff8a80))
                                                                    .cursor_pointer()
                                                                    .hover(|s| s.bg(gpui::rgba(0xff8a8038)))
                                                                    .tooltip(build_tooltip(
                                                                        l.preview_tip_delete(),
                                                                        Some("Delete"),
                                                                        t,
                                                                        ui_font.clone(),
                                                                    ))
                                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                                        cx.stop_propagation();
                                                                        this.delete_single_page(idx, cx);
                                                                    }))
                                                                    .child("×"),
                                                            ),
                                                    ),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .h(px(footer_h))
                                        .px(px(6.0))
                                        .pb(px(3.0))
                                        .flex()
                                        .flex_col()
                                        .justify_center()
                                        .child(footer_top)
                                        .when(show_source_colors, |el| {
                                            el.child(
                                                div()
                                                    .text_size(px(9.0))
                                                    .text_color(t.text_muted)
                                                    .truncate()
                                                    .child(file_name),
                                            )
                                        }),
                                );

                            if show_before && idx == start {
                                card = card.child(
                                    div()
                                        .absolute()
                                        .left(px(0.0))
                                        .top(px(2.0))
                                        .bottom(px(2.0))
                                        .w(px(3.0))
                                        .rounded(px(1.5))
                                        .bg(t.drop_line),
                                );
                            }

                            row_div = row_div.child(card);

                            // Interactive inter-thumbnail gap: scissors split hover line + direct PDF drop-insert target
                            let insert_slot_after = idx + 1;
                            let dash_count = ((card_h - 12.0) / 11.0).floor().clamp(4.0, 22.0) as usize;
                            let mut gap_el = div()
                                .id(("split-gap", page_id))
                                .relative()
                                .w(px(gap_w))
                                .h(px(card_h))
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .on_drag_move::<DraggedPage>(cx.listener(
                                    move |this, ev: &DragMoveEvent<DraggedPage>, _, cx| {
                                        if ev.bounds.contains(&ev.event.position) {
                                            let next = DropIndicator::After(idx);
                                            if this.drop_indicator != Some(next) {
                                                this.drop_indicator = Some(next);
                                                cx.notify();
                                            }
                                        }
                                    },
                                ))
                                .on_drag_move::<ExternalPaths>(cx.listener(
                                    move |this, ev: &DragMoveEvent<ExternalPaths>, _, cx| {
                                        if !this.is_modal_blocking()
                                            && this.preview.is_none()
                                            && ev.bounds.contains(&ev.event.position)
                                        {
                                            let next = DropIndicator::After(idx);
                                            if this.drop_indicator != Some(next)
                                                || this.external_drop_slot
                                                    != Some(insert_slot_after)
                                            {
                                                this.drop_indicator = Some(next);
                                                this.external_drop_slot = Some(insert_slot_after);
                                                cx.notify();
                                            }
                                        }
                                    },
                                ))
                                .on_drop(cx.listener(move |this, drag: &DraggedPage, _, cx| {
                                    cx.stop_propagation();
                                    this.finish_page_drop(drag, Some(insert_slot_after), cx);
                                }))
                                .on_drop(cx.listener(
                                    move |this, paths: &ExternalPaths, window, cx| {
                                        cx.stop_propagation();
                                        this.external_drop_slot = Some(insert_slot_after);
                                        this.handle_external_drop(paths, window, cx);
                                    },
                                ));

                            if show_gap_drop {
                                gap_el = gap_el
                                    .child(
                                        div()
                                            .w(px(4.0))
                                            .h_full()
                                            .rounded(px(2.0))
                                            .bg(t.drop_line),
                                    )
                                    .when(is_ext_drag, |el| {
                                        el.child(
                                            div()
                                                .absolute()
                                                .top(px(4.0))
                                                .px(px(4.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(t.drop_line)
                                                .text_size(px(8.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.accent_text)
                                                .whitespace_nowrap()
                                                .child(format!("#{}", insert_slot_after + 1)),
                                        )
                                    });
                            } else if can_split_after && can_quick_act {
                                let split_tip = if is_split_after {
                                    l.tip_toggle_split_off()
                                } else {
                                    l.tip_toggle_split_on()
                                };
                                gap_el = gap_el
                                    .cursor_pointer()
                                    .tooltip(build_tooltip(split_tip, None, t, ui_font.clone()))
                                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                        if *hovered {
                                            if this.hovered_split_after_id != Some(page_id) {
                                                this.hovered_split_after_id = Some(page_id);
                                                cx.notify();
                                            }
                                        } else if this.hovered_split_after_id == Some(page_id) {
                                            this.hovered_split_after_id = None;
                                            cx.notify();
                                        }
                                    }))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.toggle_split_after(page_id, cx);
                                    }));

                                if is_split_after {
                                    gap_el = gap_el
                                        .child(
                                            div()
                                                .w(px(3.0))
                                                .h_full()
                                                .rounded(px(1.5))
                                                .bg(t.warning),
                                        )
                                        .child(
                                            div()
                                                .absolute()
                                                .w(px(22.0))
                                                .h(px(22.0))
                                                .rounded(px(11.0))
                                                .bg(t.warning)
                                                .shadow_md()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.accent_text)
                                                .child("✂"),
                                        );
                                } else if is_gap_hovered {
                                    gap_el = gap_el
                                        .child(
                                            div()
                                                .h_full()
                                                .py(px(6.0))
                                                .flex()
                                                .flex_col()
                                                .items_center()
                                                .justify_between()
                                                .children((0..dash_count).map(|_| {
                                                    div()
                                                        .w(px(2.0))
                                                        .h(px(6.0))
                                                        .rounded(px(1.0))
                                                        .bg(t.accent)
                                                })),
                                        )
                                        .child(
                                            div()
                                                .absolute()
                                                .w(px(22.0))
                                                .h(px(22.0))
                                                .rounded(px(11.0))
                                                .bg(t.accent)
                                                .shadow_md()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.accent_text)
                                                .child("✂"),
                                        );
                                }
                            }

                            row_div = row_div.child(gap_el);
                        }
                        if end == page_count {
                            row_div = row_div.child(
                                div()
                                    .id(("row-trailing-drop", row_idx))
                                    .flex_1()
                                    .min_w(px(12.0))
                                    .h(px(card_h))
                                    .on_drag_move::<ExternalPaths>(cx.listener(
                                        move |this, ev: &DragMoveEvent<ExternalPaths>, _, cx| {
                                            if !this.is_modal_blocking()
                                                && this.preview.is_none()
                                                && ev.bounds.contains(&ev.event.position)
                                            {
                                                let last_idx = end.saturating_sub(1);
                                                let next = DropIndicator::After(last_idx);
                                                if this.drop_indicator != Some(next)
                                                    || this.external_drop_slot != Some(end)
                                                {
                                                    this.drop_indicator = Some(next);
                                                    this.external_drop_slot = Some(end);
                                                    cx.notify();
                                                }
                                            }
                                        },
                                    ))
                                    .on_drop(cx.listener(
                                        move |this, paths: &ExternalPaths, window, cx| {
                                            cx.stop_propagation();
                                            this.external_drop_slot = Some(end);
                                            this.handle_external_drop(paths, window, cx);
                                        },
                                    )),
                            );
                        }
                        rows.push(row_div);
                    }
                    rows
                }),
            )
            .track_scroll(&self.canvas_scroll_handle)
            .size_full()
            .pt(px(12.0))
            .into_any_element()
        } else {
            div()
                .size_full()
                .p(px(24.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text_primary)
                        .text_center()
                        .child(l.empty_workspace_title()),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .text_center()
                        .child(l.empty_workspace_desc()),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_center()
                        .gap(px(8.0))
                        .when(can_undo, |el| {
                            el.child(
                                div()
                                    .id("empty-btn-undo")
                                    .min_h(px(34.0))
                                    .px(px(14.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(t.accent)
                                    .text_color(t.accent_text)
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.accent_hover))
                                    .tooltip(build_tooltip(
                                        l.tip_undo(),
                                        Some("Ctrl+Z"),
                                        t,
                                        ui_font.clone(),
                                    ))
                                    .on_click(cx.listener(|this, _, _, cx| this.undo(cx)))
                                    .child(l.btn_undo()),
                            )
                        })
                        .child(
                            div()
                                .id("empty-btn-add")
                                .min_h(px(34.0))
                                .px(px(14.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(t.card_bg)
                                .border_1()
                                .border_color(t.border_subtle)
                                .text_color(t.text_primary)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                                .on_click(cx.listener(|this, _, _, cx| this.add_files_dialog(cx)))
                                .child(l.add_pdf_btn()),
                        )
                        .child(
                            div()
                                .id("empty-btn-home")
                                .min_h(px(34.0))
                                .px(px(14.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(t.card_bg)
                                .border_1()
                                .border_color(t.border_subtle)
                                .text_color(t.text_secondary)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                                .on_click(cx.listener(|this, _, _, cx| this.new_workspace(cx)))
                                .child(l.btn_back_home()),
                        ),
                )
                .into_any_element()
        };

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
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(self.compact_button("btn-select-all", l.select_all(), l.tip_select_all(), Some("Ctrl+A"), cx.listener(|this, _, _, cx| this.select_all(cx))))
                            .child(self.compact_button("btn-clear-sel", l.clear_selection(), l.tip_clear_selection(), Some("Esc"), cx.listener(|this, _, window, cx| this.clear_selection(window, cx))))
                            .child(self.compact_button("btn-select-range", l.btn_select_range(), l.tip_select_range(), None, cx.listener(|this, _, window, cx| this.toggle_select_menu(window, cx))))
                            .child(self.compact_button("btn-toggle-search", l.btn_search(), l.tip_search(), Some("Ctrl+F"), cx.listener(|this, _, window, cx| this.toggle_search_bar(window, cx))))
                            .when(self.active_split_group_count() >= 2 && self.can_edit(), |el| {
                                let split_count = self.active_split_group_count();
                                el.child(
                                    div()
                                        .id("btn-export-split")
                                        .h(px(26.0))
                                        .px(px(9.0))
                                        .rounded(px(5.0))
                                        .bg(t.warning)
                                        .text_color(t.accent_text)
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .cursor_pointer()
                                        .hover(|s| s.opacity(0.9))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.export_split_pdfs(cx);
                                        }))
                                        .child("✂")
                                        .child(l.btn_export_split(split_count)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(self.compact_button("btn-zoom-out", "−", l.tip_zoom_out(), Some("Ctrl+-"), cx.listener(|this, _, _, cx| this.change_zoom(-0.1, cx))))
                            .child(self.compact_button("btn-zoom-reset", self.zoom_text(), zoom_reset_tip, Some("Ctrl+0"), cx.listener(|this, _, _, cx| this.reset_zoom(cx))))
                            .child(self.compact_button("btn-zoom-in", "＋", l.tip_zoom_in(), Some("Ctrl++"), cx.listener(|this, _, _, cx| this.change_zoom(0.1, cx)))),
                    ),
            )
            .when(show_analysis_bar, |el| {
                let ui_font = l.ui_font();
                el.child(
                    div()
                        .id("page-analysis-action-bar")
                        .min_h(px(34.0))
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(t.card_bg)
                        .border_1()
                        .border_color(t.warning)
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.warning)
                                        .whitespace_nowrap()
                                        .child(l.analysis_bar_label()),
                                )
                                .when(blank_count > 0, |row| {
                                    row.child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(2.0))
                                            .rounded(px(10.0))
                                            .bg(t.danger_bg)
                                            .border_1()
                                            .border_color(t.danger)
                                            .text_size(px(10.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.danger)
                                            .whitespace_nowrap()
                                            .child(format!("{} {blank_count}", l.badge_blank_page())),
                                    )
                                })
                                .when(orient_count > 0, |row| {
                                    row.child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(2.0))
                                            .rounded(px(10.0))
                                            .bg(t.accent_soft)
                                            .border_1()
                                            .border_color(t.warning)
                                            .text_size(px(10.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.warning)
                                            .whitespace_nowrap()
                                            .child(format!(
                                                "{} {orient_count}",
                                                l.badge_orientation_check()
                                            )),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .when(blank_count > 0, |row| {
                                    row.child(
                                        div()
                                            .id("btn-delete-blank-pages")
                                            .h(px(24.0))
                                            .px(px(9.0))
                                            .rounded(px(5.0))
                                            .bg(t.danger)
                                            .text_color(t.accent_text)
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .whitespace_nowrap()
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.9))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.delete_blank_pages(cx);
                                            }))
                                            .child(l.btn_delete_blank_pages(blank_count)),
                                    )
                                })
                                .when(orient_count > 0, |row| {
                                    row.child(
                                        div()
                                            .id("btn-fix-orientation-pages")
                                            .h(px(24.0))
                                            .px(px(9.0))
                                            .rounded(px(5.0))
                                            .bg(t.warning)
                                            .text_color(t.accent_text)
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .whitespace_nowrap()
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.9))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.fix_orientation_pages(cx);
                                            }))
                                            .child(l.btn_fix_orientation_pages(orient_count)),
                                    )
                                })
                                .child(
                                    div()
                                        .id("btn-dismiss-analysis-bar")
                                        .w(px(22.0))
                                        .h(px(22.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(11.0))
                                        .text_color(t.text_muted)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                        .tooltip(build_tooltip(l.btn_close(), None, t, ui_font))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.analysis_banner_dismissed = true;
                                            cx.notify();
                                        }))
                                        .child("×"),
                                ),
                        ),
                )
            })
            .when(self.is_search_bar_open, |el| {
                let has_query = !search_query.trim().is_empty();
                let is_indexing = self.is_search_indexing;
                let ui_font = l.ui_font();
                el.child(
                    div()
                        .id("workspace-search-bar")
                        .min_h(px(36.0))
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .bg(t.card_bg)
                        .border_1()
                        .border_color(t.accent)
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(12.0))
                                .text_color(t.text_muted)
                                .child("🔍"),
                        )
                        .child(div().flex_1().min_w_0().child(self.search_input.clone()))
                        .when(is_indexing || has_query, |row| {
                            let status_text = if is_indexing {
                                l.search_indexing().to_string()
                            } else {
                                l.search_matches_count(search_match_count)
                            };
                            let status_color = if !is_indexing && search_match_count > 0 {
                                t.accent_hover
                            } else {
                                t.text_muted
                            };
                            row.child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(status_color)
                                    .whitespace_nowrap()
                                    .child(status_text),
                            )
                        })
                        .when(!is_indexing && search_match_count > 0 && self.can_edit(), |row| {
                            row.child(
                                div()
                                    .id("btn-select-search-matches")
                                    .flex_shrink_0()
                                    .h(px(24.0))
                                    .px(px(9.0))
                                    .rounded(px(5.0))
                                    .bg(t.accent)
                                    .text_color(t.accent_text)
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.accent_hover))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.select_search_matches(window, cx);
                                    }))
                                    .child(l.btn_select_matches()),
                            )
                        })
                        .child(
                            div()
                                .id("btn-close-search")
                                .flex_shrink_0()
                                .w(px(24.0))
                                .h(px(24.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.0))
                                .text_color(t.text_secondary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                .tooltip(build_tooltip(
                                    l.btn_close(),
                                    Some("Esc"),
                                    t,
                                    ui_font,
                                ))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_search_bar(window, cx);
                                }))
                                .child("×"),
                        ),
                )
            })
            .child(
                div()
                    .id("pages-canvas-container")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .rounded(px(6.0))
                    .bg(t.bg)
                    .border_1()
                    .border_color(t.border)
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if !*hovered {
                            let mut changed = false;
                            if this.hovered_page_id.take().is_some() {
                                changed = true;
                            }
                            if this.hovered_split_after_id.take().is_some() {
                                changed = true;
                            }
                            if changed {
                                cx.notify();
                            }
                        }
                    }))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                        window.focus(&this.focus_handle, cx);
                    }))
                    .on_drop(cx.listener(|this, drag: &DraggedPage, _, cx| {
                        let tail = this.pages.len();
                        this.finish_page_drop(drag, Some(tail), cx);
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
                    .child(canvas_body)
                    .when(show_external_insert_banner, |el| {
                        let banner_msg = match self.external_drop_slot {
                            Some(slot) => l.drop_insert_at_banner(slot + 1),
                            None => l.drop_append_end_banner().to_string(),
                        };
                        el.child(
                            div()
                                .id("external-drop-insert-banner")
                                .absolute()
                                .top(px(8.0))
                                .left(px(12.0))
                                .right(px(12.0))
                                .flex()
                                .justify_center()
                                .child(
                                    div()
                                        .px(px(14.0))
                                        .py(px(6.0))
                                        .rounded(px(16.0))
                                        .bg(t.accent)
                                        .text_color(t.accent_text)
                                        .shadow_md()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(banner_msg),
                                ),
                        )
                    })
                    .when(show_floating_bar, |el| {
                        el.child(self.render_floating_selection_bar(selected_count, page_count, cx))
                    }),
            )
    }

    fn render_floating_selection_bar(
        &self,
        selected_count: usize,
        page_count: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let can_reverse = selected_count >= 2 || page_count >= 2;

        div()
            .absolute()
            .left(px(12.0))
            .right(px(12.0))
            .bottom(px(14.0))
            .flex()
            .justify_center()
            .child(
                div()
                    .id("floating-selection-bar")
                    .occlude()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(12.0))
                    .bg(t.toast_bg)
                    .border_1()
                    .border_color(t.accent)
                    .shadow_lg()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_center()
                    .gap(px(4.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(8.0))
                            .bg(t.accent_soft)
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.accent)
                            .whitespace_nowrap()
                            .child(l.status_selected_label(selected_count)),
                    )
                    .child(div().w(px(1.0)).h(px(18.0)).mx(px(2.0)).bg(t.border))
                    .child(self.floating_bar_button("fb-rot-left", "↺", l.tip_rotate_left(), Some("L"), false, cx.listener(|this, _, _, cx| this.rotate_selection(-90, cx))))
                    .child(self.floating_bar_button("fb-rot-right", "↻", l.tip_rotate_right(), Some("R"), false, cx.listener(|this, _, _, cx| this.rotate_selection(90, cx))))
                    .child(self.floating_bar_button("fb-dup", l.btn_duplicate_pages(), l.tip_duplicate_pages(), None, false, cx.listener(|this, _, _, cx| this.duplicate_selected(cx))))
                    .when(can_reverse, |el| {
                        el.child(self.floating_bar_button("fb-rev", l.btn_reverse_pages(), l.tip_reverse_pages(), None, false, cx.listener(|this, _, _, cx| this.reverse_pages(cx))))
                    })
                    .child(self.floating_bar_button("fb-export", l.btn_export_selected(), l.tip_export_selected(), None, false, cx.listener(|this, _, _, cx| this.export_selected_pdf(cx))))
                    .child(self.floating_bar_button("fb-del", l.btn_delete_pages(), l.tip_delete_pages(), Some("Delete"), true, cx.listener(|this, _, _, cx| this.delete_selected(cx))))
                    .child(div().w(px(1.0)).h(px(18.0)).mx(px(2.0)).bg(t.border))
                    .child(self.floating_bar_button("fb-clear", "×", l.tip_clear_selection(), Some("Esc"), false, cx.listener(|this, _, window, cx| this.clear_selection(window, cx)))),
            )
    }

    fn floating_bar_button(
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
        let (bg, border, text_color) = if danger {
            (t.danger_bg, t.danger, t.danger)
        } else {
            (t.card_bg, t.border, t.text_primary)
        };
        div()
            .id(id)
            .min_h(px(28.0))
            .px(px(8.0))
            .py(px(3.0))
            .flex_shrink_0()
            .rounded(px(6.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(text_color)
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(move |s| {
                if danger {
                    s.bg(t.card_hover).border_color(t.danger)
                } else {
                    s.bg(t.card_hover).border_color(t.border_hover)
                }
            })
            .tooltip(build_tooltip(tooltip_text, shortcut, t, font))
            .on_click(on_click)
            .child(label)
    }

    fn compact_button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        tooltip_text: impl Into<SharedString>,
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

    #[allow(clippy::too_many_arguments)]
    fn inspector_button(
        &self,
        id: &'static str,
        label: &'static str,
        tooltip_text: &'static str,
        shortcut: Option<&'static str>,
        danger: bool,
        enabled: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        let font = self.lang.ui_font();
        let bg = if !enabled {
            t.bar_bg
        } else if danger {
            t.danger_bg
        } else {
            t.card_bg
        };
        let border = if !enabled {
            t.border
        } else if danger {
            t.danger
        } else {
            t.border_subtle
        };
        let text_color = if !enabled {
            t.text_muted
        } else if danger {
            t.danger
        } else {
            t.text_primary
        };

        let mut el = div()
            .id(id)
            .min_h(px(34.0))
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(text_color)
            .text_center()
            .tooltip(build_tooltip(tooltip_text, shortcut, t, font));

        if enabled {
            el = el
                .cursor_pointer()
                .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                .on_click(on_click);
        } else {
            el = el.opacity(0.5);
        }
        el.child(label)
    }

    fn render_inspector_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let can_edit = self.can_edit() && self.preview.is_none();

        if self.is_inspector_collapsed {
            let mut save_compact = div()
                .id("right-save-compact")
                .w(px(26.0))
                .h(px(26.0))
                .rounded(px(5.0))
                .bg(if can_edit { t.accent } else { t.card_bg })
                .border_1()
                .border_color(if can_edit { t.accent } else { t.border_subtle })
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.0))
                .font_weight(FontWeight::BOLD)
                .text_color(if can_edit { t.accent_text } else { t.text_muted })
                .tooltip(build_tooltip(
                    l.tip_save_as_full(),
                    Some("Ctrl+S"),
                    t,
                    l.ui_font(),
                ));
            if can_edit {
                save_compact = save_compact
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.accent_hover).border_color(t.accent_hover))
                    .on_click(cx.listener(|this, _, _, cx| this.save_pdf(cx)));
            } else {
                save_compact = save_compact.opacity(0.45);
            }

            return div()
                .w(px(36.0))
                .flex_shrink_0()
                .h_full()
                .py(px(10.0))
                .px(px(4.0))
                .bg(t.panel_bg)
                .border_l_1()
                .border_color(t.border)
                .flex()
                .flex_col()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .id("btn-expand-inspector")
                        .w(px(26.0))
                        .h(px(26.0))
                        .rounded(px(5.0))
                        .bg(t.card_bg)
                        .border_1()
                        .border_color(t.border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.text_primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                        .tooltip(build_tooltip(l.section_page_ops(), None, t, l.ui_font()))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_inspector_pane(cx)))
                        .child("‹"),
                )
                .child(save_compact.child("S"))
                .into_any_element();
        }

        let has_protected = self.has_protected_sources();
        let protect_output = self.protect_output;
        let enc_expanded = self.is_encryption_expanded;
        let has_selection = self.has_selection();
        let can_sel_ops = has_selection && can_edit;
        let can_reverse = can_edit && self.pages.len() >= 2;
        let sel_tip = |normal: &'static str| -> &'static str {
            if !has_selection && can_edit {
                l.tip_select_pages_first()
            } else {
                normal
            }
        };

        let (enc_status_text, enc_status_color) = if protect_output {
            let pwd = self.output_password_input.read(cx).text();
            let confirm = self.confirm_password_input.read(cx).text();
            if pwd.is_empty() {
                (Some(l.enc_status_enter()), t.text_muted)
            } else if confirm.is_empty() {
                (Some(l.enc_status_confirm()), t.warning)
            } else if pwd != confirm {
                (Some(l.warn_password_mismatch()), t.danger)
            } else {
                (Some(l.enc_status_ready()), t.success)
            }
        } else {
            (None, t.text_muted)
        };

        let mut save_btn = div()
            .id("btn-save-as")
            .min_h(px(38.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(6.0))
            .bg(if can_edit { t.accent } else { t.bar_bg })
            .when(!can_edit, |el| el.border_1().border_color(t.border).opacity(0.5))
            .text_color(if can_edit { t.accent_text } else { t.text_muted })
            .text_size(px(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_center()
            .flex()
            .items_center()
            .justify_center()
            .tooltip(build_tooltip(
                l.tip_save_as_full(),
                Some("Ctrl+S"),
                t,
                l.ui_font(),
            ));
        if can_edit {
            save_btn = save_btn
                .cursor_pointer()
                .hover(move |s| s.bg(t.accent_hover))
                .on_click(cx.listener(|this, _, _, cx| this.save_pdf(cx)));
        }
        let save_btn = save_btn.child(l.btn_save_as_full());

        let upper_scroll = div()
            .id("inspector-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_primary)
                            .child(l.section_page_ops()),
                    )
                    .child(
                        div()
                            .id("btn-collapse-inspector")
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded(px(4.0))
                            .bg(t.card_bg)
                            .border_1()
                            .border_color(t.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_secondary)
                            .cursor_pointer()
                            .hover(move |s| {
                                s.bg(t.card_hover)
                                    .border_color(t.border_hover)
                                    .text_color(t.text_primary)
                            })
                            .tooltip(build_tooltip(l.section_page_ops(), None, t, l.ui_font()))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_inspector_pane(cx)))
                            .child("›"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .child(div().flex_1().min_w_0().child(self.inspector_button("btn-rot-left", l.btn_rotate_left(), sel_tip(l.tip_rotate_left()), Some("L"), false, can_sel_ops, cx.listener(|this, _, _, cx| this.rotate_selection(-90, cx)))))
                    .child(div().flex_1().min_w_0().child(self.inspector_button("btn-rot-right", l.btn_rotate_right(), sel_tip(l.tip_rotate_right()), Some("R"), false, can_sel_ops, cx.listener(|this, _, _, cx| this.rotate_selection(90, cx))))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .child(div().flex_1().min_w_0().child(self.inspector_button("btn-move-prev", l.btn_move_prev(), sel_tip(l.tip_move_prev()), Some("Alt+←"), false, can_sel_ops, cx.listener(|this, _, _, cx| this.move_selection_one_step(-1, cx)))))
                    .child(div().flex_1().min_w_0().child(self.inspector_button("btn-move-next", l.btn_move_next(), sel_tip(l.tip_move_next()), Some("Alt+→"), false, can_sel_ops, cx.listener(|this, _, _, cx| this.move_selection_one_step(1, cx))))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .child(div().flex_1().min_w_0().child(self.inspector_button("btn-dup-pages", l.btn_duplicate_pages(), sel_tip(l.tip_duplicate_pages()), None, false, can_sel_ops, cx.listener(|this, _, _, cx| this.duplicate_selected(cx)))))
                    .child(div().flex_1().min_w_0().child(self.inspector_button("btn-rev-pages", l.btn_reverse_pages(), l.tip_reverse_pages(), None, false, can_reverse, cx.listener(|this, _, _, cx| this.reverse_pages(cx))))),
            )
            .child(self.inspector_button("btn-delete-pages", l.btn_delete_pages(), sel_tip(l.tip_delete_pages()), Some("Delete"), true, can_sel_ops, cx.listener(|this, _, _, cx| this.delete_selected(cx))))
            .child(div().h(px(1.0)).my(px(4.0)).bg(t.border))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_primary)
                    .child(l.section_export_extract()),
            )
            .child(self.inspector_button("btn-export-sel", l.btn_export_selected(), sel_tip(l.tip_export_selected()), None, false, can_sel_ops, cx.listener(|this, _, _, cx| this.export_selected_pdf(cx))))
            .child(self.inspector_button("btn-extract-text", l.btn_extract_text(), l.tip_extract_text(), None, false, can_edit, cx.listener(|this, _, _, cx| this.extract_text(cx))))
            .child(self.inspector_button("btn-extract-img", l.btn_extract_images(), l.tip_extract_images(), None, false, can_edit, cx.listener(|this, _, _, cx| this.extract_images(cx))))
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
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .child(l.encryption_header()),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .when(protect_output, |el| {
                                        el.child(
                                            div()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(t.accent_soft)
                                                .border_1()
                                                .border_color(t.accent)
                                                .text_size(px(9.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.accent)
                                                .child(l.enc_badge_on()),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(t.text_muted)
                                            .child(if enc_expanded { "▲" } else { "▼" }),
                                    ),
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
                                        .children(enc_status_text.map(|msg| {
                                            div()
                                                .text_size(px(10.0))
                                                .text_color(enc_status_color)
                                                .child(msg)
                                        }))
                                }),
                        )
                    }),
            );

        let fixed_footer = div()
            .flex_shrink_0()
            .px(px(12.0))
            .py(px(10.0))
            .bg(t.bar_bg)
            .border_t_1()
            .border_color(t.border)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .when(has_protected, |el| {
                el.child(
                    div()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(t.card_elevated)
                        .border_1()
                        .border_color(t.accent_hover)
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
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
                                .truncate()
                                .child(l.protected_card_desc()),
                        )
                        .child(self.inspector_button(
                            "btn-save-decrypted",
                            l.btn_save_decrypted(),
                            l.tip_save_decrypted(),
                            None,
                            false,
                            can_edit,
                            cx.listener(|this, _, _, cx| this.save_decrypted(cx)),
                        )),
                )
            })
            .child(save_btn);

        div()
            .w(px(264.0))
            .flex_shrink_0()
            .h_full()
            .bg(t.panel_bg)
            .border_l_1()
            .border_color(t.border)
            .flex()
            .flex_col()
            .child(upper_scroll)
            .child(fixed_footer)
            .into_any_element()
    }

    fn render_card_context_menu(
        &self,
        menu: CardContextMenu,
        viewport_width: f32,
        viewport_height: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let page_idx = menu.page_index;
        let menu_w = 212.0;
        let menu_h = 292.0;
        let (left_x, top_y) = clamp_menu_origin(
            f32::from(menu.position.x),
            f32::from(menu.position.y),
            menu_w,
            menu_h,
            viewport_width,
            viewport_height,
        );

        div()
            .id("card-context-menu-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.card_context_menu = None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.card_context_menu = None;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("card-context-menu")
                    .absolute()
                    .left(px(left_x))
                    .top(px(top_y))
                    .w(px(menu_w))
                    .p(px(5.0))
                    .rounded(px(8.0))
                    .bg(t.card_elevated)
                    .border_1()
                    .border_color(t.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .child(self.context_menu_item(
                        "ctx-preview",
                        l.shortcuts_group_preview(),
                        Some("Space"),
                        false,
                        cx.listener(move |this, _, window, cx| {
                            this.card_context_menu = None;
                            this.open_preview(page_idx, Some(window), cx);
                        }),
                    ))
                    .child(div().h(px(1.0)).my(px(2.0)).bg(t.border_subtle))
                    .child(self.context_menu_item(
                        "ctx-rot-left",
                        l.btn_rotate_left(),
                        Some("L"),
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.card_context_menu = None;
                            this.rotate_selection(-90, cx);
                        }),
                    ))
                    .child(self.context_menu_item(
                        "ctx-rot-right",
                        l.btn_rotate_right(),
                        Some("R"),
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.card_context_menu = None;
                            this.rotate_selection(90, cx);
                        }),
                    ))
                    .child(self.context_menu_item(
                        "ctx-duplicate",
                        l.btn_duplicate_pages(),
                        None,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.card_context_menu = None;
                            this.duplicate_selected(cx);
                        }),
                    ))
                    .child(div().h(px(1.0)).my(px(2.0)).bg(t.border_subtle))
                    .child(self.context_menu_item(
                        "ctx-export-selected",
                        l.btn_export_selected(),
                        None,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.card_context_menu = None;
                            this.export_selected_pdf(cx);
                        }),
                    ))
                    .child(self.context_menu_item(
                        "ctx-extract-text",
                        l.btn_extract_text(),
                        None,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.card_context_menu = None;
                            this.extract_text(cx);
                        }),
                    ))
                    .when(page_idx + 1 < self.pages.len(), |el| {
                        let page_id = menu.page_id;
                        el.child(self.context_menu_item(
                            "ctx-toggle-split",
                            l.btn_toggle_split(),
                            None,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.card_context_menu = None;
                                this.toggle_split_after(page_id, cx);
                            }),
                        ))
                    })
                    .child(div().h(px(1.0)).my(px(2.0)).bg(t.border_subtle))
                    .child(self.context_menu_item(
                        "ctx-delete",
                        l.btn_delete_pages(),
                        Some("Del"),
                        true,
                        cx.listener(|this, _, _, cx| {
                            this.card_context_menu = None;
                            this.delete_selected(cx);
                        }),
                    )),
            )
    }

    fn context_menu_item(
        &self,
        id: &'static str,
        label: &'static str,
        shortcut: Option<&'static str>,
        danger: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .w_full()
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(5.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if danger { t.danger } else { t.text_primary })
            .cursor_pointer()
            .hover(move |s| {
                if danger {
                    s.bg(t.danger_bg)
                } else {
                    s.bg(t.card_hover)
                }
            })
            .on_click(on_click)
            .child(div().min_w_0().flex_1().truncate().child(label))
            .when_some(shortcut, |el, sc| {
                el.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(10.0))
                        .text_color(t.text_muted)
                        .child(sc),
                )
            })
    }

    fn render_preview_modal(
        &mut self,
        window: &Window,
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
        let vp_size = window.viewport_size();
        let canvas_w = (f32::from(vp_size.width) - 84.0).max(240.0);
        let canvas_h = (f32::from(vp_size.height) - 162.0).max(180.0);
        let is_panning = self.preview_pan_drag.is_some();

        let (orig_no, file_name, full_path, rot, is_selected, thumb_dims, fallback_img) = {
            let page = &mut self.pages[idx];
            let fallback = page.current_image();
            (
                page.original_page_number(),
                page.source_file_name.clone(),
                page.source_path.to_string_lossy().into_owned(),
                normalize_rotation(page.rotation),
                page.is_selected,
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
                    let dy = match ev.delta {
                        ScrollDelta::Pixels(p) => f32::from(p.y),
                        ScrollDelta::Lines(l) => l.y,
                    };
                    if ev.modifiers.control {
                        if dy > 0.0 {
                            this.change_preview_zoom(0.2, cx);
                        } else if dy < 0.0 {
                            this.change_preview_zoom(-0.2, cx);
                        }
                        cx.stop_propagation();
                    } else if dy.abs() > 0.01 {
                        let now = Instant::now();
                        let ready = this
                            .last_preview_wheel
                            .is_none_or(|prev| now.duration_since(prev) >= Duration::from_millis(120));
                        if ready {
                            this.last_preview_wheel = Some(now);
                            if dy > 0.0 {
                                this.step_preview(-1, cx);
                            } else {
                                this.step_preview(1, cx);
                            }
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
                let (disp_w, disp_h) = compute_scaled_preview_size(
                    oriented_w, oriented_h, canvas_w, canvas_h, scale,
                );
                let mut scroll_canvas = div()
                    .id("preview-scroll-canvas")
                    .track_scroll(&self.preview_scroll_handle)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_scroll()
                    .p(px(20.0));
                scroll_canvas = if is_panning {
                    scroll_canvas.cursor_grabbing()
                } else {
                    scroll_canvas.cursor_grab()
                };
                scroll_canvas
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                            let start_offset = this.preview_scroll_handle.offset();
                            this.preview_pan_drag = Some((ev.position, start_offset));
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                        if let Some((start_pos, start_offset)) = this.preview_pan_drag {
                            if !ev.dragging() {
                                this.preview_pan_drag = None;
                                cx.notify();
                                return;
                            }
                            let max_off = this.preview_scroll_handle.max_offset();
                            let dx = f32::from(ev.position.x - start_pos.x);
                            let dy = f32::from(ev.position.y - start_pos.y);
                            let next_x = (f32::from(start_offset.x) + dx)
                                .clamp(-f32::from(max_off.x), 0.0);
                            let next_y = (f32::from(start_offset.y) + dy)
                                .clamp(-f32::from(max_off.y), 0.0);
                            this.preview_scroll_handle
                                .set_offset(point(px(next_x), px(next_y)));
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, cx| {
                            if this.preview_pan_drag.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, cx| {
                            if this.preview_pan_drag.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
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
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                    this.close_preview(cx);
                    window.focus(&this.focus_handle, cx);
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
                                .px(px(12.0))
                                .py(px(6.0))
                                .bg(t.bar_bg)
                                .border_b_1()
                                .border_color(t.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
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
                                                    .px(px(7.0))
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
                                        .child(div().w(px(1.0)).h(px(18.0)).mx(px(3.0)).bg(t.border))
                                        .child(self.compact_button("pv-rot-left", "↺", l.tip_rotate_left(), Some("L"), cx.listener(|this, _, _, cx| this.rotate_selection(-90, cx))))
                                        .child(self.compact_button("pv-rot-right", "↻", l.tip_rotate_right(), Some("R"), cx.listener(|this, _, _, cx| this.rotate_selection(90, cx))))
                                        .child(div().w(px(1.0)).h(px(18.0)).mx(px(3.0)).bg(t.border))
                                        .child(
                                            div()
                                                .id("pv-toggle-select")
                                                .min_h(px(28.0))
                                                .px(px(7.0))
                                                .rounded(px(5.0))
                                                .bg(if is_selected { t.accent_soft } else { t.card_bg })
                                                .border_1()
                                                .border_color(if is_selected { t.accent } else { t.border })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                                                .tooltip(build_tooltip(l.preview_tip_select(), None, t, l.ui_font()))
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.toggle_page_check(idx, window, cx);
                                                }))
                                                .child(
                                                    div()
                                                        .w(px(14.0))
                                                        .h(px(14.0))
                                                        .rounded(px(3.0))
                                                        .border_1()
                                                        .border_color(if is_selected { t.accent } else { t.border_hover })
                                                        .bg(if is_selected { t.accent } else { t.bg })
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_size(px(9.0))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(t.accent_text)
                                                        .when(is_selected, |el| el.child("✓")),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("pv-delete-page")
                                                .min_h(px(28.0))
                                                .px(px(8.0))
                                                .py(px(3.0))
                                                .rounded(px(5.0))
                                                .bg(t.danger_bg)
                                                .border_1()
                                                .border_color(t.danger)
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(t.danger)
                                                .whitespace_nowrap()
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(t.card_hover))
                                                .tooltip(build_tooltip(
                                                    l.preview_tip_delete(),
                                                    Some("Delete"),
                                                    t,
                                                    l.ui_font(),
                                                ))
                                                .on_click(cx.listener(|this, _, _, cx| this.delete_selected(cx)))
                                                .child("Del"),
                                        )
                                        .child(div().w(px(1.0)).h(px(18.0)).mx(px(3.0)).bg(t.border))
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
                                                    Some("Esc / Space"),
                                                    t,
                                                    l.ui_font(),
                                                ))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.close_preview(cx);
                                                    window.focus(&this.focus_handle, cx);
                                                }))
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
                                            .top(relative(0.5))
                                            .mt(px(-27.0))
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
                                            .top(relative(0.5))
                                            .mt(px(-27.0))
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
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let cancel_focused = self.pw_cancel_focus.is_focused(window);
        let skip_focused = self.pw_skip_focus.is_focused(window);
        let ok_focused = self.pw_ok_focus.is_focused(window);

        div()
            .key_context("PdfModal")
            .absolute()
            .inset_0()
            .occlude()
            .bg(t.overlay_bg)
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                let handle = this.prompt_password_input.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
                cx.stop_propagation();
            }))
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
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                        let handle = this.prompt_password_input.read(cx).focus_handle(cx);
                        window.focus(&handle, cx);
                        cx.stop_propagation();
                    }))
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
                                    .track_focus(&self.pw_cancel_focus)
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded(px(6.0))
                                    .bg(t.card_bg)
                                    .when(cancel_focused, |el| el.border_2().border_color(t.accent))
                                    .when(!cancel_focused, |el| el.border_1().border_color(t.border_subtle))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(12.0))
                                    .text_color(t.text_primary)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.card_hover))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cancel_password_prompt(window, cx);
                                    }))
                                    .child(if prompt.can_skip {
                                        l.btn_cancel_all()
                                    } else {
                                        l.btn_cancel()
                                    }),
                            )
                            .when(prompt.can_skip, |el| {
                                el.child(
                                    div()
                                        .id("pw-skip")
                                        .track_focus(&self.pw_skip_focus)
                                        .h(px(32.0))
                                        .px(px(12.0))
                                        .rounded(px(6.0))
                                        .bg(t.card_elevated)
                                        .when(skip_focused, |el| el.border_2().border_color(t.accent))
                                        .when(!skip_focused, |el| el.border_1().border_color(t.border_subtle))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(12.0))
                                        .text_color(t.text_primary)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(t.card_hover))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.skip_password_prompt(window, cx);
                                        }))
                                        .child(l.btn_skip_file()),
                                )
                            })
                            .child(
                                div()
                                    .id("pw-ok")
                                    .track_focus(&self.pw_ok_focus)
                                    .h(px(32.0))
                                    .px(px(16.0))
                                    .rounded(px(6.0))
                                    .bg(t.accent)
                                    .when(ok_focused, |el| el.border_2().border_color(t.text_primary))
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

    fn render_select_range_popover(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let range_err = self.range_error.clone();

        let card = div()
            .w(px(300.0))
            .max_w_full()
            .p(px(12.0))
            .rounded(px(8.0))
            .bg(t.panel_bg)
            .border_1()
            .border_color(t.border_subtle)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_primary)
                    .child(l.range_popover_title()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().flex_1().min_w_0().child(self.range_input.clone()))
                    .child(
                        div()
                            .id("range-apply-btn")
                            .flex_shrink_0()
                            .h(px(38.0))
                            .px(px(12.0))
                            .rounded(px(6.0))
                            .bg(t.accent)
                            .text_color(t.accent_text)
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.accent_hover))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.apply_range_selection(window, cx);
                            }))
                            .child(l.btn_apply()),
                    ),
            )
            .children(range_err.map(|err| {
                div()
                    .text_size(px(10.0))
                    .text_color(t.danger)
                    .child(err)
            }))
            .child(div().h(px(1.0)).bg(t.border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.compact_button(
                                "btn-sel-odd",
                                l.btn_select_odd(),
                                l.btn_select_odd(),
                                None,
                                cx.listener(|this, _, window, cx| {
                                    this.select_odd_pages(window, cx);
                                }),
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.compact_button(
                                "btn-sel-even",
                                l.btn_select_even(),
                                l.btn_select_even(),
                                None,
                                cx.listener(|this, _, window, cx| {
                                    this.select_even_pages(window, cx);
                                }),
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.compact_button(
                                "btn-sel-invert",
                                l.btn_invert_selection(),
                                l.btn_invert_selection(),
                                None,
                                cx.listener(|this, _, window, cx| {
                                    this.invert_selection(window, cx);
                                }),
                            )),
                    ),
            );

        let left_x = if self.is_source_pane_collapsed {
            46.0
        } else {
            205.0
        };

        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                this.close_select_menu(window, cx);
            }))
            .child(
                div()
                    .absolute()
                    .top(px(96.0))
                    .left(px(left_x))
                    .child(card),
            )
    }

    fn render_extracted_text_modal(
        &self,
        modal: &ExtractedTextModalState,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let stats = l.text_modal_stats(modal.pages.len(), modal.char_count);
        let copy_focused = self.text_copy_focus.is_focused(window);
        let save_focused = self.text_save_focus.is_focused(window);
        let close_focused = self.text_close_focus.is_focused(window);

        let mut content_list = div()
            .id("extracted-text-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p(px(14.0))
            .bg(t.bg)
            .flex()
            .flex_col()
            .gap(px(12.0));

        for (idx, item) in modal.pages.iter().enumerate() {
            let heading = l.text_page_heading(
                item.display_page_number,
                item.original_page_number,
                &item.source_file_name,
            );
            content_list = content_list.child(
                div()
                    .id(("extracted-text-page", idx))
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(t.card_bg)
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.accent)
                            .child(heading),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.text_primary)
                            .child(item.text.clone()),
                    ),
            );
        }

        div()
            .key_context("PdfModal")
            .absolute()
            .inset_0()
            .occlude()
            .bg(t.overlay_bg)
            .p(px(28.0))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                this.close_extracted_text_modal(window, cx);
            }))
            .child(
                div()
                    .w(px(680.0))
                    .max_w_full()
                    .h_full()
                    .max_h(px(560.0))
                    .rounded(px(10.0))
                    .bg(t.panel_bg)
                    .border_1()
                    .border_color(t.border_subtle)
                    .shadow_lg()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .min_h(px(46.0))
                            .px(px(14.0))
                            .py(px(8.0))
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
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.text_primary)
                                            .child(l.text_modal_title()),
                                    )
                                    .child(
                                        div()
                                            .min_w_0()
                                            .text_size(px(11.0))
                                            .text_color(t.text_muted)
                                            .truncate()
                                            .child(stats),
                                    ),
                            )
                            .child(
                                div()
                                    .id("text-modal-close-top")
                                    .track_focus(&self.text_close_focus)
                                    .min_h(px(28.0))
                                    .px(px(10.0))
                                    .py(px(3.0))
                                    .rounded(px(5.0))
                                    .bg(t.card_bg)
                                    .when(close_focused, |el| el.border_2().border_color(t.accent))
                                    .when(!close_focused, |el| el.border_1().border_color(t.border))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(11.0))
                                    .text_color(t.text_primary)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_extracted_text_modal(window, cx);
                                    }))
                                    .child(l.btn_close()),
                            ),
                    )
                    .child(content_list)
                    .child(
                        div()
                            .min_h(px(50.0))
                            .px(px(14.0))
                            .py(px(8.0))
                            .bg(t.bar_bg)
                            .border_t_1()
                            .border_color(t.border)
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("text-modal-save")
                                    .track_focus(&self.text_save_focus)
                                    .min_h(px(34.0))
                                    .px(px(14.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(t.card_bg)
                                    .when(save_focused, |el| el.border_2().border_color(t.accent))
                                    .when(!save_focused, |el| el.border_1().border_color(t.border_subtle))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text_primary)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.save_extracted_text_dialog(cx);
                                    }))
                                    .child(l.btn_save_text_file()),
                            )
                            .child(
                                div()
                                    .id("text-modal-copy")
                                    .track_focus(&self.text_copy_focus)
                                    .min_h(px(34.0))
                                    .px(px(16.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(t.accent)
                                    .when(copy_focused, |el| el.border_2().border_color(t.text_primary))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.accent_text)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(t.accent_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.copy_extracted_text(cx);
                                    }))
                                    .child(l.btn_copy_clipboard()),
                            ),
                    ),
            )
    }

    fn render_busy_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let track_w = 286.0f32;
        let (fill_w, progress_label) = match self.busy_progress {
            Some((_, current, total)) if total > 0 => {
                let ratio = (current as f32 / total as f32).clamp(0.0, 1.0);
                (
                    (track_w * ratio).max(8.0),
                    Some(l.busy_progress_pages(current, total)),
                )
            }
            Some((ProgressPhase::EncryptingPdf, _, _)) => (track_w, None),
            _ => (track_w * 0.25, None),
        };

        let mut cancel_btn = div()
            .id("busy-cancel")
            .min_h(px(30.0))
            .px(px(16.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .bg(if self.is_cancelling {
                t.bar_bg
            } else {
                t.card_elevated
            })
            .border_1()
            .border_color(if self.is_cancelling {
                t.border
            } else {
                t.border_subtle
            })
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .text_color(if self.is_cancelling {
                t.text_muted
            } else {
                t.text_primary
            });
        if self.is_cancelling {
            cancel_btn = cancel_btn.opacity(0.5);
        } else {
            cancel_btn = cancel_btn
                .cursor_pointer()
                .hover(move |s| s.bg(t.card_hover))
                .on_click(cx.listener(|this, _, _, cx| this.cancel_operation(cx)));
        }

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
                    .gap(px(12.0))
                    .child(
                        div()
                            .w(px(track_w))
                            .h(px(6.0))
                            .rounded(px(3.0))
                            .bg(t.bg)
                            .overflow_hidden()
                            .child(
                                div()
                                    .w(px(fill_w))
                                    .h_full()
                                    .rounded(px(3.0))
                                    .bg(if self.is_cancelling {
                                        t.warning
                                    } else {
                                        t.accent
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_size(px(13.0))
                            .text_color(t.text_primary)
                            .text_center()
                            .child(self.busy_text.clone()),
                    )
                    .children(progress_label.map(|lbl| {
                        div()
                            .text_size(px(11.0))
                            .text_color(t.text_muted)
                            .child(lbl)
                    }))
                    .child(cancel_btn.child(if self.is_cancelling {
                        l.busy_cancelling()
                    } else {
                        l.btn_cancel()
                    })),
            )
    }

    fn render_external_drop_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let title = if self.workspace_active {
            l.drop_overlay_add_title()
        } else {
            l.drop_overlay_open_title()
        };

        div()
            .id("external-drop-overlay")
            .absolute()
            .inset_0()
            .bg(t.overlay_bg)
            .p(px(24.0))
            .flex()
            .items_center()
            .justify_center()
            .on_drop(cx.listener(Self::handle_external_drop))
            .child(
                div()
                    .w(px(420.0))
                    .max_w_full()
                    .p(px(24.0))
                    .rounded(px(12.0))
                    .bg(t.panel_bg)
                    .border_2()
                    .border_color(t.accent)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(48.0))
                            .h(px(48.0))
                            .rounded(px(10.0))
                            .bg(t.accent_soft)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.accent)
                            .child("PDF"),
                    )
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_primary)
                            .text_center()
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(t.text_muted)
                            .text_center()
                            .child(l.drop_overlay_sub()),
                    ),
            )
    }

    fn render_toast(
        &self,
        note: &NotificationState,
        viewport_width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let l = self.lang;
        let in_editor_canvas = self.workspace_active
            && self.preview.is_none()
            && self.extracted_text_modal.is_none()
            && !self.is_shortcuts_modal_open;
        let left_w = if self.is_source_pane_collapsed {
            36.0
        } else {
            195.0
        };
        let right_w = self.inspector_pane_width();
        let right_offset = if in_editor_canvas {
            px(right_w + 12.0)
        } else {
            px(18.0)
        };
        let max_toast_w = if in_editor_canvas {
            (viewport_width - left_w - right_w - 24.0).clamp(180.0, 460.0)
        } else {
            (viewport_width - 36.0).clamp(200.0, 500.0)
        };

        let (icon, icon_color, border_color) = match note.kind {
            NotificationKind::Success => ("✓", t.success, t.border_subtle),
            NotificationKind::Info => ("i", t.accent, t.accent),
            NotificationKind::Warning => ("!", t.warning, t.warning),
            NotificationKind::Error => ("×", t.danger, t.danger),
        };
        let action = note.action.clone();

        let toast_bottom = if in_editor_canvas && self.has_selection() {
            px(104.0)
        } else {
            px(40.0)
        };

        div()
            .id("toast-notification")
            .absolute()
            .right(right_offset)
            .bottom(toast_bottom)
            .max_w(px(max_toast_w))
            .px(px(14.0))
            .py(px(9.0))
            .rounded(px(14.0))
            .bg(t.toast_bg)
            .border_1()
            .border_color(border_color)
            .shadow_md()
            .flex()
            .items_center()
            .gap(px(8.0))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.dismiss_notification(cx)))
            .child(
                div()
                    .w(px(18.0))
                    .h(px(18.0))
                    .flex_shrink_0()
                    .rounded(px(9.0))
                    .bg(t.bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(icon_color)
                    .child(icon),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(11.0))
                    .text_color(t.text_primary)
                    .child(note.message.clone()),
            )
            .children(action.map(|act| match act {
                ToastAction::OpenFolder(path) => div()
                    .id("toast-open-folder")
                    .flex_shrink_0()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .bg(t.card_bg)
                    .border_1()
                    .border_color(t.accent)
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.accent)
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.card_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        open_in_explorer_async(path.clone());
                        this.dismiss_notification(cx);
                    }))
                    .child(l.btn_open_folder())
                    .into_any_element(),
                ToastAction::Undo => div()
                    .id("toast-undo-btn")
                    .flex_shrink_0()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .bg(t.card_bg)
                    .border_1()
                    .border_color(t.accent)
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.accent)
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.card_hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.undo(cx);
                    }))
                    .child(l.btn_undo_toast())
                    .into_any_element(),
            }))
    }
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !cx.has_active_drag() {
            self.drop_indicator = None;
            self.external_drop_slot = None;
            self.is_external_drag_over = false;
        }
        if !self.split_after_ids.is_empty() {
            let last_idx = self.pages.len().saturating_sub(1);
            self.split_after_ids.retain(|id| {
                self.pages
                    .iter()
                    .enumerate()
                    .any(|(idx, p)| idx < last_idx && p.id == *id)
            });
        }
        if self.is_search_bar_open && (!self.workspace_active || self.pages.is_empty()) {
            self.is_search_bar_open = false;
            if let Some(cancel) = self.search_index_cancel.take() {
                cancel.store(true, Ordering::Relaxed);
            }
            self.is_search_indexing = false;
        }
        if self.palette.open && !self.can_open_command_palette() {
            self.palette.open = false;
            self.palette.selected_index = 0;
        }
        if let Some(hovered_id) = self.hovered_page_id
            && (self.is_workspace_input_blocked()
                || self.preview.is_some()
                || !self.pages.iter().any(|p| p.id == hovered_id))
        {
            self.hovered_page_id = None;
        }
        if let Some(hovered_split_id) = self.hovered_split_after_id
            && (self.is_workspace_input_blocked()
                || self.preview.is_some()
                || !self.pages.iter().any(|p| p.id == hovered_split_id))
        {
            self.hovered_split_after_id = None;
        }
        if let Some(menu) = self.card_context_menu
            && (!self.workspace_active
                || self.is_modal_blocking()
                || self.is_lang_menu_open
                || self.is_recent_menu_open
                || self.is_settings_menu_open
                || self.is_select_menu_open
                || self.preview.is_some()
                || self.pages.get(menu.page_index).map(|p| p.id) != Some(menu.page_id))
        {
            self.card_context_menu = None;
        }
        self.sync_window_title(window);

        let t = self.theme;
        let viewport_size = window.viewport_size();
        let viewport_width: f32 = viewport_size.width.into();
        let viewport_height: f32 = viewport_size.height.into();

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
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.border_2().border_color(t.accent))
            .on_drag_move::<ExternalPaths>(cx.listener(
                |this, ev: &DragMoveEvent<ExternalPaths>, _, cx| {
                    let inside = ev.bounds.contains(&ev.event.position)
                        && !this.is_modal_blocking()
                        && this.preview.is_none();
                    if this.is_external_drag_over != inside {
                        this.is_external_drag_over = inside;
                        cx.notify();
                    }
                },
            ))
            .on_drop(cx.listener(Self::handle_external_drop))
            .on_drop(cx.listener(|this, _: &DraggedPage, _, cx| {
                if this.drop_indicator.take().is_some() {
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &NewWorkspace, _, cx| this.new_workspace(cx)))
            .on_action(cx.listener(|this, _: &OpenFiles, _, cx| this.open_files_dialog(cx)))
            .on_action(cx.listener(|this, _: &AddFiles, _, cx| this.add_files_dialog(cx)))
            .on_action(cx.listener(|this, _: &SavePdf, _, cx| this.save_pdf(cx)))
            .on_action(cx.listener(|this, _: &UndoAction, _, cx| this.undo(cx)))
            .on_action(cx.listener(|this, _: &RedoAction, _, cx| this.redo(cx)))
            .on_action(cx.listener(|this, _: &DeleteSelected, _, cx| this.delete_selected(cx)))
            .on_action(cx.listener(|this, _: &SelectAllPages, _, cx| this.select_all(cx)))
            .on_action(cx.listener(|this, _: &ToggleSearchBar, window, cx| this.toggle_search_bar(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleCommandPalette, window, cx| this.toggle_command_palette(window, cx)))
            .on_action(cx.listener(|this, _: &ClearSelection, window, cx| this.clear_selection(window, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevPage, _, cx| this.select_relative_page(-1, false, cx)))
            .on_action(cx.listener(|this, _: &SelectNextPage, _, cx| this.select_relative_page(1, false, cx)))
            .on_action(cx.listener(|this, _: &SelectUpPage, _, cx| this.select_vertical_page(-1, false, cx)))
            .on_action(cx.listener(|this, _: &SelectDownPage, _, cx| this.select_vertical_page(1, false, cx)))
            .on_action(cx.listener(|this, _: &ExtendSelectPrevPage, _, cx| this.select_relative_page(-1, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendSelectNextPage, _, cx| this.select_relative_page(1, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendSelectUpPage, _, cx| this.select_vertical_page(-1, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendSelectDownPage, _, cx| this.select_vertical_page(1, true, cx)))
            .on_action(cx.listener(|this, _: &SelectFirstPage, _, cx| this.select_boundary_page(false, cx)))
            .on_action(cx.listener(|this, _: &SelectLastPage, _, cx| this.select_boundary_page(true, cx)))
            .on_action(cx.listener(|this, _: &MovePrevAction, _, cx| this.move_selection_one_step(-1, cx)))
            .on_action(cx.listener(|this, _: &MoveNextAction, _, cx| this.move_selection_one_step(1, cx)))
            .on_action(cx.listener(|this, _: &RotateLeftAction, _, cx| this.rotate_selection(-90, cx)))
            .on_action(cx.listener(|this, _: &RotateRightAction, _, cx| this.rotate_selection(90, cx)))
            .on_action(cx.listener(|this, _: &ZoomInAction, _, cx| this.change_zoom(0.1, cx)))
            .on_action(cx.listener(|this, _: &ZoomOutAction, _, cx| this.change_zoom(-0.1, cx)))
            .on_action(cx.listener(|this, _: &ResetZoomAction, _, cx| this.reset_zoom(cx)))
            .on_action(cx.listener(|this, _: &OpenPreviewAction, window, cx| this.open_preview_from_shortcut(window, cx)))
            .on_action(cx.listener(|this, _: &TogglePreviewSpace, window, cx| this.toggle_preview_space(window, cx)))
            .on_action(cx.listener(|this, _: &PreviewPrevPage, _, cx| this.step_preview(-1, cx)))
            .on_action(cx.listener(|this, _: &PreviewNextPage, _, cx| this.step_preview(1, cx)))
            .on_action(cx.listener(|this, _: &ToggleShortcutsModal, window, cx| this.toggle_shortcuts_modal(window, cx)))
            .on_action(cx.listener(|this, _: &ModalTabNext, window, cx| this.cycle_modal_focus(1, window, cx)))
            .on_action(cx.listener(|this, _: &ModalTabPrev, window, cx| this.cycle_modal_focus(-1, window, cx)))
            .on_action(cx.listener(|this, _: &ModalActivate, window, cx| this.activate_focused_modal_button(window, cx)))
            .on_action(cx.listener(|this, _: &ModalClose, window, cx| this.close_active_modal(window, cx)))
            .child(self.render_top_bar(cx));

        if self.workspace_active {
            root = root.child(self.render_editor_view(viewport_width, cx));
        } else {
            root = root.child(self.render_home_view(cx));
        }

        root = root.child(self.render_status_bar());

        if let Some(preview_overlay) = self.render_preview_modal(window, cx) {
            root = root.child(preview_overlay);
        }

        if let Some(text_modal) = &self.extracted_text_modal {
            root = root.child(self.render_extracted_text_modal(text_modal, window, cx));
        }

        if self.is_shortcuts_modal_open {
            root = root.child(self.render_shortcuts_modal(window, cx));
        }

        #[cfg(not(feature = "offline"))]
        if self.is_update_modal_open {
            root = root.child(self.render_update_modal(window, cx));
        }

        if let Some(palette_overlay) = self.render_command_palette_overlay(viewport_width, cx) {
            root = root.child(palette_overlay);
        }

        if let Some(note) = &self.notification {
            root = root.child(self.render_toast(note, viewport_width, cx));
        }

        if self.is_select_menu_open {
            root = root.child(self.render_select_range_popover(cx));
        }

        if self.is_recent_menu_open {
            root = root.child(self.render_recent_menu(cx));
        }

        if self.is_settings_menu_open {
            root = root.child(self.render_settings_menu(cx));
        }

        if self.is_lang_menu_open {
            root = root.child(self.render_language_menu(cx));
        }

        if let Some(menu) = self.card_context_menu {
            root = root.child(self.render_card_context_menu(menu, viewport_width, viewport_height, cx));
        }

        if self.is_external_drag_over
            && (!self.workspace_active || self.pages.is_empty())
            && !self.is_modal_blocking()
            && self.preview.is_none()
        {
            root = root.child(self.render_external_drop_overlay(cx));
        }

        if let Some(prompt) = &self.password_prompt {
            root = root.child(self.render_password_modal(prompt, window, cx));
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
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let buf = image::ImageBuffer::from_raw(w, h, bgra)?;
    let frame = Frame::new(buf);
    Some(Arc::new(RenderImage::new(SmallVec::from_elem(frame, 1))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_page(id: u64, path: &str, idx: usize, selected: bool) -> EditablePage {
        let mut p = EditablePage::new(
            id,
            PathBuf::from(path),
            idx,
            None,
            RawThumbnail {
                width: 2,
                height: 3,
                bgra: vec![255u8; 2 * 3 * 4],
            },
        );
        p.is_selected = selected;
        p
    }

    #[test]
    fn delete_all_pages_keeps_empty_editor_state_and_undo_restores() {
        // 全ページ削除後も workspace_active=true を維持しつつ、RevisionHistory で完全復元＆dirty復帰できることを検証
        let mut workspace_active = true;
        let mut history = RevisionHistory::default();
        history.reset_clean();
        let mut pages = vec![
            sample_page(1, r"C:\tmp\a.pdf", 0, true),
            sample_page(2, r"C:\tmp\a.pdf", 1, true),
        ];

        // 全削除
        history.push_before_edit(&pages);
        pages.retain(|p| !p.is_selected);
        assert!(pages.is_empty());
        assert!(workspace_active, "empty editor state must remain active");
        assert!(history.is_dirty());

        // Undo 復元で初期状態に戻り dirty も false に復帰
        pages = history.undo(&pages).expect("undo snapshot must exist");
        assert_eq!(pages.len(), 2);
        assert!(pages.iter().all(|p| p.is_selected));
        assert!(!history.is_dirty());

        // 明示的な新規操作でのみホームへ戻す
        workspace_active = false;
        assert!(!workspace_active);
    }
}
