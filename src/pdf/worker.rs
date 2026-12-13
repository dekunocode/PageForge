use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use async_channel::{Receiver, Sender};

use crate::model::{PageSpec, RawThumbnail};
use crate::pdf::document::{self, ThumbnailLoadOutcome};
use crate::pdf::error::WorkerError;
use crate::pdf::runtime::init_pdfium;

#[derive(Debug)]
pub enum WorkerCommand {
    LoadThumbnails {
        job_id: u64,
        paths: Vec<PathBuf>,
        replace: bool,
        cancel: Arc<AtomicBool>,
        password_rx: Receiver<Option<String>>,
    },
    SavePages {
        job_id: u64,
        pages: Vec<PageSpec>,
        output_path: PathBuf,
        output_password: Option<String>,
        is_decrypted_save: bool,
        is_export_selected: bool,
        cancel: Arc<AtomicBool>,
    },
    ExtractText {
        job_id: u64,
        pages: Vec<PageSpec>,
        output_path: PathBuf,
        cancel: Arc<AtomicBool>,
    },
    ExtractImages {
        job_id: u64,
        pages: Vec<PageSpec>,
        output_dir: PathBuf,
        cancel: Arc<AtomicBool>,
    },
    RenderPreview {
        preview_id: u64,
        page_id: u64,
        spec: PageSpec,
        max_dim: i32,
        cancel: Arc<AtomicBool>,
    },
}

#[derive(Debug)]
pub struct LoadedFileResult {
    pub path: PathBuf,
    pub password: Option<String>,
    pub thumbnails: Vec<RawThumbnail>,
}

#[derive(Debug)]
pub enum WorkerEvent {
    BusyLoadingFile {
        job_id: u64,
        file_name: String,
    },
    RequestPassword {
        job_id: u64,
        file_name: String,
        is_retry: bool,
    },
    LoadedFiles {
        job_id: u64,
        replace: bool,
        files: Vec<LoadedFileResult>,
    },
    SavedPdf {
        job_id: u64,
        output_path: PathBuf,
        is_decrypted_save: bool,
        is_export_selected: bool,
    },
    ExtractedText {
        job_id: u64,
    },
    ExtractedImages {
        job_id: u64,
        count: usize,
    },
    Cancelled {
        job_id: u64,
    },
    Error {
        job_id: u64,
        error: WorkerError,
    },
    RenderedPreview {
        preview_id: u64,
        page_id: u64,
        thumbnail: RawThumbnail,
    },
    PreviewError {
        preview_id: u64,
        error: WorkerError,
    },
}

pub struct PdfWorker {
    cmd_tx: Sender<WorkerCommand>,
    pub event_rx: Receiver<WorkerEvent>,
}

impl PdfWorker {
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = async_channel::unbounded::<WorkerCommand>();
        let (event_tx, event_rx) = async_channel::unbounded::<WorkerEvent>();

        thread::Builder::new()
            .name("pdf-worker".into())
            .spawn(move || {
                let mut pdfium_opt = None;

                while let Ok(cmd) = cmd_rx.recv_blocking() {
                    if pdfium_opt.is_none() {
                        match init_pdfium() {
                            Ok(p) => pdfium_opt = Some(p),
                            Err(error) => {
                                match cmd {
                                    WorkerCommand::RenderPreview { preview_id, .. } => {
                                        let _ = event_tx.send_blocking(WorkerEvent::PreviewError {
                                            preview_id,
                                            error,
                                        });
                                    }
                                    _ => {
                                        let job_id = command_job_id(&cmd);
                                        let _ = event_tx.send_blocking(WorkerEvent::Error {
                                            job_id,
                                            error,
                                        });
                                    }
                                }
                                continue;
                            }
                        }
                    }

                    let pdfium = pdfium_opt.as_ref().unwrap();
                    handle_command(pdfium, cmd, &event_tx);
                }
            })
            .expect("failed to spawn pdf-worker");

        Self { cmd_tx, event_rx }
    }

    pub fn send(&self, cmd: WorkerCommand) {
        let _ = self.cmd_tx.send_blocking(cmd);
    }
}

fn command_job_id(cmd: &WorkerCommand) -> u64 {
    match cmd {
        WorkerCommand::LoadThumbnails { job_id, .. }
        | WorkerCommand::SavePages { job_id, .. }
        | WorkerCommand::ExtractText { job_id, .. }
        | WorkerCommand::ExtractImages { job_id, .. } => *job_id,
        WorkerCommand::RenderPreview { preview_id, .. } => *preview_id,
    }
}

fn handle_command(
    pdfium: &pdfium_render::prelude::Pdfium,
    cmd: WorkerCommand,
    event_tx: &Sender<WorkerEvent>,
) {
    match cmd {
        WorkerCommand::LoadThumbnails {
            job_id,
            paths,
            replace,
            cancel,
            password_rx,
        } => {
            let mut results = Vec::new();
            for path in paths {
                if cancel.load(Ordering::Relaxed) {
                    let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                    return;
                }

                let file_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("PDF")
                    .to_string();
                let _ = event_tx.send_blocking(WorkerEvent::BusyLoadingFile {
                    job_id,
                    file_name: file_name.clone(),
                });

                let mut password: Option<String> = None;
                let mut is_retry = false;

                loop {
                    if cancel.load(Ordering::Relaxed) {
                        let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                        return;
                    }

                    match document::load_thumbnails(
                        pdfium,
                        &path,
                        password.as_deref(),
                        &cancel,
                    ) {
                        Ok(ThumbnailLoadOutcome::Success(thumbnails)) => {
                            results.push(LoadedFileResult {
                                path,
                                password,
                                thumbnails,
                            });
                            break;
                        }
                        Ok(ThumbnailLoadOutcome::PasswordRequired) => {
                            let _ = event_tx.send_blocking(WorkerEvent::RequestPassword {
                                job_id,
                                file_name: file_name.clone(),
                                is_retry,
                            });
                            match password_rx.recv_blocking() {
                                Ok(Some(entered)) => {
                                    password = Some(entered);
                                    is_retry = true;
                                }
                                Ok(None) | Err(_) => {
                                    let _ = event_tx
                                        .send_blocking(WorkerEvent::Cancelled { job_id });
                                    return;
                                }
                            }
                        }
                        Err(error) => {
                            if cancel.load(Ordering::Relaxed) || matches!(error, WorkerError::Cancelled) {
                                let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                            } else {
                                let _ = event_tx.send_blocking(WorkerEvent::Error {
                                    job_id,
                                    error,
                                });
                            }
                            return;
                        }
                    }
                }
            }

            let _ = event_tx.send_blocking(WorkerEvent::LoadedFiles {
                job_id,
                replace,
                files: results,
            });
        }
        WorkerCommand::SavePages {
            job_id,
            pages,
            output_path,
            output_password,
            is_decrypted_save,
            is_export_selected,
            cancel,
        } => {
            match document::save_pages(
                pdfium,
                &pages,
                &output_path,
                output_password.as_deref(),
                &cancel,
            ) {
                Ok(()) => {
                    let _ = event_tx.send_blocking(WorkerEvent::SavedPdf {
                        job_id,
                        output_path,
                        is_decrypted_save,
                        is_export_selected,
                    });
                }
                Err(error) => {
                    if cancel.load(Ordering::Relaxed) || matches!(error, WorkerError::Cancelled) {
                        let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                    } else {
                        let _ = event_tx.send_blocking(WorkerEvent::Error { job_id, error });
                    }
                }
            }
        }
        WorkerCommand::ExtractText {
            job_id,
            pages,
            output_path,
            cancel,
        } => match document::extract_text(pdfium, &pages, &output_path, &cancel) {
            Ok(()) => {
                let _ = event_tx.send_blocking(WorkerEvent::ExtractedText { job_id });
            }
            Err(error) => {
                if cancel.load(Ordering::Relaxed) || matches!(error, WorkerError::Cancelled) {
                    let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                } else {
                    let _ = event_tx.send_blocking(WorkerEvent::Error { job_id, error });
                }
            }
        },
        WorkerCommand::ExtractImages {
            job_id,
            pages,
            output_dir,
            cancel,
        } => match document::extract_images(pdfium, &pages, &output_dir, &cancel) {
            Ok(count) => {
                let _ = event_tx.send_blocking(WorkerEvent::ExtractedImages { job_id, count });
            }
            Err(error) => {
                if cancel.load(Ordering::Relaxed) || matches!(error, WorkerError::Cancelled) {
                    let _ = event_tx.send_blocking(WorkerEvent::Cancelled { job_id });
                } else {
                    let _ = event_tx.send_blocking(WorkerEvent::Error { job_id, error });
                }
            }
        },
        WorkerCommand::RenderPreview {
            preview_id,
            page_id,
            spec,
            max_dim,
            cancel,
        } => match document::render_page_preview(pdfium, &spec, max_dim, &cancel) {
            Ok(thumbnail) => {
                let _ = event_tx.send_blocking(WorkerEvent::RenderedPreview {
                    preview_id,
                    page_id,
                    thumbnail,
                });
            }
            Err(error) => {
                if !cancel.load(Ordering::Relaxed) && !matches!(error, WorkerError::Cancelled) {
                    let _ = event_tx.send_blocking(WorkerEvent::PreviewError {
                        preview_id,
                        error,
                    });
                }
            }
        },
    }
}
