//! Dev tool: times the work done on a volume mesh of n x n x n hexahedra (default 100): iso-surface, cell data to points,
//! a slice and a cut by a plane. Usage: time_volume [n] [grid]: with `grid` the cells are kept as the dimensions of a structured grid, not listed.
use glam::Vec3;
use kf_core::volume::HEX;
use kf_core::{Attribute, Volume};
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|n| n.parse().ok()).unwrap_or(100);
    let p = n + 1;
    let mut v = Volume::default();
    for k in 0..p {
        for j in 0..p {
            for i in 0..p {
                Arc::make_mut(&mut v.positions).push(Vec3::new(i as f32, j as f32, k as f32) / n as f32);
            }
        }
    }
    let at = |i: usize, j: usize, k: usize| (i + p * (j + p * k)) as u32;
    for k in 0..n {
        for j in 0..n {
            for i in 0..n {
                Arc::make_mut(&mut v.types).push(HEX);
                Arc::make_mut(&mut v.conn).extend([
                    at(i, j, k),
                    at(i + 1, j, k),
                    at(i + 1, j + 1, k),
                    at(i, j + 1, k),
                    at(i, j, k + 1),
                    at(i + 1, j, k + 1),
                    at(i + 1, j + 1, k + 1),
                    at(i, j + 1, k + 1),
                ]);
            }
        }
    }
    if std::env::args().nth(2).is_some_and(|a| a == "grid") {
        v.conn = Default::default();
        v.grid = Some([p as u32; 3]);
        println!("(kept as a grid)");
    }
    let wave: Vec<f32> = v.positions.iter().map(|q| (q.x * 9.0).sin() * (q.y * 7.0).cos() + q.z).collect();
    v.point_attrs.push(Attribute::new("wave".to_string(), wave.clone()));
    v.point_attrs.push(Attribute::new("other".to_string(), wave.iter().map(|w| w * 2.0).collect()));
    let per_cell: Vec<f32> = (0..v.types.len()).map(|c| (c % 97) as f32).collect();
    println!("{} cells, {} points", v.types.len(), v.positions.len());
    let time = |what: &str, f: &dyn Fn() -> usize| {
        let t = Instant::now();
        let r = f();
        println!("{what:28} {:8.1} ms  ({r})", t.elapsed().as_secs_f64() * 1000.0);
    };
    time("iso, one level", &|| v.iso_surface(&wave, 0.3, None).indices.len() / 3);
    time("iso, a level nothing reaches", &|| v.iso_surface(&wave, 50.0, None).indices.len() / 3);
    time("iso, 3 levels, one by one", &|| [0.1, 0.3, 0.5].iter().map(|l| v.iso_surface(&wave, *l, None).indices.len() / 3).sum());
    time("iso, 3 levels, together", &|| v.iso_surfaces(&wave, &[0.1, 0.3, 0.5], None, &[]).iter().map(|s| s.indices.len() / 3).sum());
    time("cells to points", &|| kf_core::streamline::cells_to_points(&v, &per_cell).len());
    time("slice by a plane", &|| v.slice(&[[0.0, 0.0, 1.0, -0.5]], &[], None).indices.len() / 3);
    time("section by a plane", &|| v.section(&[[0.0, 0.0, 1.0, -0.5]], None).indices.len() / 3);
    time("outer surface", &|| v.surface(None).indices.len() / 3);
    time("quality of the cells", &|| v.quality().edge_ratio.len());
    let q = v.quality();
    time("quality report", &|| q.report().count);
}
