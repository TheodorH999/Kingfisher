#![no_main]
//! Reading only some of what a file has: the first bytes choose the format, which points or cells are read (every Nth, one
//! in N spread out, a box) and which attributes; the rest is the file.
mod common;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((head, rest)) = data.split_at_checked(3) else { return };
    let ext = ["ply", "vtk", "vtu", "vtp", "msh", "su2", "stl", "obj"][head[0] as usize % 8];
    let n = 1 + (head[1] >> 2) as u32 * if head[1] & 0x80 != 0 { 1000 } else { 1 };
    let thin = match head[1] & 3 {
        0 => kf_io::Thin::All,
        1 => kf_io::Thin::Every(n),
        _ => kf_io::Thin::Spaced(n),
    };
    let (region, body) = if head[2] & 1 != 0 && rest.len() >= 6 {
        let v = |i: usize| rest[i] as i8 as f32 / 2.0;
        let (a, b) = (glam::Vec3::new(v(0), v(1), v(2)), glam::Vec3::new(v(3), v(4), v(5)));
        (Some([a.min(b), a.max(b)]), &rest[6..])
    } else {
        (None, rest)
    };
    let names = ["a", "b", "c", "v", "v_x", "u"];
    let select = if head[2] & 2 != 0 {
        kf_io::Select::only(names.iter().enumerate().filter(|(i, _)| head[2] >> (2 + i) & 1 != 0).map(|(_, n)| n.to_string()))
    } else {
        kf_io::Select::all()
    };
    let select = select.with_subset(kf_io::Subset::new(region, thin));
    let path = common::scratch().join(format!("f.{ext}"));
    std::fs::write(&path, body).unwrap();
    // (The same subset read twice, as the frames of a sequence do: the second takes what the first chose.)
    let _ = kf_io::load_unguarded_select(&path, &select);
    let _ = kf_io::load_unguarded_select(&path, &select);
    let _ = kf_io::attribute_names(&path);
});
