//! Reading the system clipboard, for pasting on a touch screen.
//!
//! On the desktop the text arrives as egui's own paste event (Ctrl+V), so nothing here reads
//! it. Android has no such key, and its keyboards hide Paste in a password field, so the
//! cookie boxes offer a button that reads the clipboard themselves.

/// The clipboard's text, or `None` where it's empty or can't be read.
#[cfg(target_os = "android")]
pub fn text() -> Option<String> {
    android::text()
}

#[cfg(not(target_os = "android"))]
pub fn text() -> Option<String> {
    None
}

#[cfg(target_os = "android")]
mod android {
    use jni::objects::{JObject, JString, JValue};
    use jni::{JNIEnv, JavaVM};

    /// `ClipboardManager.getPrimaryClip().getItemAt(0).coerceToText(activity)`.
    pub fn text() -> Option<String> {
        let ctx = ndk_context::android_context();
        // SAFETY: android-activity set the VM and the activity up before the app started.
        let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
        let out = read(&mut env, &activity);
        // A pending exception would break every later call into Java: clear it, and give up.
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
            return None;
        }
        out
    }

    fn read(env: &mut JNIEnv<'_>, activity: &JObject<'_>) -> Option<String> {
        let name = env.new_string("clipboard").ok()?;
        let manager = env
            .call_method(activity, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[JValue::Object(&name)])
            .ok()?
            .l()
            .ok()?;
        if manager.is_null() {
            return None;
        }
        let clip = env.call_method(&manager, "getPrimaryClip", "()Landroid/content/ClipData;", &[]).ok()?.l().ok()?;
        if clip.is_null() {
            return None;
        }
        let item = env
            .call_method(&clip, "getItemAt", "(I)Landroid/content/ClipData$Item;", &[JValue::Int(0)])
            .ok()?
            .l()
            .ok()?;
        if item.is_null() {
            return None;
        }
        let text = env
            .call_method(&item, "coerceToText", "(Landroid/content/Context;)Ljava/lang/CharSequence;", &[JValue::Object(activity)])
            .ok()?
            .l()
            .ok()?;
        if text.is_null() {
            return None;
        }
        let text = env.call_method(&text, "toString", "()Ljava/lang/String;", &[]).ok()?.l().ok()?;
        let text = JString::from(text);
        let text = env.get_string(&text).ok()?;
        Some(String::from(text))
    }
}
