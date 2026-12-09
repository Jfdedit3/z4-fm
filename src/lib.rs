// The Android package loads this cdylib from NativeActivity. Desktop builds keep using
// the normal binary target; its support library stays empty there.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]
#![allow(macro_expanded_macro_exports_accessed_by_absolute_paths)]

#[cfg(target_os = "android")]
include!("main.rs");
