//! Audio boost: turns everything up past the volume slider's 100%, for quiet songs,
//! speakers or headphones. Applied after the volume and just before the limiter, which
//! holds the peaks it raises, so loud songs get denser rather than clip.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// The boosts offered, in dB; 0 is off.
pub const LEVELS: [u8; 5] = [0, 3, 6, 9, 12];

/// How quickly the gain glides to a new level, in ms: a jump would click.
const GLIDE_MS: f32 = 30.0;

/// The level saved, or off when it isn't one offered.
pub fn from_key(key: &str) -> u8 {
    key.parse().ok().filter(|db| LEVELS.contains(db)).unwrap_or(0)
}

pub fn label(db: u8) -> String {
    if db == 0 { crate::tr!("ui-off").to_owned() } else { format!("+{db} dB") }
}

pub struct Boost {
    db: Arc<AtomicU8>,
    /// The level `target` was worked out for.
    at: u8,
    target: f32,
    gain: f32,
    glide: f32,
}

impl Boost {
    /// Starts at the level set, so a change of output device doesn't fade it in again.
    pub fn new(db: Arc<AtomicU8>, sample_rate: u32) -> Self {
        let at = db.load(Ordering::Relaxed);
        let target = gain(at);
        let glide = 1.0 - (-1000.0 / (GLIDE_MS * sample_rate.max(1) as f32)).exp();
        Self { db, at, target, gain: target, glide }
    }

    /// Turns one frame up. Returns whether it did, for the limiter to hold its peaks.
    pub fn process(&mut self, frame: &mut [f32]) -> bool {
        let db = self.db.load(Ordering::Relaxed);
        if db != self.at {
            self.at = db;
            self.target = gain(db);
        }
        if self.gain != self.target {
            self.gain += (self.target - self.gain) * self.glide;
            if (self.target - self.gain).abs() < 1e-3 {
                self.gain = self.target;
            }
        }
        if self.gain == 1.0 {
            return false;
        }
        frame.iter_mut().for_each(|s| *s *= self.gain);
        true
    }
}

fn gain(db: u8) -> f32 {
    10f32.powf(f32::from(db) / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::limiter::Limiter;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn off_it_changes_nothing() {
        let mut b = Boost::new(Arc::new(AtomicU8::new(0)), 48_000);
        let mut frame = [0.3, -0.7];
        assert!(!b.process(&mut frame));
        assert_eq!(frame, [0.3, -0.7]);
    }

    #[test]
    fn it_glides_to_the_level_and_all_the_way_back_to_off() {
        let db = Arc::new(AtomicU8::new(0));
        let mut b = Boost::new(db.clone(), 48_000);
        db.store(6, Ordering::Relaxed);
        let mut last = 0.1;
        for _ in 0..48_000 {
            let mut frame = [0.1, 0.1];
            assert!(b.process(&mut frame));
            assert!(frame[0] >= last && frame[0] - last < 0.001, "a step from {last} to {}", frame[0]);
            last = frame[0];
        }
        assert!((last - 0.1995).abs() < 0.001, "{last}");
        db.store(0, Ordering::Relaxed);
        for _ in 0..48_000 {
            b.process(&mut [0.1, 0.1]);
        }
        assert!(!b.process(&mut [0.1, 0.1]));
    }

    #[test]
    fn a_full_scale_song_at_the_most_never_clips() {
        let mut b = Boost::new(Arc::new(AtomicU8::new(12)), 48_000);
        // Normalization off, so only the boost turns the limiter on.
        let mut l = Limiter::new(Arc::new(AtomicBool::new(false)), 48_000, 2);
        let mut max = 0f32;
        for i in 0..48_000 {
            let s = (i as f32 * 2.0 * std::f32::consts::PI * 440.0 / 48_000.0).sin();
            let mut frame = [s, s];
            if b.process(&mut frame) {
                l.boost();
            }
            for (c, s) in frame.into_iter().enumerate() {
                max = max.max(l.process(s, c).abs());
            }
        }
        assert!(max > 0.8 && max < 0.91, "peak {max}");
    }

    #[test]
    fn only_levels_offered_load() {
        assert_eq!(LEVELS.map(|db| from_key(&db.to_string())), LEVELS);
        for bad in ["", "40", "-3", "x"] {
            assert_eq!(from_key(bad), 0);
        }
    }
}
