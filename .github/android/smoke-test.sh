#!/usr/bin/env bash
# Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
# SPDX-License-Identifier: Apache-2.0
#
# Installs TMO Studio on a running Android emulator, starts it, opens a
# document with it the way a file manager would, and fails if the app
# crashed. Screenshots and the log go to android-test/.
#
#   .github/android/smoke-test.sh TMO-Studio.apk examples/report-ar.tmo
set -u
apk="$1"
doc="$2"
app=net.iegy.tmo
out=android-test
mkdir -p "$out"
failed=0

shot() { adb exec-out screencap -p > "$out/$1.png"; }
running() {
  for _ in 1 2 3; do adb shell pidof "$app" >/dev/null && return 0; sleep 2; done
  return 1
}
# Android's view of the screen; it can need a moment while the page moves.
dump() {
  for _ in 1 2 3 4 5; do
    adb shell uiautomator dump /sdcard/ui.xml >/dev/null 2>&1 && adb pull -q /sdcard/ui.xml "$1" >/dev/null && return 0
    sleep 2
  done
  return 1
}
# What is on screen, as Android's accessibility sees it: each piece of text
# with its place, for the log.
layout() {
  dump "$out/$1.xml" || return 0
  grep -o 'text="[^"]\+"[^>]*bounds="[^"]*"' "$out/$1.xml" | sed 's/ resource-id.*bounds=/ /' | head -40
}
# Taps the first thing on screen whose text or label has $1 in it.
tap() {
  dump "$out/tap.xml" || true
  b=$(grep -oE "(text|content-desc)=\"[^\"]*$1[^\"]*\"[^>]*bounds=\"[^\"]*\"" "$out/tap.xml" | head -1 | sed 's/.*bounds="\[\([0-9]*\),\([0-9]*\)\]\[\([0-9]*\),\([0-9]*\)\]"/\1 \2 \3 \4/')
  if [ -z "$b" ]; then
    echo "::warning::nothing on screen says $1"
    ls -l "$out/tap.xml" 2>&1
    grep -o "[^<]*$1[^>]*" "$out/tap.xml" 2>&1 | head -3
    return 1
  fi
  set -- $b
  adb shell input tap $(( ($1 + $3) / 2 )) $(( ($2 + $4) / 2 ))
}

adb shell dumpsys package com.google.android.webview | grep -m1 versionName || true

adb install -r "$apk" || exit 1
adb logcat -c

# 1. Start it from the launcher.
adb shell monkey -p "$app" -c android.intent.category.LAUNCHER 1
sleep 25
shot 1-start
running || { echo "::error::the app is not running after start"; failed=1; }

# 2. Open a document, as a file manager does: a view intent for the file.
adb push "$doc" /data/local/tmp/document.tmo
adb shell chmod 644 /data/local/tmp/document.tmo
adb shell am start -W -a android.intent.action.VIEW \
  -d file:///data/local/tmp/document.tmo -t application/x-tmo -n "$app/.MainActivity"
sleep 15
shot 2-opened
layout 2-opened
running || { echo "::error::the app is not running after opening a document"; failed=1; }

# 3. The back button, then start again: the app must come back whole.
adb shell input keyevent KEYCODE_BACK
sleep 3
adb shell monkey -p "$app" -c android.intent.category.LAUNCHER 1
sleep 10
shot 3-again
running || { echo "::error::the app is not running after going back and starting again"; failed=1; }

# 4. Open the example from the app's own button.
tap "المثال" && sleep 10
shot 4-example
layout 4-example

# 5. Save it as PDF through Android's save screen, into Downloads.
adb shell rm -f /sdcard/Download/*.pdf
tap "تنزيل PDF" && sleep 15
shot 5-save-screen
tap "SAVE" || tap "Save"
sleep 8
shot 6-saved
if adb shell ls /sdcard/Download/ | grep -q '\.pdf$'; then
  f=$(adb shell ls /sdcard/Download/ | grep '\.pdf$' | head -1 | tr -d '\r')
  adb shell ls -l "/sdcard/Download/$f"
  [ "$(adb shell head -c 5 "/sdcard/Download/$f")" = "%PDF-" ] || { echo "::error::the saved file is not a PDF"; failed=1; }
else
  echo "::error::saving as PDF wrote no file to Downloads"
  layout 6-saved
  failed=1
fi

adb logcat -d > "$out/logcat.txt"
# What the pages wrote to their console, and anything that went wrong.
grep -E "Tauri/Console|chromium|RustStdoutStderr|AndroidRuntime" "$out/logcat.txt" > "$out/console.txt" || true
# The app's own lines, without the emulator's graphics chatter.
grep -E "Tauri|Console|$app|DocumentsUI|Dialog" "$out/logcat.txt" | grep -v s_glBindAttribLocation | tail -60 || true
# Only this app counts: the test tools themselves can stumble.
if grep -A1 "FATAL EXCEPTION" "$out/logcat.txt" | grep -q "Process: $app" ||
  grep -qE "Fatal signal .*\($app\)|>>> $app <<<" "$out/logcat.txt"; then
  echo "::error::the app crashed (see logcat.txt)"
  # Why, in this log: the abort message, the stack, and the app's own lines.
  grep -E "Abort message|JNI DETECTED|panicked|#[0-9]+ pc|AndroidRuntime" "$out/logcat.txt" | tail -80
  failed=1
fi
exit "$failed"
