#![no_main]
//! The evenly spread random pick of points: any positions (numbers that are not numbers, huge ones, all the same, a
//! line, a plane) and any N. It must come back in good time with the number asked for, in order, without repeats.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((head, rest)) = data.split_at_checked(2) else { return };
    let one_in = u16::from_le_bytes([head[0], head[1]]) as u32;
    let points: Vec<glam::Vec3> = rest
        .chunks_exact(12)
        .map(|c| {
            let f = |i: usize| f32::from_le_bytes([c[i], c[i + 1], c[i + 2], c[i + 3]]);
            glam::Vec3::new(f(0), f(4), f(8))
        })
        .collect();
    let kept = kf_core::spaced_sample(&points, one_in);
    assert!(kept.windows(2).all(|w| w[0] < w[1]), "ascending, no repeats");
    assert!(kept.iter().all(|&i| (i as usize) < points.len()));
    if one_in > 1 {
        assert_eq!(kept.len(), points.len().div_ceil(one_in as usize));
    } else {
        assert_eq!(kept.len(), points.len());
    }
    // Every Nth is the same kind of thing.
    let every = kf_core::every_nth(points.len(), one_in);
    assert!(every.windows(2).all(|w| w[0] < w[1]));
});
