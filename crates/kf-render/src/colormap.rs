//! Colormaps, evaluated with polynomial fits and baked into a lookup texture.
//! Several come from others: see THIRD_PARTY.md.
#![allow(clippy::excessive_precision)] // coefficients are published fits; keep them verbatim

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Colormap {
    Viridis,
    Plasma,
    Inferno,
    Turbo,
    Coolwarm,
    Grayscale,
    /// Diverging maps (ColorBrewer): a light middle with two saturated ends.
    RdBu,
    Spectral,
    BrBG,
    /// Diverging, in the colors of the logo: blue below, cream in the middle, orange above.
    Kingfisher,
    /// A map loaded from a file: slot `0..MAX_CUSTOM`, kept by the renderer.
    Custom(u8),
}

/// How many colormaps loaded from files can be in use at once.
pub const MAX_CUSTOM: usize = 8;

// ColorBrewer 11-class diverging schemes, low to high.
// Copyright (c) 2002 Cynthia Brewer, Mark Harrower, and The Pennsylvania State University. Apache-2.0.
const RDBU: [[u8; 3]; 11] = [
    [0x67, 0x00, 0x1f],
    [0xb2, 0x18, 0x2b],
    [0xd6, 0x60, 0x4d],
    [0xf4, 0xa5, 0x82],
    [0xfd, 0xdb, 0xc7],
    [0xf7, 0xf7, 0xf7],
    [0xd1, 0xe5, 0xf0],
    [0x92, 0xc5, 0xde],
    [0x43, 0x93, 0xc3],
    [0x21, 0x66, 0xac],
    [0x05, 0x30, 0x61],
];
const SPECTRAL: [[u8; 3]; 11] = [
    [0x9e, 0x01, 0x42],
    [0xd5, 0x3e, 0x4f],
    [0xf4, 0x6d, 0x43],
    [0xfd, 0xae, 0x61],
    [0xfe, 0xe0, 0x8b],
    [0xff, 0xff, 0xbf],
    [0xe6, 0xf5, 0x98],
    [0xab, 0xdd, 0xa4],
    [0x66, 0xc2, 0xa5],
    [0x32, 0x88, 0xbd],
    [0x5e, 0x4f, 0xa2],
];
const BRBG: [[u8; 3]; 11] = [
    [0x54, 0x30, 0x05],
    [0x8c, 0x51, 0x0a],
    [0xbf, 0x81, 0x2d],
    [0xdf, 0xc2, 0x7d],
    [0xf6, 0xe8, 0xc3],
    [0xf5, 0xf5, 0xf5],
    [0xc7, 0xea, 0xe5],
    [0x80, 0xcd, 0xc1],
    [0x35, 0x97, 0x8f],
    [0x01, 0x66, 0x5e],
    [0x00, 0x3c, 0x30],
];

// The logo's colors (assets/icons/kingfisher.svg), low to high, moved so that lightness changes by equal
// steps and alike on both sides of the middle.
const KINGFISHER: [[u8; 3]; 13] = [
    [0x10, 0x23, 0x51],
    [0x19, 0x3e, 0x90],
    [0x24, 0x60, 0xc6],
    [0x31, 0x88, 0xe6],
    [0x46, 0xb6, 0xe6],
    [0x98, 0xda, 0xf4],
    [0xf1, 0xfa, 0xee],
    [0xfa, 0xc7, 0x91],
    [0xf1, 0x94, 0x5c],
    [0xd9, 0x62, 0x47],
    [0xaf, 0x3e, 0x2b],
    [0x7e, 0x24, 0x18],
    [0x4a, 0x11, 0x0f],
];

/// Linear interpolation along evenly spaced colour stops, `t` in [0, 1].
pub fn sample_stops(stops: &[[u8; 3]], t: f32) -> [u8; 3] {
    match stops {
        [] => [128; 3],
        [one] => *one,
        _ => {
            let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
            let x = t * (stops.len() - 1) as f32;
            let i = (x.floor() as usize).min(stops.len() - 2);
            let f = x - i as f32;
            [0, 1, 2].map(|c| (stops[i][c] as f32 + (stops[i + 1][c] as f32 - stops[i][c] as f32) * f + 0.5) as u8)
        }
    }
}

/// Read a colormap from text: one colour per line as `r g b` or `r,g,b` (0..1 or 0..255, an optional
/// leading index column and header lines are skipped), or as `#rrggbb`. The colours are spread
/// evenly from 0 to 1 and resampled to a full lookup row.
pub fn parse_colormap(text: &str) -> Result<Vec<[u8; 3]>, String> {
    let mut colors: Vec<[f32; 3]> = vec![];
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if let Some(hex) = line.strip_prefix('#') {
            let hex = hex.trim();
            if hex.len() == 6
                && let Ok(v) = u32::from_str_radix(hex, 16)
            {
                colors.push([(v >> 16 & 255) as f32, (v >> 8 & 255) as f32, (v & 255) as f32]);
            }
            continue;
        }
        let nums: Vec<f32> = line.split([',', ';', ' ', '\t']).filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect();
        let all_numeric = line.split([',', ';', ' ', '\t']).filter(|p| !p.is_empty()).count() == nums.len();
        if !all_numeric {
            continue;
        } // header
        match nums.len() {
            3 => colors.push([nums[0], nums[1], nums[2]]),
            4 => colors.push([nums[1], nums[2], nums[3]]), // index, r, g, b
            _ => {}
        }
    }
    if colors.len() < 2 {
        return Err("needs at least two colours, one per line (r g b, r,g,b or #rrggbb)".into());
    }
    if colors.iter().flatten().any(|v| !v.is_finite() || *v < 0.0) {
        return Err("colour values must be positive numbers".into());
    }
    let top = colors.iter().flatten().fold(0.0f32, |a, &b| a.max(b));
    let scale = if top <= 1.0 { 255.0 } else { 1.0 };
    let stops: Vec<[u8; 3]> = colors.iter().map(|c| c.map(|v| (v * scale).round().clamp(0.0, 255.0) as u8)).collect();
    Ok((0..LUT_WIDTH).map(|i| sample_stops(&stops, i as f32 / (LUT_WIDTH - 1) as f32)).collect())
}

/// Width of one lookup row in the GPU texture.
pub const LUT_WIDTH: usize = 256;

// Polynomial coefficients c0..cN per channel (increasing powers of t).
// Viridis, Plasma and Inferno: fits to the CC0 matplotlib colormaps (shadertoy.com/view/WlfXRN, CC0).
const VIRIDIS: [[f32; 3]; 7] = [
    [0.2777273272, 0.0054073445, 0.3340998053],
    [0.1050930431, 1.4046135299, 1.3845901626],
    [-0.3308618287, 0.2148475595, 0.0950951630],
    [-4.6342304990, -5.7991009734, -19.3324409563],
    [6.2282699363, 14.1799333668, 56.6905526007],
    [4.7763849977, -13.7451453777, -65.3530326334],
    [-5.4354558559, 4.6458526122, 26.3124352495],
];
const PLASMA: [[f32; 3]; 7] = [
    [0.0587323439, 0.0233367089, 0.5433401827],
    [2.1765146342, 0.2383834171, 0.7539604600],
    [-2.6894604765, -7.4558511357, 3.1107999397],
    [6.1303483459, 42.3461881477, -28.5188546533],
    [-11.1074361906, -82.6663032839, 60.1398476742],
    [10.0230655765, 71.4136177010, -54.0721865556],
    [-3.6587138428, -22.9315346546, 18.1919077854],
];
const INFERNO: [[f32; 3]; 7] = [
    [0.0002189404, 0.0016510046, -0.0194808984],
    [0.1065134195, 0.5639564368, 3.9327123889],
    [11.6024930825, -3.9728539657, -15.9423941063],
    [-41.7039961314, 17.4363988821, 44.3541451987],
    [77.1629356994, -33.4023589421, -81.8073092574],
    [-71.3194282450, 32.6260642640, 73.2095198580],
    [25.1311262248, -12.2426689524, -23.0703250029],
];
// Copyright 2019 Google LLC. SPDX-License-Identifier: Apache-2.0
// Colormap design: Anton Mikhailov. Polynomial approximation: Ruofei Du. Translated from GLSL.
const TURBO: [[f32; 3]; 6] = [
    [0.13572138, 0.09140261, 0.10667330],
    [4.61539260, 2.19418839, 12.64194608],
    [-42.66032258, 4.84296658, -60.58204836],
    [132.13108234, -14.18503333, 110.36276771],
    [-152.94239396, 4.27729857, -89.90310912],
    [59.28637943, 2.82956604, 27.34824973],
];

fn poly(c: &[[f32; 3]], t: f32) -> [f32; 3] {
    let mut out = [0.0; 3];
    for k in c.iter().rev() {
        for ch in 0..3 {
            out[ch] = out[ch] * t + k[ch];
        }
    }
    out
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

impl Colormap {
    /// The built-in colormaps.
    pub const ALL: [Colormap; 10] = [
        Colormap::Viridis,
        Colormap::Plasma,
        Colormap::Inferno,
        Colormap::Turbo,
        Colormap::Coolwarm,
        Colormap::Grayscale,
        Colormap::RdBu,
        Colormap::Spectral,
        Colormap::BrBG,
        Colormap::Kingfisher,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Colormap::Viridis => "Viridis",
            Colormap::Plasma => "Plasma",
            Colormap::Inferno => "Inferno",
            Colormap::Turbo => "Turbo",
            Colormap::Coolwarm => "Cool-warm",
            Colormap::Grayscale => "Grayscale",
            Colormap::RdBu => "Red-blue",
            Colormap::Spectral => "Spectral",
            Colormap::BrBG => "Brown-teal",
            Colormap::Kingfisher => "Kingfisher",
            Colormap::Custom(_) => "Custom",
        }
    }

    /// Row in the lookup texture.
    pub fn index(self) -> u32 {
        match self {
            Colormap::Custom(i) => (Self::ALL.len() + (i as usize).min(MAX_CUSTOM - 1)) as u32,
            _ => Self::ALL.iter().position(|&c| c == self).unwrap() as u32,
        }
    }

    /// Color at `t` in [0, 1] as linear 0..1 floats.
    pub fn sample_f32(self, t: f32) -> [f32; 3] {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        let rgb = match self {
            Colormap::Viridis => poly(&VIRIDIS, t),
            Colormap::Plasma => poly(&PLASMA, t),
            Colormap::Inferno => poly(&INFERNO, t),
            Colormap::Turbo => poly(&TURBO, t),
            Colormap::Coolwarm => {
                let (a, m, b) = ([0.230, 0.299, 0.754], [0.865, 0.865, 0.865], [0.706, 0.016, 0.150]);
                if t < 0.5 { lerp3(a, m, t * 2.0) } else { lerp3(m, b, (t - 0.5) * 2.0) }
            }
            Colormap::Grayscale => [t; 3],
            Colormap::RdBu => return sample_stops(&RDBU, t).map(|v| v as f32 / 255.0),
            Colormap::Spectral => return sample_stops(&SPECTRAL, t).map(|v| v as f32 / 255.0),
            Colormap::BrBG => return sample_stops(&BRBG, t).map(|v| v as f32 / 255.0),
            Colormap::Kingfisher => return sample_stops(&KINGFISHER, t).map(|v| v as f32 / 255.0),
            Colormap::Custom(_) => [0.5; 3], // the renderer holds the data of loaded maps
        };
        rgb.map(|v| v.clamp(0.0, 1.0))
    }

    /// Color at `t` in [0, 1] as 8-bit RGB (for UI drawing).
    pub fn sample(self, t: f32) -> [u8; 3] {
        self.sample_f32(t).map(|v| (v * 255.0 + 0.5) as u8)
    }
}

/// Rows of the lookup texture: the built-in maps, then the slots for loaded ones.
pub const LUT_ROWS: usize = Colormap::ALL.len() + MAX_CUSTOM;

/// All colormaps stacked as rows of an RGBA8 image (`LUT_WIDTH` x `LUT_ROWS`); loaded slots start grey.
pub fn lut_rgba8() -> Vec<u8> {
    let mut data = Vec::with_capacity(LUT_WIDTH * LUT_ROWS * 4);
    for cm in Colormap::ALL {
        for i in 0..LUT_WIDTH {
            let [r, g, b] = cm.sample(i as f32 / (LUT_WIDTH - 1) as f32);
            data.extend_from_slice(&[r, g, b, 255]);
        }
    }
    data.resize(LUT_WIDTH * LUT_ROWS * 4, 128);
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [u8; 3], b: [u8; 3], tol: i32) -> bool {
        (0..3).all(|i| (a[i] as i32 - b[i] as i32).abs() <= tol)
    }

    #[test]
    fn endpoints_match_reference_colormaps() {
        // Reference endpoints: viridis #440154 -> #fde725, plasma #0d0887 -> #f0f921,
        // inferno #000004 -> #fcffa4, turbo #30123b -> #7a0403 (turbo is a coarse polynomial fit,
        // so its tolerance is wider).
        assert!(close(Colormap::Viridis.sample(0.0), [0x44, 0x01, 0x54], 12), "{:?}", Colormap::Viridis.sample(0.0));
        assert!(close(Colormap::Viridis.sample(1.0), [0xfd, 0xe7, 0x25], 12), "{:?}", Colormap::Viridis.sample(1.0));
        assert!(close(Colormap::Plasma.sample(0.0), [0x0d, 0x08, 0x87], 16), "{:?}", Colormap::Plasma.sample(0.0));
        assert!(close(Colormap::Plasma.sample(1.0), [0xf0, 0xf9, 0x21], 16), "{:?}", Colormap::Plasma.sample(1.0));
        assert!(close(Colormap::Inferno.sample(0.0), [0x00, 0x00, 0x04], 12), "{:?}", Colormap::Inferno.sample(0.0));
        assert!(close(Colormap::Inferno.sample(1.0), [0xfc, 0xff, 0xa4], 16), "{:?}", Colormap::Inferno.sample(1.0));
        assert!(close(Colormap::Turbo.sample(0.0), [0x30, 0x12, 0x3b], 40), "{:?}", Colormap::Turbo.sample(0.0));
        assert!(close(Colormap::Turbo.sample(1.0), [0x7a, 0x04, 0x03], 40), "{:?}", Colormap::Turbo.sample(1.0));
        // viridis midpoint is the well-known teal #21918c
        assert!(close(Colormap::Viridis.sample(0.5), [0x21, 0x91, 0x8c], 12), "{:?}", Colormap::Viridis.sample(0.5));
    }

    #[test]
    fn out_of_range_and_nan_are_clamped() {
        for cm in Colormap::ALL {
            assert_eq!(cm.sample(-5.0), cm.sample(0.0));
            assert_eq!(cm.sample(9.0), cm.sample(1.0));
            let _ = cm.sample(f32::NAN);
        }
        assert_eq!(Colormap::Grayscale.sample(0.5), [128, 128, 128]);
    }

    #[test]
    fn lut_has_one_row_per_colormap() {
        assert_eq!(lut_rgba8().len(), LUT_WIDTH * LUT_ROWS * 4);
        assert_eq!(Colormap::Custom(0).index() as usize, Colormap::ALL.len());
    }

    #[test]
    fn diverging_maps_run_dark_light_dark_and_stops_interpolate() {
        for cm in [Colormap::RdBu, Colormap::Spectral, Colormap::BrBG] {
            assert_ne!(cm.sample(0.0), cm.sample(1.0), "{cm:?}");
        }
        assert_eq!(Colormap::RdBu.sample(0.0), [0x67, 0x00, 0x1f]);
        assert_eq!(Colormap::RdBu.sample(1.0), [0x05, 0x30, 0x61]);
        assert_eq!(Colormap::RdBu.sample(0.5), [0xf7, 0xf7, 0xf7], "light middle");
        assert_eq!(sample_stops(&[[0, 0, 0], [200, 100, 50]], 0.5), [100, 50, 25]);
    }

    #[test]
    fn kingfisher_is_balanced_around_a_light_middle() {
        // Brightness as the eye weighs it: rising to the middle, then falling, and alike at equal distances.
        let light = |t: f32| {
            let [r, g, b] = Colormap::Kingfisher.sample_f32(t).map(|v| v.powf(2.2));
            (0.2126 * r + 0.7152 * g + 0.0722 * b).cbrt()
        };
        for i in 0..6 {
            let (a, b) = (i as f32 / 12.0, (i + 1) as f32 / 12.0);
            assert!(light(b) > light(a) && light(1.0 - b) > light(1.0 - a), "step {i}");
            assert!((light(a) - light(1.0 - a)).abs() < 0.03, "sides differ at {a}");
        }
    }

    #[test]
    fn colormap_files_parse_in_several_layouts() {
        let rgb01 = parse_colormap("r g b\n0 0 0\n1 0.5 0\n").unwrap();
        assert_eq!(rgb01.len(), LUT_WIDTH);
        assert_eq!(rgb01[0], [0, 0, 0]);
        assert_eq!(rgb01[LUT_WIDTH - 1], [255, 128, 0]);
        let csv255 = parse_colormap("255,0,0\n0,0,255\n").unwrap();
        assert_eq!((csv255[0], csv255[LUT_WIDTH - 1]), ([255, 0, 0], [0, 0, 255]));
        let hex = parse_colormap("#ff0000\n# 00ff00\n#0000ff\n").unwrap();
        assert_eq!((hex[0], hex[LUT_WIDTH / 2 - 1].map(|v| v > 100), hex[LUT_WIDTH - 1]), ([255, 0, 0], [false, true, false], [0, 0, 255]));
        let indexed = parse_colormap("0 10 20 30\n1 40 50 60\n").unwrap();
        assert_eq!((indexed[0], indexed[LUT_WIDTH - 1]), ([10, 20, 30], [40, 50, 60]));
        assert!(parse_colormap("1 2 3\n").is_err(), "one colour is not a map");
        assert!(parse_colormap("hello\nworld\n").is_err());
        assert!(parse_colormap("1 -2 3\n4 5 6\n").is_err());
    }
}
