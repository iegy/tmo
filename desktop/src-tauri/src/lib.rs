// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! TMO Studio for the desktop and Android.
//!
//! The window shows the same pages as the website (`viewer/`), from disk,
//! so it works offline and nothing leaves the device. This program does
//! four small things the browser cannot:
//!
//! - it is what `.tmo` files open with, and hands those files to the page;
//! - it saves files through the system's save dialog, and again into a
//!   file saved that way, without asking, as a word processor does;
//! - it opens web and mail links in the user's own browser;
//! - on the desktop, it keeps one window: opening a second file uses the
//!   first one.
//!
//! The page can read only files the user chose (opened with the app or
//! picked in a dialog), never other paths, and runs no code from them. It
//! can write only files the user picked in the save dialog, and knows them
//! by a number, not by their path.
//!
//! On Android, files come as `content://` links rather than paths; they are
//! read and written through the file system plugin, which asks Android for
//! them.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_opener::OpenerExt;

/// The most a `.tmo` file may weigh for the page to read it.
const MAX_FILE: u64 = 1 << 30;

#[derive(Default)]
struct Opened {
    /// Files waiting for the page to ask for them.
    pending: Mutex<Vec<String>>,
    /// Every file the user opened; the only ones the page may read.
    allowed: Mutex<HashSet<String>>,
    /// Files the user picked in the save dialog since the app started, by
    /// the number the page knows them by: the only ones it may write.
    saved: Mutex<HashMap<u32, FilePath>>,
}

fn is_tmo(path: &str) -> bool {
    // Android names the file only by a content:// link, which often does
    // not end with its name; the page checks what it reads anyway.
    if cfg!(target_os = "android") && path.starts_with("content://") {
        return true;
    }
    path.to_ascii_lowercase().ends_with(".tmo") && Path::new(path).is_file()
}

/// Remembers files the system asked us to open and tells the page.
fn remember(app: &AppHandle, paths: Vec<String>) {
    let paths: Vec<String> = paths.into_iter().filter(|p| is_tmo(p)).collect();
    if paths.is_empty() {
        return;
    }
    let state = app.state::<Opened>();
    if let (Ok(mut allowed), Ok(mut pending)) = (state.allowed.lock(), state.pending.lock()) {
        allowed.extend(paths.iter().cloned());
        pending.extend(paths);
    }
    let _ = app.emit("tmo-open", ());
    #[cfg(desktop)]
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Files the system asked us to open, once.
#[tauri::command]
fn take_pending(state: State<Opened>) -> Vec<String> {
    state
        .pending
        .lock()
        .map(|mut p| std::mem::take(&mut *p))
        .unwrap_or_default()
}

/// The bytes of a file the user opened.
#[tauri::command]
fn read_file(app: AppHandle, path: String, state: State<Opened>) -> Result<Response, String> {
    let allowed = state.allowed.lock().map_err(|e| e.to_string())?;
    if !allowed.contains(&path) {
        return Err("this file was not opened by the user".into());
    }
    #[cfg(target_os = "android")]
    let file = {
        use tauri_plugin_fs::{FilePath, FsExt, OpenOptions};
        let target = if path.starts_with("content://") {
            FilePath::Url(path.parse().map_err(|_| "bad link".to_string())?)
        } else {
            FilePath::Path(path.clone().into())
        };
        let mut options = OpenOptions::new();
        options.read(true);
        app.fs().open(target, options).map_err(|e| e.to_string())?
    };
    #[cfg(not(target_os = "android"))]
    let file = {
        let _ = app;
        std::fs::File::open(&path).map_err(|e| e.to_string())?
    };
    let mut bytes = Vec::new();
    // One byte more than allowed tells a file that is too big.
    std::io::Read::read_to_end(&mut std::io::Read::take(file, MAX_FILE + 1), &mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("the file is too big".into());
    }
    Ok(Response::new(bytes))
}

/// The bytes the page sends: raw, or (from Android's web view) a list of
/// numbers.
fn body(request: &Request<'_>) -> Result<Vec<u8>, String> {
    match request.body() {
        InvokeBody::Raw(bytes) => Ok(bytes.clone()),
        InvokeBody::Json(list) => list
            .as_array()
            .and_then(|list| {
                list.iter()
                    .map(|n| n.as_u64().and_then(|n| u8::try_from(n).ok()))
                    .collect::<Option<Vec<u8>>>()
            })
            .ok_or_else(|| "no data".to_string()),
    }
}

/// Writes `bytes` over the file at `target`.
fn write_to(app: &AppHandle, target: FilePath, bytes: &[u8]) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        use std::io::Write;
        use tauri_plugin_fs::{FsExt, OpenOptions};
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        let mut file = app.fs().open(target, options).map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        let path = target.into_path().map_err(|e| e.to_string())?;
        std::fs::write(path, bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Saves the bytes the page sends through the system's save dialog.
/// The suggested name comes in the `x-file-name` header, percent-encoded.
/// Returns the number to save into the same file again with
/// [`save_again`], or nothing when the user cancelled.
#[tauri::command]
async fn save_file(
    app: AppHandle,
    request: Request<'_>,
    state: State<'_, Opened>,
) -> Result<Option<u32>, String> {
    let bytes = body(&request)?;
    let name = request
        .headers()
        .get("x-file-name")
        .and_then(|v| v.to_str().ok())
        .map(percent_decode)
        .unwrap_or_default();
    // Only the file name: the dialog decides the folder.
    let name = Path::new(&name)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "document.tmo".into());
    let dialog = app.dialog().file().set_file_name(&name);
    // Android's save dialog picks the kind of file by its media type.
    #[cfg(target_os = "android")]
    let dialog = if name.to_ascii_lowercase().ends_with(".pdf") {
        dialog.add_filter("PDF", &["application/pdf"])
    } else {
        dialog.add_filter("TMO", &["application/octet-stream"])
    };
    let Some(target) = dialog.blocking_save_file() else {
        return Ok(None);
    };
    write_to(&app, target.clone(), &bytes)?;
    let mut saved = state.saved.lock().map_err(|e| e.to_string())?;
    let number = saved.len() as u32 + 1;
    saved.insert(number, target);
    Ok(Some(number))
}

/// Saves the bytes the page sends into a file saved through the dialog
/// before, by its number (the `x-file` header).
#[tauri::command]
async fn save_again(
    app: AppHandle,
    request: Request<'_>,
    state: State<'_, Opened>,
) -> Result<(), String> {
    let bytes = body(&request)?;
    let number: u32 = request
        .headers()
        .get("x-file")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .ok_or("no file")?;
    let target = state
        .saved
        .lock()
        .map_err(|e| e.to_string())?
        .get(&number)
        .cloned()
        .ok_or("this file was not saved by the user")?;
    write_to(&app, target, &bytes)
}

/// Opens a web or mail link in the user's own browser or mail program.
/// Nothing else is opened.
#[tauri::command]
fn open_link(app: AppHandle, url: String) -> Result<(), String> {
    let lower = url.to_ascii_lowercase();
    if !["https://", "http://", "mailto:"]
        .iter()
        .any(|s| lower.starts_with(s))
    {
        return Err("only web and mail links are opened".into());
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if let Some(v) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Starts the app: from `main.rs` on the desktop, and by Android itself.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .manage(Opened::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init());
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
        remember(app, args.into_iter().skip(1).collect());
    }));
    #[cfg(target_os = "android")]
    let builder = builder.plugin(tauri_plugin_fs::init());
    let app = builder
        .setup(|app| {
            remember(app.handle(), std::env::args().skip(1).collect());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            take_pending,
            read_file,
            save_file,
            save_again,
            open_link
        ])
        .build(tauri::generate_context!())
        .expect("TMO Studio could not start");

    app.run(|_app, _event| match _event {
        // macOS hands over the files double-clicked in Finder as an event,
        // and Android the files opened with the app, as content:// links.
        #[cfg(any(target_os = "macos", target_os = "android"))]
        tauri::RunEvent::Opened { urls } => {
            let paths = urls
                .iter()
                .filter_map(|u| match u.scheme() {
                    "file" => u
                        .to_file_path()
                        .ok()
                        .map(|p| p.to_string_lossy().into_owned()),
                    "content" if cfg!(target_os = "android") => Some(u.to_string()),
                    _ => None,
                })
                .collect();
            remember(_app, paths);
        }
        // On Android, going back out of the app closes its window. The app
        // stays in memory, as Android apps do, rather than ending its own
        // process (which can bring down the phone's graphics driver with
        // it), and shows its window again when it is opened next.
        #[cfg(target_os = "android")]
        tauri::RunEvent::ExitRequested {
            code: None, api, ..
        } => api.prevent_exit(),
        #[cfg(target_os = "android")]
        tauri::RunEvent::ActivityRequested { activity_id, .. } => {
            let config = _app.config().app.windows.iter().find(|w| w.label == "main");
            if let Some(config) = config {
                let window = tauri::WebviewWindowBuilder::from_config(_app, config)
                    .map(|b| b.activity_id(activity_id).build());
                if let Err(e) | Ok(Err(e)) = window {
                    eprintln!("TMO Studio could not open its window again: {e}");
                }
            }
        }
        _ => {}
    });
}
