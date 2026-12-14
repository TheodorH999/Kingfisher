//! Writing frames to an MP4 file: AV1 by rav1e (free of royalties; written in Rust, with assembly for the speed), in a container written here.
use rav1e::prelude::*;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

/// 4:2:0 wants even sides: the largest even size not above `size`.
pub fn even(size: [u32; 2]) -> [u32; 2] {
    [(size[0] & !1).max(2), (size[1] & !1).max(2)]
}

/// How hard the encoder works (0 slowest and best, 10 fastest). AV1 is slow to encode (about half a second for a frame of 1920 x 1080
/// on a laptop), and a video of a viewport, with large flat areas and sharp edges, does well with the fastest setting.
const SPEED: u8 = 10;

pub struct Mp4Writer {
    ctx: Context<u8>,
    out: Mp4File,
    size: [u32; 2],
    closed: bool,
}

impl Mp4Writer {
    /// `size` must be even. Without a `bitrate_mbps` it is chosen from the size and the frame rate.
    pub fn create(path: &Path, size: [u32; 2], fps: u32, bitrate_mbps: Option<f32>) -> Result<Self, String> {
        if !size[0].is_multiple_of(2) || !size[1].is_multiple_of(2) {
            return Err("a video needs an even width and height".into());
        }
        let fps = fps.clamp(1, 240);
        // About 0.1 bits per pixel and frame (AV1 needs half of what H.264 does): a clean picture even for sharp edges and points.
        let auto = size[0] as f64 * size[1] as f64 * fps as f64 * 0.1;
        let bps = bitrate_mbps.map_or(auto, |m| m as f64 * 1e6).clamp(100_000.0, 500_000_000.0) as i32;
        let mut enc = EncoderConfig::with_speed_preset(SPEED);
        enc.width = size[0] as usize;
        enc.height = size[1] as usize;
        enc.time_base = Rational::new(1, fps as u64);
        enc.bit_depth = 8;
        enc.chroma_sampling = ChromaSampling::Cs420;
        enc.pixel_range = PixelRange::Limited;
        enc.color_description = Some(ColorDescription {
            color_primaries: ColorPrimaries::BT709,
            transfer_characteristics: TransferCharacteristics::BT709,
            matrix_coefficients: MatrixCoefficients::BT709,
        });
        // Every frame is shown in the order it is given: a packet for each, and the time of a frame is its number.
        enc.low_latency = true;
        enc.max_key_frame_interval = (fps * 2) as u64;
        enc.bitrate = bps;
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let ctx: Context<u8> = Config::new().with_encoder_config(enc).with_threads(threads).new_context().map_err(|e| e.to_string())?;
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let out = Mp4File::start(file, size, fps, ctx.container_sequence_header()).map_err(|e| e.to_string())?;
        Ok(Self { ctx, out, size, closed: false })
    }

    /// Add one frame of straight RGBA bytes (alpha is ignored).
    pub fn push(&mut self, rgba: &[u8]) -> Result<(), String> {
        let (w, h) = (self.size[0] as usize, self.size[1] as usize);
        if rgba.len() != w * h * 4 {
            return Err("image data does not match its size".into());
        }
        let (y, u, v) = yuv_of(rgba, w, h);
        let mut frame = self.ctx.new_frame();
        frame.planes[0].copy_from_raw_u8(&y, w, 1);
        frame.planes[1].copy_from_raw_u8(&u, w / 2, 1);
        frame.planes[2].copy_from_raw_u8(&v, w / 2, 1);
        self.ctx.send_frame(frame).map_err(|e| e.to_string())?;
        self.drain()
    }

    /// Write the packets that are ready.
    fn drain(&mut self) -> Result<(), String> {
        loop {
            match self.ctx.receive_packet() {
                Ok(packet) => self.out.sample(&packet.data, packet.frame_type == FrameType::KEY).map_err(|e| e.to_string())?,
                Err(EncoderStatus::Encoded) => {}
                Err(EncoderStatus::NeedMoreData | EncoderStatus::LimitReached) => return Ok(()),
                Err(e) => return Err(e.to_string()),
            }
        }
    }

    /// Finish the file. Also happens when the writer is dropped (then without telling what went wrong).
    pub fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        self.ctx.flush();
        self.drain()?;
        self.out.finish().map_err(|e| e.to_string())
    }
}

impl Drop for Mp4Writer {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// The planes of a picture in BT.709, with the range of 16 to 235 (luma) and 16 to 240 (chroma) that video uses. A chroma
/// sample is the average of 2 x 2 pixels.
fn yuv_of(rgba: &[u8], w: usize, h: usize) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut y = vec![0u8; w * h];
    let (mut u, mut v) = (vec![0u8; w * h / 4], vec![0u8; w * h / 4]);
    for (o, px) in y.iter_mut().zip(rgba.as_chunks::<4>().0) {
        let (r, g, b) = (px[0] as i32, px[1] as i32, px[2] as i32);
        *o = (((47 * r + 157 * g + 16 * b + 128) >> 8) + 16) as u8;
    }
    for cy in 0..h / 2 {
        for cx in 0..w / 2 {
            let mut sum = [0i32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let i = ((cy * 2 + dy) * w + cx * 2 + dx) * 4;
                for (s, c) in sum.iter_mut().zip(&rgba[i..i + 3]) {
                    *s += *c as i32;
                }
            }
            let (r, g, b) = ((sum[0] + 2) / 4, (sum[1] + 2) / 4, (sum[2] + 2) / 4);
            u[cy * (w / 2) + cx] = (((-26 * r - 87 * g + 113 * b + 128) >> 8) + 128).clamp(16, 240) as u8;
            v[cy * (w / 2) + cx] = (((112 * r - 102 * g - 10 * b + 128) >> 8) + 128).clamp(16, 240) as u8;
        }
    }
    (y, u, v)
}

/// An MP4 file with one AV1 track, written as the samples come: `ftyp`, then the samples in one `mdat`, then `moov` at the end.
struct Mp4File {
    file: std::io::BufWriter<std::fs::File>,
    size: [u32; 2],
    fps: u32,
    /// The `av1C` box content: the codec configuration with the sequence header.
    config: Vec<u8>,
    /// Where the `mdat` box begins and where its samples do.
    mdat_at: u64,
    data_at: u64,
    sizes: Vec<u32>,
    keys: Vec<u32>,
    written: u64,
}

fn put(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(payload.len() + 8);
    b.extend_from_slice(&(payload.len() as u32 + 8).to_be_bytes());
    b.extend_from_slice(kind);
    b.extend_from_slice(payload);
    b
}

/// A box with a version and flags of 0 in front of its content.
fn full(kind: &[u8; 4], flags: u32, payload: &[u8]) -> Vec<u8> {
    let mut p = flags.to_be_bytes().to_vec();
    p.extend_from_slice(payload);
    put(kind, &p)
}

fn u32s(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}

/// The video's placement matrix: none.
const MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

impl Mp4File {
    fn start(file: std::fs::File, size: [u32; 2], fps: u32, config: Vec<u8>) -> std::io::Result<Self> {
        let mut file = std::io::BufWriter::new(file);
        let ftyp = put(b"ftyp", &[b"isom".as_slice(), &0u32.to_be_bytes(), b"isomiso2av01mp41"].concat());
        file.write_all(&ftyp)?;
        let mdat_at = ftyp.len() as u64;
        // A box with a 64-bit size, which is filled in at the end.
        file.write_all(&[&1u32.to_be_bytes()[..], b"mdat", &0u64.to_be_bytes()].concat())?;
        Ok(Self { file, size, fps, config, mdat_at, data_at: mdat_at + 16, sizes: vec![], keys: vec![], written: 0 })
    }

    /// One frame as the encoder made it. The temporal delimiter that starts it is left out: the container says where a frame begins.
    fn sample(&mut self, data: &[u8], key: bool) -> std::io::Result<()> {
        let data = data.strip_prefix(&[0x12, 0x00]).unwrap_or(data);
        self.file.write_all(data)?;
        self.sizes.push(data.len() as u32);
        if key {
            self.keys.push(self.sizes.len() as u32);
        }
        self.written += data.len() as u64;
        Ok(())
    }

    fn finish(&mut self) -> std::io::Result<()> {
        let moov = self.moov();
        self.file.write_all(&moov)?;
        self.file.flush()?;
        let f = self.file.get_mut();
        f.seek(SeekFrom::Start(self.mdat_at + 8))?;
        f.write_all(&(16 + self.written).to_be_bytes())?;
        f.flush()
    }

    fn moov(&self) -> Vec<u8> {
        let (w, h) = (self.size[0], self.size[1]);
        let n = self.sizes.len() as u32;
        // (The time of a frame is its number, in units of one frame.)
        let (scale, duration) = (self.fps, n);
        let mvhd = full(b"mvhd", 0, &[u32s(&[0, 0, scale, duration, 0x0001_0000, 0x0100_0000, 0, 0]), u32s(&MATRIX), u32s(&[0; 6]), u32s(&[2])].concat());
        let tkhd = full(b"tkhd", 3, &[u32s(&[0, 0, 1, 0, duration, 0, 0, 0, 0]), u32s(&MATRIX), u32s(&[w << 16, h << 16])].concat());
        let mdhd = full(b"mdhd", 0, &[u32s(&[0, 0, scale, duration]), 0x55c4_0000u32.to_be_bytes().to_vec()].concat());
        let hdlr = full(b"hdlr", 0, &[u32s(&[0]), b"vide".to_vec(), u32s(&[0; 3]), b"VideoHandler\0".to_vec()].concat());
        let vmhd = full(b"vmhd", 1, &[0u8; 8]);
        let dinf = put(b"dinf", &full(b"dref", 0, &[u32s(&[1]), full(b"url ", 1, &[])].concat()));
        // BT.709 colors, limited range.
        let colr = put(b"colr", &[b"nclx".to_vec(), [1u16, 1, 1].iter().flat_map(|x| x.to_be_bytes()).collect(), vec![0]].concat());
        let mut entry = vec![0u8; 6];
        entry.extend_from_slice(&1u16.to_be_bytes());
        entry.extend_from_slice(&[0u8; 16]);
        entry.extend_from_slice(&(w as u16).to_be_bytes());
        entry.extend_from_slice(&(h as u16).to_be_bytes());
        entry.extend_from_slice(&u32s(&[0x0048_0000, 0x0048_0000, 0]));
        entry.extend_from_slice(&1u16.to_be_bytes());
        entry.extend_from_slice(&[0u8; 32]);
        entry.extend_from_slice(&0x0018u16.to_be_bytes());
        entry.extend_from_slice(&0xffffu16.to_be_bytes());
        entry.extend_from_slice(&put(b"av1C", &self.config));
        entry.extend_from_slice(&colr);
        let stsd = full(b"stsd", 0, &[u32s(&[1]), put(b"av01", &entry)].concat());
        let stts = full(b"stts", 0, &u32s(&[1, n, 1]));
        // All the samples are one chunk.
        let stsc = full(b"stsc", 0, &u32s(&[1, 1, n, 1]));
        let stsz = full(b"stsz", 0, &[u32s(&[0, n]), u32s(&self.sizes)].concat());
        let stco = full(b"co64", 0, &[u32s(&[1]), self.data_at.to_be_bytes().to_vec()].concat());
        let stss = full(b"stss", 0, &[u32s(&[self.keys.len() as u32]), u32s(&self.keys)].concat());
        let stbl = put(b"stbl", &[stsd, stts, stsc, stsz, stco, stss].concat());
        let minf = put(b"minf", &[vmhd, dinf, stbl].concat());
        let mdia = put(b"mdia", &[mdhd, hdlr, minf].concat());
        let trak = put(b"trak", &[tkhd, mdia].concat());
        put(b"moov", &[mvhd, trak].concat())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The boxes of an MP4 at one level: (kind, content).
    fn boxes(mut b: &[u8]) -> Vec<([u8; 4], &[u8])> {
        let mut out = vec![];
        while b.len() >= 8 {
            let size = u32::from_be_bytes(b[..4].try_into().unwrap()) as usize;
            let (head, size) = if size == 1 { (16, u64::from_be_bytes(b[8..16].try_into().unwrap()) as usize) } else { (8, size) };
            assert!(size >= head && size <= b.len(), "a box of {size} bytes in {}", b.len());
            out.push((b[4..8].try_into().unwrap(), &b[head..size]));
            b = &b[size..];
        }
        assert!(b.is_empty());
        out
    }

    fn find<'a>(list: &[([u8; 4], &'a [u8])], kind: &[u8; 4]) -> &'a [u8] {
        list.iter().find(|b| b.0 == *kind).unwrap_or_else(|| panic!("no {}", String::from_utf8_lossy(kind))).1
    }

    #[test]
    fn white_and_black_are_the_ends_of_the_video_range() {
        let (y, u, v) = yuv_of(&[255; 16], 2, 2);
        assert_eq!((y[0], u[0], v[0]), (235, 128, 128));
        let (y, u, v) = yuv_of(&[0, 0, 0, 255].repeat(4), 2, 2);
        assert_eq!((y[0], u[0], v[0]), (16, 128, 128));
        // Pure red: low blue difference, high red difference.
        let (_, u, v) = yuv_of(&[255, 0, 0, 255].repeat(4), 2, 2);
        assert!(u[0] < 110 && v[0] > 200, "{} {}", u[0], v[0]);
    }

    #[test]
    fn frames_become_an_av1_mp4_file() {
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
        w.close().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let top = boxes(&bytes);
        assert_eq!(top.iter().map(|b| &b.0).collect::<Vec<_>>(), [b"ftyp", b"mdat", b"moov"]);
        let moov = boxes(find(&top, b"moov"));
        let trak = boxes(find(&moov, b"trak"));
        let mdia = boxes(find(&trak, b"mdia"));
        let stbl = boxes(find(&boxes(find(&mdia, b"minf")), b"stbl"));
        let stsd = find(&stbl, b"stsd");
        assert!(stsd.windows(4).any(|w| w == b"av01") && stsd.windows(4).any(|w| w == b"av1C"));
        // 10 samples that lie in the mdat, one after the other, and the first is a key frame.
        let stsz = find(&stbl, b"stsz");
        let sizes: Vec<u32> = stsz[12..].chunks(4).map(|c| u32::from_be_bytes(c.try_into().unwrap())).collect();
        assert_eq!(u32::from_be_bytes(stsz[8..12].try_into().unwrap()), 10);
        assert_eq!(sizes.len(), 10);
        let mdat = find(&top, b"mdat");
        assert_eq!(sizes.iter().sum::<u32>() as usize, mdat.len());
        assert!(sizes.iter().all(|s| *s > 0));
        let co64 = find(&stbl, b"co64");
        let start = u64::from_be_bytes(co64[8..16].try_into().unwrap()) as usize;
        assert_eq!(&bytes[start..start + mdat.len()], mdat);
        assert_eq!(&find(&stbl, b"stss")[4..12], [0, 0, 0, 1, 0, 0, 0, 1]);
        assert!(Mp4Writer::create(&path, [63, 48], 30, None).is_err());
        if let Ok(keep) = std::env::var("KF_OUT") {
            std::fs::copy(&path, std::path::Path::new(&keep).join("sample.mp4")).ok();
        }
        std::fs::remove_dir_all(dir).ok();
    }
}
