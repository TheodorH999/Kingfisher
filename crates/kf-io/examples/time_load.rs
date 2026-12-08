//! Dev tool: loads a file and reports the time and size. Usage: time_load <file>
fn main() {
    let path = std::env::args().nth(1).expect("file");
    let t = std::time::Instant::now();
    let g = kf_io::load(std::path::Path::new(&path)).unwrap();
    let kind = match &g {
        kf_core::Geometry::Mesh(m) => format!("{} triangles", m.indices.len() / 3),
        kf_core::Geometry::Points(p) => format!("{} points", p.positions.len()),
    };
    println!("{kind}, {} vertices, {} attributes, {:.2?}", g.positions().len(), g.attrs().len(), t.elapsed());
}
