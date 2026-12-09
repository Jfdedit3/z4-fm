// The Android package loads this cdylib from NativeActivity. Desktop builds keep using
// the normal binary target; its support library stays empty there.
#![allow(macro_expanded_macro_exports_accessed_by_absolute_paths)]

#[cfg(target_os = "android")]
include!("main.rs");
