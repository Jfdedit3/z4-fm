//! Android's platform H.264 decoder. MediaCodec decodes on the device's video hardware and
//! writes YUV frames into an AImageReader; the UI still receives ordinary egui CPU images.

use std::time::Duration;

use anyhow::{Context, bail};
use ndk::media::image_reader::{AcquireResult, ImageFormat, ImageReader};
use ndk::media::media_codec::{
    DequeuedInputBufferResult, DequeuedOutputBufferInfoResult, MediaCodec, MediaCodecDirection,
};
use ndk::media::media_format::MediaFormat;

use super::{Colors, Frame, Track};

pub(super) struct AndroidDecoder {
    codec: MediaCodec,
    reader: ImageReader,
    // The codec retains a reference to the output surface, but keeping the Rust handle alive
    // until after the codec is released also makes teardown ordering explicit.
    _surface: ndk::native_window::NativeWindow,
}

impl AndroidDecoder {
    pub(super) fn new(track: &Track, width: u32, height: u32) -> anyhow::Result<Self> {
        let width = i32::try_from(width).context("video width is too large")?;
        let height = i32::try_from(height).context("video height is too large")?;
        let reader = ImageReader::new(width, height, ImageFormat::YUV_420_888, 4)
            .context("create Android video image reader")?;
        let surface = reader
            .window()
            .context("create Android video output surface")?;
        let (sps, pps) = parameter_sets(&track.params);
        if sps.is_empty() || pps.is_empty() {
            bail!("H.264 stream has no SPS or PPS for MediaCodec");
        }

        let mut format = MediaFormat::new();
        format.set_str("mime", "video/avc");
        format.set_i32("width", width);
        format.set_i32("height", height);
        format.set_buffer("csd-0", &sps);
        format.set_buffer("csd-1", &pps);

        let codec =
            MediaCodec::from_decoder_type("video/avc").context("find Android H.264 decoder")?;
        codec
            .configure(&format, Some(&surface), MediaCodecDirection::Decoder)
            .context("configure Android H.264 decoder")?;
        codec.start().context("start Android H.264 decoder")?;
        Ok(Self {
            codec,
            reader,
            _surface: surface,
        })
    }

    pub(super) fn decode(
        &mut self,
        data: &[u8],
        pts: f64,
        colors: Colors,
    ) -> anyhow::Result<Vec<Frame>> {
        let deadline = std::time::Instant::now() + Duration::from_millis(250);
        let mut input = loop {
            match self
                .codec
                .dequeue_input_buffer(Duration::from_millis(20))
                .context("get MediaCodec input buffer")?
            {
                DequeuedInputBufferResult::Buffer(buffer) => break buffer,
                DequeuedInputBufferResult::TryAgainLater
                    if std::time::Instant::now() < deadline =>
                {
                    continue;
                }
                DequeuedInputBufferResult::TryAgainLater => {
                    bail!("MediaCodec input buffer timed out")
                }
            }
        };
        let target = input.buffer_mut();
        if data.len() > target.len() {
            bail!(
                "H.264 sample ({} bytes) exceeds MediaCodec input buffer ({} bytes)",
                data.len(),
                target.len()
            );
        }
        for (slot, byte) in target.iter_mut().zip(data.iter().copied()) {
            slot.write(byte);
        }
        let time_us = (pts.max(0.0) * 1_000_000.0).round() as u64;
        self.codec
            .queue_input_buffer(input, 0, data.len(), time_us, 0)
            .context("submit H.264 sample to MediaCodec")?;

        let mut frames = Vec::new();
        let mut rendered = false;
        loop {
            match self
                .codec
                .dequeue_output_buffer(Duration::from_millis(20))
                .context("get MediaCodec output")?
            {
                DequeuedOutputBufferInfoResult::Buffer(buffer) => {
                    let render = buffer.info().size() > 0;
                    self.codec
                        .release_output_buffer(buffer, render)
                        .context("release MediaCodec output")?;
                    if render {
                        rendered = true;
                        self.read_images(colors, &mut frames)?;
                    }
                }
                DequeuedOutputBufferInfoResult::OutputFormatChanged
                | DequeuedOutputBufferInfoResult::OutputBuffersChanged => continue,
                DequeuedOutputBufferInfoResult::TryAgainLater => break,
            }
        }
        // A rendered buffer reaches ImageReader asynchronously. Give it a short bounded window;
        // a slow or unsupported surface is reported so the caller can switch to OpenH264.
        if rendered && frames.is_empty() {
            let deadline = std::time::Instant::now() + Duration::from_millis(40);
            while frames.is_empty() && std::time::Instant::now() < deadline {
                self.read_images(colors, &mut frames)?;
                if frames.is_empty() {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            if frames.is_empty() {
                bail!("MediaCodec output surface produced no readable YUV frame");
            }
        }
        Ok(frames)
    }

    fn read_images(&self, colors: Colors, frames: &mut Vec<Frame>) -> anyhow::Result<()> {
        loop {
            match self
                .reader
                .acquire_next_image()
                .context("read MediaCodec YUV frame")?
            {
                AcquireResult::Image(image) => {
                    let pts = image
                        .timestamp()
                        .context("read MediaCodec frame timestamp")?
                        as f64
                        / 1_000_000_000.0;
                    let width = image.width().context("read MediaCodec frame width")? as usize;
                    let height = image.height().context("read MediaCodec frame height")? as usize;
                    let planes: anyhow::Result<Vec<_>> = (0..3)
                        .map(|plane| {
                            Ok((
                                image.plane_data(plane).context("read YUV plane")?.to_vec(),
                                image
                                    .plane_row_stride(plane)
                                    .context("read YUV row stride")?
                                    as usize,
                                image
                                    .plane_pixel_stride(plane)
                                    .context("read YUV pixel stride")?
                                    as usize,
                            ))
                        })
                        .collect();
                    let [(y, ys, yp), (u, us, up), (v, vs, vp)] = planes?
                        .try_into()
                        .map_err(|_| anyhow::anyhow!("MediaCodec returned an invalid YUV image"))?;
                    let matrix = colors.to_rgb();
                    let mut pixels = Vec::with_capacity(width.saturating_mul(height));
                    for row in 0..height {
                        for col in 0..width {
                            let yi = row
                                .saturating_mul(ys)
                                .saturating_add(col.saturating_mul(yp));
                            let ui = (row / 2)
                                .saturating_mul(us)
                                .saturating_add((col / 2).saturating_mul(up));
                            let vi = (row / 2)
                                .saturating_mul(vs)
                                .saturating_add((col / 2).saturating_mul(vp));
                            let (Some(&luma), Some(&cb), Some(&cr)) =
                                (y.get(yi), u.get(ui), v.get(vi))
                            else {
                                bail!("MediaCodec returned truncated YUV planes");
                            };
                            pixels.push(matrix.rgb(luma as i32, cb, cr));
                        }
                    }
                    frames.push(Frame {
                        pts,
                        image: egui::ColorImage {
                            size: [width, height],
                            source_size: egui::vec2(width as f32, height as f32),
                            pixels,
                        },
                    });
                }
                AcquireResult::NoBufferAvailable => break,
                AcquireResult::MaxImagesAcquired => {
                    bail!("MediaCodec image reader ran out of image slots")
                }
            }
        }
        Ok(())
    }
}

fn parameter_sets(params: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut sps = Vec::new();
    let mut pps = Vec::new();
    for nal in openh264::nal_units(params) {
        match nal.first().map(|header| header & 0x1f) {
            Some(7) => {
                sps.extend_from_slice(&[0, 0, 0, 1]);
                sps.extend_from_slice(nal);
            }
            Some(8) => {
                pps.extend_from_slice(&[0, 0, 0, 1]);
                pps.extend_from_slice(nal);
            }
            _ => continue,
        }
    }
    (sps, pps)
}
