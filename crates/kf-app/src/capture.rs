//! Saving the viewport as a PNG image, or every frame as numbered PNGs or one MP4.
use crate::session::Timeline;
use std::path::{Path, PathBuf};

/// Largest image side we allow; the offscreen target is multisampled, so memory grows quickly.
pub const MAX_SIDE: u32 = 8192;

/// What the screenshot window has set.
#[derive(Clone, Debug, PartialEq)]
pub struct ShotSettings {
    /// Render at the size below instead of the size of the viewport.
    pub custom: bool,
    pub size: [u32; 2],
    pub transparent: bool,
    /// Frame rate of an MP4 export.
    pub fps: u32,
    /// Bitrate of an MP4 export in Mbit/s; `None` picks one from the size and frame rate.
    pub bitrate_mbps: Option<f32>,
    /// Leave out the grids and the axes (and anything else that is not the data) in the pictures and videos.
    pub no_overlays: bool,
    /// Text written into the pictures and videos.
    pub text: crate::overlay::Overlay,
}

impl Default for ShotSettings {
    fn default() -> Self {
        Self { custom: false, size: [1920, 1080], transparent: false, fps: 30, bitrate_mbps: None, no_overlays: true, text: Default::default() }
    }
}

impl ShotSettings {
    /// The pixel size of the image for a viewport of `viewport` pixels.
    pub fn output_size(&self, viewport: [u32; 2]) -> [u32; 2] {
        let s = if self.custom { self.size } else { viewport };
        [s[0].clamp(1, MAX_SIDE), s[1].clamp(1, MAX_SIDE)]
    }
}

/// Write straight-alpha RGBA bytes as a PNG file.
pub fn write_png(path: &Path, size: [u32; 2], rgba: &[u8]) -> Result<(), String> {
    if rgba.len() != size[0] as usize * size[1] as usize * 4 {
        return Err("image data does not match its size".into());
    }
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), size[0], size[1]);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(rgba).map_err(|e| e.to_string())
}

/// File name of one exported frame: the frame number zero-padded so the files sort in order.
pub fn frame_file_name(number: i64) -> String {
    format!("frame_{number:05}.png")
}

/// A running export of every timeline frame as a numbered PNG. The app calls [`Export::before`]
/// ahead of the session update (which loads and shows the frame) and [`Export::after`] behind it.
pub struct Export {
    sink: Sink,
    next: usize,
    total: usize,
    pub size: [u32; 2],
    pub transparent: bool,
    /// The timeline position and play state to give back when done.
    resume: (usize, bool),
}

/// Where the frames go.
enum Sink {
    /// A folder of numbered PNGs.
    Pngs(PathBuf),
    /// One video file.
    Mp4(Box<crate::video::Mp4Writer>, PathBuf),
}

impl Export {
    pub fn start(dir: PathBuf, tl: &Timeline, size: [u32; 2], transparent: bool) -> Self {
        Self { sink: Sink::Pngs(dir), next: 0, total: tl.times.len(), size, transparent, resume: (tl.cur, tl.playing) }
    }

    /// An export of every frame into one MP4 file; `size` must be even.
    pub fn start_mp4(path: &Path, tl: &Timeline, size: [u32; 2], fps: u32, bitrate_mbps: Option<f32>) -> Result<Self, String> {
        let w = crate::video::Mp4Writer::create(path, size, fps, bitrate_mbps)?;
        Ok(Self { sink: Sink::Mp4(Box::new(w), path.to_path_buf()), next: 0, total: tl.times.len(), size, transparent: false, resume: (tl.cur, tl.playing) })
    }

    /// Where it is going, for the status line.
    pub fn target(&self) -> String {
        match &self.sink {
            Sink::Pngs(d) => format!(" to {}", d.display()),
            Sink::Mp4(_, p) => format!(" to {}", p.display()),
        }
    }

    /// (frames written, frames in total)
    pub fn progress(&self) -> (usize, usize) {
        (self.next, self.total)
    }

    /// Put the timeline on the frame to be written next, and stop playback.
    pub fn before(&self, tl: &mut Timeline) {
        tl.cur = self.next.min(tl.times.len().saturating_sub(1));
        tl.playing = false;
        tl.acc_reset();
    }

    /// If the frame is on screen, render it (`render` returns RGBA bytes of `self.size`) and write it.
    /// Returns `Ok(true)` once the last frame is written; the timeline is then handed back.
    pub fn after(&mut self, tl: &mut Timeline, render: impl FnOnce() -> Vec<u8>) -> Result<bool, String> {
        if self.next >= self.total {
            return Ok(true);
        }
        if tl.buffering {
            return Ok(false);
        }
        let number = tl.times.get(self.next).copied().ok_or("the timeline changed during the export")?;
        match &mut self.sink {
            Sink::Pngs(dir) => write_png(&dir.join(frame_file_name(number)), self.size, &render())?,
            Sink::Mp4(w, _) => w.push(&render())?,
        }
        self.next += 1;
        if self.next < self.total {
            return Ok(false);
        }
        if let Sink::Mp4(w, _) = &mut self.sink {
            w.close()?;
        }
        self.finish(tl);
        Ok(true)
    }

    /// Give the timeline back as it was (also used when the export is cancelled).
    pub fn finish(&self, tl: &mut Timeline) {
        tl.cur = self.resume.0.min(tl.times.len().saturating_sub(1));
        tl.playing = self.resume.1;
        tl.acc_reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_writes_every_frame_in_order_waiting_for_buffering_and_restores_the_timeline() {
        let dir = std::env::temp_dir().join(format!("kf-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut tl = Timeline::new();
        tl.times = vec![10, 20, 30];
        tl.cur = 1;
        tl.playing = true;
        let mut ex = Export::start(dir.clone(), &tl, [2, 2], false);
        let mut renders = 0;
        let mut steps = 0;
        loop {
            ex.before(&mut tl);
            assert!(!tl.playing, "playback is off while exporting");
            // The very first attempt of the second frame finds the data still loading.
            tl.buffering = ex.progress().0 == 1 && steps % 2 == 0;
            steps += 1;
            let done = ex
                .after(&mut tl, || {
                    renders += 1;
                    vec![255; 16]
                })
                .unwrap();
            if done {
                break;
            }
            assert!(steps < 20, "never finishes");
        }
        assert_eq!(renders, 3, "buffering frames are not written");
        for n in [10, 20, 30] {
            assert!(dir.join(frame_file_name(n)).exists(), "frame {n}");
        }
        assert_eq!((tl.cur, tl.playing), (1, true), "timeline handed back");
        assert_eq!(frame_file_name(7), "frame_00007.png");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn an_mp4_export_writes_one_file_with_every_frame() {
        let dir = std::env::temp_dir().join(format!("kf-export-mp4-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("out.mp4");
        let mut tl = Timeline::new();
        tl.times = vec![1, 2, 3, 4];
        let mut ex = Export::start_mp4(&path, &tl, [32, 32], 24, Some(1.0)).unwrap();
        loop {
            ex.before(&mut tl);
            if ex.after(&mut tl, || vec![120; 32 * 32 * 4]).unwrap() {
                break;
            }
        }
        assert!(std::fs::metadata(&path).unwrap().len() > 200);
        assert!(Export::start_mp4(&path, &tl, [31, 32], 24, None).is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn output_size_follows_the_viewport_unless_custom_and_is_limited() {
        let mut s = ShotSettings::default();
        assert_eq!(s.output_size([800, 600]), [800, 600]);
        s.custom = true;
        s.size = [4000, 3000];
        assert_eq!(s.output_size([800, 600]), [4000, 3000]);
        s.size = [0, 100_000];
        assert_eq!(s.output_size([800, 600]), [1, MAX_SIDE]);
    }

    #[test]
    fn a_written_png_reads_back_identically_including_alpha() {
        let dir = std::env::temp_dir().join(format!("kf-png-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.png");
        let rgba: Vec<u8> = (0..3 * 2).flat_map(|i| [i * 40, 255 - i * 40, i, if i % 2 == 0 { 255 } else { 0 }]).collect();
        write_png(&path, [3, 2], &rgba).unwrap();
        let mut reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap())).read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (3, 2));
        assert_eq!(&buf[..info.buffer_size()], &rgba[..]);
        assert!(write_png(&path, [3, 3], &rgba).is_err(), "wrong data length is refused");
        std::fs::remove_dir_all(dir).ok();
    }
}
