//! Optional FFmpeg hardware decoding of independent H.264 fragments.
//! Raw frames are streamed through a bounded channel; playback's audio clock still
//! owns their presentation times. Any failure switches the player back to OpenH264.

use super::{Frame, Track, annex_b, parse_fragment};
use anyhow::{Context, Result, ensure};
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(12);
const MAX_INPUT: usize = 32 * 1024 * 1024;

#[cfg(windows)]
const BACKEND: (&str, &str) = ("d3d11va", "d3d11");
#[cfg(target_os = "linux")]
const BACKEND: (&str, &str) = ("vaapi", "vaapi");
#[cfg(target_os = "macos")]
const BACKEND: (&str, &str) = ("videotoolbox", "videotoolbox_vld");

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn fragment_input(track: &Track, bytes: &[u8]) -> Result<(Vec<u8>, Vec<f64>)> {
    ensure!(bytes.len() <= MAX_INPUT, "Video fragment is too large");
    let samples = parse_fragment(bytes, track);
    ensure!(!samples.is_empty(), "Video fragment has no complete samples");
    let mut input = track.params.clone();
    let mut times = Vec::with_capacity(samples.len());
    for sample in samples {
        let end = sample.at.checked_add(sample.size).context("Invalid sample size")?;
        let data = bytes.get(sample.at..end).context("Incomplete video sample")?;
        input.extend_from_slice(&annex_b(data, track.nal_len));
        ensure!(input.len() <= MAX_INPUT, "Encoded fragment is too large");
        ensure!(sample.pts.is_finite(), "Invalid frame timestamp");
        times.push(sample.pts);
    }
    times.sort_by(f64::total_cmp);
    Ok((input, times))
}

/// Returns false when playback was stopped or a seek invalidated this fragment.
/// On every timeout tick, the callback can stop a stalled child before its deadline.
pub(super) fn decode_fragment(
    track: &Track,
    bytes: &[u8],
    width: u32,
    height: u32,
    mut emit: impl FnMut(Option<Frame>) -> bool,
) -> Result<bool> {
    ensure!(width > 0 && height > 0 && width <= 4096 && height <= 2304, "Unsupported hardware frame size");
    let frame_size = width as usize * height as usize * 4;
    let (input, times) = fragment_input(track, bytes)?;
    let size = format!("{width}x{height}");
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin",
        "-hwaccel", BACKEND.0, "-hwaccel_output_format", BACKEND.1,
        "-f", "h264", "-i", "pipe:0", "-map", "0:v:0", "-an", "-sn", "-dn",
        "-vf", "hwdownload,format=nv12,format=rgba", "-s", &size,
        "-fps_mode", "passthrough", "-threads", "1",
        "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut process = Process(cmd.spawn().context("FFmpeg not available on PATH")?);
    let mut stdin = process.0.stdin.take().context("FFmpeg stdin unavailable")?;
    let mut stdout = process.0.stdout.take().context("FFmpeg stdout unavailable")?;
    let writer = std::thread::Builder::new().name("video-hw-input".into())
        .spawn(move || stdin.write_all(&input))?;
    let (tx, rx) = mpsc::sync_channel::<std::io::Result<Vec<u8>>>(2);
    let _reader = std::thread::Builder::new().name("video-hw-output".into()).spawn(move || {
        loop {
            let mut raw = vec![0; frame_size];
            match stdout.read(&mut raw[..1]) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => { let _ = tx.send(Err(e)); break; }
            }
            if let Err(e) = stdout.read_exact(&mut raw[1..]) {
                let _ = tx.send(Err(e));
                break;
            }
            if tx.send(Ok(raw)).is_err() { break; }
        }
    })?;

    let mut n = 0;
    let mut last = Instant::now();
    loop {
        if !emit(None) { return Ok(false); }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(raw) => {
                let raw = raw?;
                let pts = *times.get(n).context("FFmpeg emitted too many frames")?;
                let frame = Frame { pts, image: egui::ColorImage::from_rgba_unmultiplied(
                    [width as usize, height as usize], &raw) };
                if !emit(Some(frame)) { return Ok(false); }
                n += 1;
                last = Instant::now();
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                ensure!(last.elapsed() < TIMEOUT, "Hardware decoder timed out");
            }
        }
    }
    let deadline = Instant::now() + TIMEOUT;
    let status = loop {
        if !emit(None) { return Ok(false); }
        if let Some(status) = process.0.try_wait()? { break status; }
        ensure!(Instant::now() < deadline, "FFmpeg did not exit");
        std::thread::sleep(Duration::from_millis(20));
    };
    writer.join().map_err(|_| anyhow::anyhow!("FFmpeg input worker panicked"))??;
    ensure!(status.success() && n == times.len(), "Hardware decode failed or frame count did not match ({n}/{})", times.len());
    Ok(true)
}
