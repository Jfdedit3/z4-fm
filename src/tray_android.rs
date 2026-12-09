//! Android has no system tray. Keep the desktop-facing interface available so the
//! shared UI can disable "close to tray" cleanly on this platform.

use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Click,
    Toggle,
    PlayPause,
    Next,
    Prev,
    Recognize,
    Quit,
}

#[derive(Debug)]
pub struct Unsupported(pub String);

impl std::fmt::Display for Unsupported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unsupported {}

pub struct Tray;

impl Tray {
    pub fn new(
        _icon: &crate::appicon::Variant,
        _wake: impl Fn() + Send + Sync + Clone + 'static,
    ) -> anyhow::Result<Self> {
        Err(Unsupported("La zone de notification n’est pas disponible sur Android.".into()).into())
    }

    pub fn set_shown(&mut self, _shown: bool) {}
    pub fn set_now(&mut self, _song: Option<(&str, &str)>, _playing: bool) {}
}

pub fn double_click_time() -> Duration {
    Duration::from_millis(500)
}

pub fn take() -> Vec<Cmd> {
    Vec::new()
}
