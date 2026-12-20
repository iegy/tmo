// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! TMO Studio for the desktop. The app itself is in `lib.rs`, shared with
//! the Android build.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    tmo_studio::run();
}
