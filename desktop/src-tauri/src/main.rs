// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! TMO Studio for the desktop.
//!
//! The window shows the same pages as the website (`viewer/`), from disk,
//! so it works offline and nothing leaves the computer. This program does
//! four small things the browser cannot:
//!
//! - it is what `.tmo` files open with, and hands those files to the page;
//! - it saves files through the system's save dialog;
//! - it opens web and mail links in the user's own browser;
//! - it keeps one window: opening a second file uses the first one.
//!
//! The page can read only files the user chose (opened with the app or
//! picked in a dialog), never other paths, and runs no code from them.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

/// The most a `.tmo` file may weigh for the page to read it.
const MAX_FILE: u64 = 1 << 30;

#[derive(Default)]
struct Opened {
    /// Files waiting for the page to ask for them.
    pending: Mutex<Vec<String>>,
    /// Every file the user opened; the only ones the page may read.
    allowed: Mutex<HashSet<String>>,
}

fn is_tmo(path: &str) -> bool {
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
fn read_file(path: String, state: State<Opened>) -> Result<Response, String> {
    let allowed = state.allowed.lock().map_err(|e| e.to_string())?;
    if !allowed.contains(&path) {
        return Err("this file was not opened by the user".into());
    }
    let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
    if size > MAX_FILE {
        return Err("the file is too big".into());
    }
    std::fs::read(&path).map(Response::new).map_err(|e| e.to_string())
}

/// Saves the bytes the page sends through the system's save dialog.
/// The suggested name comes in the `x-file-name` header, percent-encoded.
/// Returns false when the user cancelled.
#[tauri::command]
async fn save_file(app: AppHandle, request: Request<'_>) -> Result<bool, String> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("no data".into());
    };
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
    let Some(target) = app.dialog().file().set_file_name(&name).blocking_save_file() else {
        return Ok(false);
    };
    let path = target.into_path().map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Opens a web or mail link in the user's own browser or mail program.
/// Nothing else is opened.
#[tauri::command]
fn open_link(app: AppHandle, url: String) -> Result<(), String> {
    let lower = url.to_ascii_lowercase();
    if !["https://", "http://", "mailto:"].iter().any(|s| lower.starts_with(s)) {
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
            if let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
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

fn main() {
    let app = tauri::Builder::default()
        .manage(Opened::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            remember(app, args.into_iter().skip(1).collect());
        }))
        .setup(|app| {
            remember(app.handle(), std::env::args().skip(1).collect());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            take_pending,
            read_file,
            save_file,
            open_link
        ])
        .build(tauri::generate_context!())
        .expect("TMO Studio could not start");

    app.run(|_app, _event| {
        // macOS hands over the files double-clicked in Finder as an event.
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = _event {
            let paths = urls
                .iter()
                .filter_map(|u| u.to_file_path().ok())
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            remember(_app, paths);
        }
    });
}
