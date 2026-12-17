//! Dev tool: loads files and prints stats + timing.
use kf_core::Geometry;
fn main() {
    // The limits the program would keep to on this machine (macOS and Linux).
    let total = std::process::Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u64>().ok())
        .unwrap_or(16 << 30);
    kf_io::set_limits(kf_io::Limits::for_memory(total));
    println!("limits: {:?}", kf_io::limits());
    for p in std::env::args().skip(1) {
        let t = std::time::Instant::now();
        match kf_io::load(std::path::Path::new(&p)) {
            Ok(g) => {
                let b = g.bounds();
                let desc = match &g {
                    Geometry::Mesh(m) => format!("mesh: {} verts, {} tris", m.positions.len(), m.indices.len() / 3),
                    Geometry::Points(p) => format!("points: {} (colors: {})", p.positions.len(), p.colors.is_some()),
                };
                println!("{p}: {desc}; bounds {:?}..{:?}; {:.2?}", b.min, b.max, t.elapsed());
            }
            Err(e) => println!("{p}: ERROR {e}"),
        }
    }
}
