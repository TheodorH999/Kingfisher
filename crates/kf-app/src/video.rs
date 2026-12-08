//! Writing frames to an MP4 file: H.264 by OpenH264 (compiled in, nothing to install), muxed by minimp4.
use minimp4::Mp4Muxer;
use openh264::encoder::{BitRate, Encoder, EncoderConfig, FrameRate, IntraFramePeriod, RateControlMode};
use openh264::formats::{RgbaSliceU8, YUVBuffer};
use std::path::Path;

/// H.264 wants even sides: the largest even size not above `size`.
pub fn even(size: [u32; 2]) -> [u32; 2] {
    [(size[0] & !1).max(2), (size[1] & !1).max(2)]
}

pub struct Mp4Writer {
    enc: Encoder,
    // Boxed: the muxer hands the C code a pointer to itself, so it must not move.
    mux: Box<Mp4Muxer<std::fs::File>>,
    size: [u32; 2],
    fps: u32,
    yuv: YUVBuffer,
    closed: bool,
}

impl Mp4Writer {
    /// `size` must be even. Without a `bitrate_mbps` it is chosen from the size and the frame rate.
    pub fn create(path: &Path, size: [u32; 2], fps: u32, bitrate_mbps: Option<f32>) -> Result<Self, String> {
        if !size[0].is_multiple_of(2) || !size[1].is_multiple_of(2) {
            return Err("a video needs an even width and height".into());
        }
        let fps = fps.clamp(1, 240);
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        // About 0.2 bits per pixel and frame, a clean picture even for sharp edges and points.
        let auto = size[0] as f64 * size[1] as f64 * fps as f64 * 0.2;
        let bps = bitrate_mbps.map_or(auto, |m| m as f64 * 1e6).clamp(100_000.0, 500_000_000.0) as u32;
        let cfg = EncoderConfig::new()
            .bitrate(BitRate::from_bps(bps))
            .max_frame_rate(FrameRate::from_hz(fps as f32))
            .rate_control_mode(RateControlMode::Bitrate)
            .skip_frames(false)
            .intra_frame_period(IntraFramePeriod::from_num_frames(fps * 2));
        let enc = Encoder::with_api_config(openh264::OpenH264API::from_source(), cfg).map_err(|e| e.to_string())?;
        let mut mux = Box::new(Mp4Muxer::new(file));
        mux.init_video(size[0] as i32, size[1] as i32, false, "Kingfisher");
        Ok(Self { enc, mux, size, fps, yuv: YUVBuffer::new(size[0] as usize, size[1] as usize), closed: false })
    }

    /// Add one frame of straight RGBA bytes (alpha is ignored).
    pub fn push(&mut self, rgba: &[u8]) -> Result<(), String> {
        let (w, h) = (self.size[0] as usize, self.size[1] as usize);
        if rgba.len() != w * h * 4 {
            return Err("image data does not match its size".into());
        }
        self.yuv.read_rgba8(RgbaSliceU8::new(rgba, (w, h)));
        let stream = self.enc.encode(&self.yuv).map_err(|e| e.to_string())?;
        let data = stream.to_vec();
        if !data.is_empty() {
            self.mux.write_video_with_fps(&data, self.fps);
        }
        Ok(())
    }

    /// Finish the file. Also happens when the writer is dropped.
    pub fn close(&mut self) {
        if !self.closed {
            self.closed = true;
            self.mux.close();
        }
    }
}

impl Drop for Mp4Writer {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_become_an_mp4_file() {
        let dir = std::env::temp_dir().join(format!("kf-mp4-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.mp4");
        let size = even([65, 49]);
        assert_eq!(size, [64, 48]);
        let mut w = Mp4Writer::create(&path, size, 30, Some(2.0)).unwrap();
        for i in 0..10u8 {
            let rgba: Vec<u8> = (0..64 * 48).flat_map(|p| [(p % 64) as u8 * 4, i * 20, 90, 255]).collect();
            w.push(&rgba).unwrap();
        }
        assert!(w.push(&[0; 4]).is_err());
        w.close();
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() > 500, "{} bytes", bytes.len());
        assert_eq!(&bytes[4..8], b"ftyp", "an MP4 starts with its file type box");
        assert!(bytes.windows(4).any(|w| w == b"moov") && bytes.windows(4).any(|w| w == b"avc1"));
        assert!(Mp4Writer::create(&path, [63, 48], 30, None).is_err());
        if let Ok(keep) = std::env::var("KF_OUT") {
            std::fs::copy(&path, std::path::Path::new(&keep).join("sample.mp4")).ok();
        }
        std::fs::remove_dir_all(dir).ok();
    }
}
