#![cfg_attr(not(test), windows_subsystem = "windows")]

mod i18n;
mod model;
mod page_range;
mod pdf;
mod recent;
mod safe_io;
mod ui;
mod win32;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;

use crate::i18n::Language;
use crate::recent::RecentFilesStore;
use crate::ui::main_view::{MainView, register_workspace_key_bindings};
use crate::ui::text_input;
use crate::win32::{confirm_dialog_async, extract_hwnd};

fn collect_startup_pdfs() -> Vec<PathBuf> {
    std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
                && p.exists()
        })
        .collect()
}

fn main() {
    let startup_paths = collect_startup_pdfs();
    let initial_lang = RecentFilesStore::default_location().load_language();
    let dirty_flag = Arc::new(AtomicBool::new(false));
    let close_prompt_open = Arc::new(AtomicBool::new(false));
    let lang_code = Arc::new(AtomicU8::new(initial_lang.to_u8()));

    application().run(move |cx: &mut App| {
        text_input::register_key_bindings(cx);
        register_workspace_key_bindings(cx);

        let bounds = Bounds::centered(None, size(px(1080.0), px(680.0)), cx);
        let paths = startup_paths.clone();
        let dirty_for_view = Arc::clone(&dirty_flag);
        let dirty_for_close = Arc::clone(&dirty_flag);
        let prompt_open_for_close = Arc::clone(&close_prompt_open);
        let lang_for_view = Arc::clone(&lang_code);
        let lang_for_close = Arc::clone(&lang_code);

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(820.0), px(540.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some(initial_lang.app_title().into()),
                    ..Default::default()
                }),
                is_resizable: true,
                is_minimizable: true,
                ..Default::default()
            },
            move |window, cx| {
                window.on_window_should_close(cx, move |window, cx| {
                    if !dirty_for_close.load(Ordering::SeqCst) {
                        return true;
                    }
                    if prompt_open_for_close.swap(true, Ordering::SeqCst) {
                        return false;
                    }
                    let lang = Language::from_u8(lang_for_close.load(Ordering::SeqCst));
                    let hwnd = extract_hwnd(window);
                    let rx = confirm_dialog_async(hwnd, lang.app_title(), lang.dlg_confirm_exit());
                    let dirty_flag = Arc::clone(&dirty_for_close);
                    let prompt_open = Arc::clone(&prompt_open_for_close);
                    window
                        .spawn(cx, async move |cx| {
                            let confirmed = rx.recv().await.unwrap_or(false);
                            prompt_open.store(false, Ordering::SeqCst);
                            if confirmed {
                                dirty_flag.store(false, Ordering::SeqCst);
                                let _ = cx.update(|window, _| {
                                    window.remove_window();
                                });
                            }
                        })
                        .detach();
                    false
                });
                cx.new(|cx| {
                    MainView::new(window, cx, paths, dirty_for_view, initial_lang, lang_for_view)
                })
            },
        )
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}
