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
    // `--only a,b,c` reads just those attributes of the files that follow; `--every N` and `--spaced N` only part of the points or cells.
    let mut select = kf_io::Select::all();
    let mut files = vec![];
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--only" {
            select = kf_io::Select::only(args.next().unwrap_or_default().split(',').map(String::from));
        } else if a == "--every" || a == "--spaced" {
            let n = args.next().and_then(|n| n.parse().ok()).unwrap_or(1);
            let thin = if a == "--every" { kf_io::Thin::Every(n) } else { kf_io::Thin::Spaced(n) };
            select = select.with_subset(kf_io::Subset::new(None, thin));
        } else {
            files.push(a);
        }
    }
    for p in files {
        let t = std::time::Instant::now();
        match kf_io::load_select(std::path::Path::new(&p), &select) {
            Ok(g) => {
                let loaded = t.elapsed();
                let b = g.bounds();
                let desc = match &g {
                    Geometry::Mesh(m) => format!("mesh: {} verts, {} tris", m.positions.len(), m.indices.len() / 3),
                    Geometry::Points(p) => format!("points: {} (colors: {})", p.positions.len(), p.colors.is_some()),
                };
                if let Geometry::Mesh(m) = &g
                    && std::env::var_os("KF_STATS").is_some()
                    && let Some(v) = &m.volume
                {
                    use kf_core::volume::{HEX, WEDGE, tets_of};
                    let mut total = 0.0f64;
                    for c in 0..v.cell_count() {
                        let (ty, nodes) = v.cell(c).unwrap();
                        let p = |i: usize| v.positions[nodes[i] as usize].as_dvec3();
                        let tets = match ty {
                            HEX => tets_of(HEX),
                            WEDGE => tets_of(WEDGE),
                            _ => tets_of(ty),
                        };
                        total += tets.iter().map(|t| (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).dot(p(t[3]) - p(t[0])) / 6.0).sum::<f64>();
                    }
                    // The volume the surface encloses (divergence theorem), which does not depend on how cells are split.
                    let enclosed: f64 = m
                        .indices
                        .chunks(3)
                        .map(|t| {
                            let q = |i: usize| m.positions[t[i] as usize].as_dvec3();
                            q(0).dot(q(1).cross(q(2))) / 6.0
                        })
                        .sum();
                    println!("  enclosed by the surface: {enclosed:.6}");
                    println!("  volume: {} cells, {} points, total {total:.6}", v.cell_count(), v.positions.len());
                }
                println!("{p}: {desc}; bounds {:?}..{:?}; read in {loaded:.2?}, {} attributes, all {:.2?}", b.min, b.max, g.attrs().len(), t.elapsed());
            }
            Err(e) => println!("{p}: ERROR {e}"),
        }
    }
}
