//! Dev tool: writes sample STL/PLY files. Usage: gen_testdata <out_dir>
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn gauss(&mut self) -> f32 {
        (0..4).map(|_| self.next()).sum::<f32>() - 2.0
    }
}

fn torus(nu: usize, nv: usize) -> Vec<[f32; 3]> {
    let (rr, r) = (2.0f32, 0.7f32);
    let p = |i: usize, j: usize| {
        let (u, v) = ((i % nu) as f32 / nu as f32 * std::f32::consts::TAU, (j % nv) as f32 / nv as f32 * std::f32::consts::TAU);
        [(rr + r * v.cos()) * u.cos(), (rr + r * v.cos()) * u.sin(), r * v.sin()]
    };
    let mut tris = vec![];
    for i in 0..nu {
        for j in 0..nv {
            let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
            tris.extend([a, b, c, a, c, d]);
        }
    }
    tris
}

fn normal(t: &[[f32; 3]]) -> [f32; 3] {
    let (u, v) = ([t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]], [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]]);
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
    [n[0] / l, n[1] / l, n[2] / l]
}

/// Legacy VTK (binary, big-endian) unstructured grid of the unit cube split into `n`^3 cells, as
/// hexahedra or as tetrahedra (six per cell, in a conforming split), with point and cell data.
fn write_vtk_cube(path: &Path, n: usize, tets: bool) {
    let m = n + 1;
    let id = |i: usize, j: usize, k: usize| (i + m * (j + m * k)) as i32;
    let pos = |i: usize, j: usize, k: usize| [i as f32 / n as f32, j as f32 / n as f32, k as f32 / n as f32];
    let mut points = Vec::with_capacity(m * m * m);
    for k in 0..m {
        for j in 0..m {
            for i in 0..m {
                points.push(pos(i, j, k));
            }
        }
    }
    // (cells as point-index lists, plus the cell's grid position for the cell data)
    let mut cells: Vec<Vec<i32>> = vec![];
    let mut cell_ijk: Vec<[usize; 3]> = vec![];
    const PERMS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
    for k in 0..n {
        for j in 0..n {
            for i in 0..n {
                let c = |d: [usize; 3]| id(i + d[0], j + d[1], k + d[2]);
                if tets {
                    for perm in PERMS {
                        // A path along the three axes from the cell's lowest to its highest corner.
                        let mut d = [0usize; 3];
                        let mut t = vec![c(d)];
                        for a in perm {
                            d[a] = 1;
                            t.push(c(d));
                        }
                        // Positive volume.
                        let q = |v: i32| points[v as usize];
                        let (a, b, cc, e) = (q(t[0]), q(t[1]), q(t[2]), q(t[3]));
                        let (u, v, w) =
                            ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [cc[0] - a[0], cc[1] - a[1], cc[2] - a[2]], [e[0] - a[0], e[1] - a[1], e[2] - a[2]]);
                        let vol = u[0] * (v[1] * w[2] - v[2] * w[1]) - u[1] * (v[0] * w[2] - v[2] * w[0]) + u[2] * (v[0] * w[1] - v[1] * w[0]);
                        if vol < 0.0 {
                            t.swap(2, 3);
                        }
                        cells.push(t);
                        cell_ijk.push([i, j, k]);
                    }
                } else {
                    cells.push(vec![c([0, 0, 0]), c([1, 0, 0]), c([1, 1, 0]), c([0, 1, 0]), c([0, 0, 1]), c([1, 0, 1]), c([1, 1, 1]), c([0, 1, 1])]);
                    cell_ijk.push([i, j, k]);
                }
            }
        }
    }
    let mut w = BufWriter::new(File::create(path).unwrap());
    let kind = if tets { "tetrahedra" } else { "hexahedra" };
    write!(
        w,
        "# vtk DataFile Version 3.0\nKingfisher test grid: {n}x{n}x{n} cube of {kind}\nBINARY\nDATASET UNSTRUCTURED_GRID\nPOINTS {} float\n",
        points.len()
    )
    .unwrap();
    for p in &points {
        for v in p {
            w.write_all(&v.to_be_bytes()).unwrap();
        }
    }
    let per = if tets { 4 } else { 8 };
    write!(w, "\nCELLS {} {}\n", cells.len(), cells.len() * (per + 1)).unwrap();
    for c in &cells {
        w.write_all(&(per as i32).to_be_bytes()).unwrap();
        for v in c {
            w.write_all(&v.to_be_bytes()).unwrap();
        }
    }
    write!(w, "\nCELL_TYPES {}\n", cells.len()).unwrap();
    let ty: i32 = if tets { 10 } else { 12 };
    for _ in &cells {
        w.write_all(&ty.to_be_bytes()).unwrap();
    }
    let floats = |w: &mut BufWriter<File>, v: &mut dyn Iterator<Item = f32>| {
        for x in v {
            w.write_all(&x.to_be_bytes()).unwrap();
        }
        w.write_all(b"\n").unwrap();
    };
    let centre = |p: [f32; 3]| [p[0] - 0.5, p[1] - 0.5, p[2] - 0.5];
    write!(w, "\nPOINT_DATA {}\nSCALARS radius float 1\nLOOKUP_TABLE default\n", points.len()).unwrap();
    floats(
        &mut w,
        &mut points.iter().map(|&p| {
            let c = centre(p);
            (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt()
        }),
    );
    write!(w, "SCALARS wave float 1\nLOOKUP_TABLE default\n").unwrap();
    floats(&mut w, &mut points.iter().map(|p| (p[0] * 6.0).sin() * (p[1] * 6.0).cos() + p[2]));
    write!(w, "SCALARS height float 1\nLOOKUP_TABLE default\n").unwrap();
    floats(&mut w, &mut points.iter().map(|p| p[2]));
    writeln!(w, "VECTORS swirl float").unwrap();
    floats(
        &mut w,
        &mut points.iter().flat_map(|&p| {
            let c = centre(p);
            [-c[1], c[0], 0.3 * (p[2] - 0.5)]
        }),
    );
    write!(w, "\nCELL_DATA {}\nSCALARS checker float 1\nLOOKUP_TABLE default\n", cells.len()).unwrap();
    floats(&mut w, &mut cell_ijk.iter().map(|c| ((c[0] + c[1] + c[2]) % 2) as f32));
    write!(w, "SCALARS cell_index float 1\nLOOKUP_TABLE default\n").unwrap();
    floats(&mut w, &mut (0..cells.len()).map(|i| i as f32));
    write!(w, "SCALARS layer int 1\nLOOKUP_TABLE default\n").unwrap();
    for c in &cell_ijk {
        w.write_all(&(c[2] as i32).to_be_bytes()).unwrap();
    }
    w.write_all(b"\n").unwrap();
}

fn write_ply_points(path: &Path, pts: &[[f32; 3]], cols: Option<&[[u8; 3]]>, fmt: &str, attrs: &[(&str, Vec<f32>)]) {
    let mut w = BufWriter::new(File::create(path).unwrap());
    let c = if cols.is_some() { "property uchar red\nproperty uchar green\nproperty uchar blue\n" } else { "" };
    let extra: String = attrs.iter().map(|(n, _)| format!("property float {n}\n")).collect();
    write!(w, "ply\nformat {fmt} 1.0\nelement vertex {}\nproperty float x\nproperty float y\nproperty float z\n{c}{extra}end_header\n", pts.len()).unwrap();
    for (i, p) in pts.iter().enumerate() {
        match fmt {
            "ascii" => {
                write!(w, "{} {} {}", p[0], p[1], p[2]).unwrap();
                if let Some(c) = cols {
                    write!(w, " {} {} {}", c[i][0], c[i][1], c[i][2]).unwrap();
                }
                for (_, v) in attrs {
                    write!(w, " {}", v[i]).unwrap();
                }
                writeln!(w).unwrap();
            }
            _ => {
                for v in p {
                    w.write_all(&if fmt == "binary_big_endian" { v.to_be_bytes() } else { v.to_le_bytes() }).unwrap();
                }
                if let Some(c) = cols {
                    w.write_all(&c[i]).unwrap();
                }
                for (_, v) in attrs {
                    w.write_all(&if fmt == "binary_big_endian" { v[i].to_be_bytes() } else { v[i].to_le_bytes() }).unwrap();
                }
            }
        }
    }
}

fn main() {
    let dir = std::env::args().nth(1).expect("out dir");
    let d = Path::new(&dir);
    std::fs::create_dir_all(d).unwrap();
    let tris = torus(120, 60);

    // Binary STL (triangle soup).
    let mut w = BufWriter::new(File::create(d.join("torus_bin.stl")).unwrap());
    w.write_all(&[0u8; 80]).unwrap();
    w.write_all(&(tris.len() as u32 / 3).to_le_bytes()).unwrap();
    for t in tris.chunks(3) {
        for v in normal(t) {
            w.write_all(&v.to_le_bytes()).unwrap();
        }
        for p in t {
            for v in p {
                w.write_all(&v.to_le_bytes()).unwrap();
            }
        }
        w.write_all(&[0, 0]).unwrap();
    }
    drop(w);

    // ASCII STL (small).
    let mut w = BufWriter::new(File::create(d.join("tri_ascii.stl")).unwrap());
    writeln!(w, "solid t").unwrap();
    for t in tris.chunks(3).take(500) {
        let n = normal(t);
        writeln!(w, "facet normal {} {} {}\n outer loop", n[0], n[1], n[2]).unwrap();
        for p in t {
            writeln!(w, "  vertex {} {} {}", p[0], p[1], p[2]).unwrap();
        }
        writeln!(w, " endloop\nendfacet").unwrap();
    }
    writeln!(w, "endsolid t").unwrap();
    drop(w);

    // Indexed quad mesh as binary PLY.
    let (nu, nv) = (120usize, 60usize);
    let verts: Vec<[f32; 3]> = (0..nu * nv)
        .map(|k| {
            let (i, j) = (k / nv, k % nv);
            torus_pt(i, j, nu, nv)
        })
        .collect();
    let mut w = BufWriter::new(File::create(d.join("torus_quads.ply")).unwrap());
    write!(w, "ply\nformat binary_little_endian 1.0\nelement vertex {}\nproperty float x\nproperty float y\nproperty float z\nproperty float phi\nelement face {}\nproperty list uchar int vertex_indices\nend_header\n", verts.len(), nu * nv).unwrap();
    for (k, p) in verts.iter().enumerate() {
        for v in p {
            w.write_all(&v.to_le_bytes()).unwrap();
        }
        w.write_all(&((k / nv) as f32 / nu as f32 * 360.0).to_le_bytes()).unwrap();
    }
    for i in 0..nu {
        for j in 0..nv {
            w.write_all(&[4]).unwrap();
            for (a, b) in [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)] {
                w.write_all(&(((a % nu) * nv + (b % nv)) as i32).to_le_bytes()).unwrap();
            }
        }
    }
    drop(w);

    // Small colored sphere clouds, ascii + big-endian.
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let sphere: Vec<[f32; 3]> = (0..2000)
        .map(|_| {
            let v = [rng.gauss(), rng.gauss(), rng.gauss()];
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
            [v[0] / l * 3.0, v[1] / l * 3.0, v[2] / l * 3.0]
        })
        .collect();
    let cols: Vec<[u8; 3]> = sphere
        .iter()
        .map(|p| [((p[0] / 3.0 * 0.5 + 0.5) * 255.0) as u8, ((p[1] / 3.0 * 0.5 + 0.5) * 255.0) as u8, ((p[2] / 3.0 * 0.5 + 0.5) * 255.0) as u8])
        .collect();
    write_ply_points(&d.join("sphere_ascii.ply"), &sphere, Some(&cols), "ascii", &[]);
    write_ply_points(&d.join("sphere_be.ply"), &sphere, Some(&cols), "binary_big_endian", &[]);

    sequences(d, std::env::args().any(|a| a == "--big"));

    // Static cloud with a scalar field: temperature = z.
    let temp: Vec<f32> = sphere.iter().map(|p| p[2] * 10.0 + 20.0).collect();
    write_ply_points(&d.join("sphere_scalar.ply"), &sphere, None, "binary_little_endian", &[("temperature", temp)]);

    // 10M terrain-like cloud.
    let n = 10_000_000;
    let pts: Vec<[f32; 3]> = (0..n)
        .map(|_| {
            let (x, y) = (rng.next() * 100.0 - 50.0, rng.next() * 100.0 - 50.0);
            [x, y, 3.0 * (x * 0.15).sin() * (y * 0.12).cos() + 0.4 * rng.gauss()]
        })
        .collect();
    write_ply_points(&d.join("terrain_10M.ply"), &pts, None, "binary_little_endian", &[]);
    let cols: Vec<[u8; 3]> = pts
        .iter()
        .map(|p| {
            let t = ((p[2] + 4.0) * 30.0).clamp(0.0, 255.0) as u8;
            [t, 120, 255 - t]
        })
        .collect();
    write_ply_points(&d.join("terrain_10M_rgb.ply"), &pts, Some(&cols), "binary_little_endian", &[]);
}

fn torus_pt(i: usize, j: usize, nu: usize, nv: usize) -> [f32; 3] {
    let (rr, r) = (2.0f32, 0.7f32);
    let (u, v) = (i as f32 / nu as f32 * std::f32::consts::TAU, j as f32 / nv as f32 * std::f32::consts::TAU);
    [(rr + r * v.cos()) * u.cos(), (rr + r * v.cos()) * u.sin(), r * v.sin()]
}

/// Animated sequences: only positions change between frames.
fn sequences(d: &Path, big: bool) {
    // 60 frames of a travelling wave over a 500x400 grid (200k points).
    let wave = d.join("wave");
    std::fs::create_dir_all(&wave).unwrap();
    for f in 0..60 {
        let t = f as f32 * 0.2;
        let pts: Vec<[f32; 3]> = (0..500 * 400)
            .map(|k| {
                let (i, j) = ((k % 500) as f32, (k / 500) as f32);
                let (x, y) = (i * 0.1 - 25.0, j * 0.1 - 20.0);
                [x, y, 2.0 * (0.4 * x - t).sin() * (0.3 * y).cos()]
            })
            .collect();
        write_ply_points(&wave.join(format!("wave_{f:04}.ply")), &pts, None, "binary_little_endian", &[]);
    }

    // 40 frames of a twisting torus as binary STL triangle soup.
    let twist = d.join("twist");
    std::fs::create_dir_all(&twist).unwrap();
    let (nu, nv) = (120usize, 60usize);
    for f in 0..40 {
        let t = f as f32 / 40.0 * std::f32::consts::TAU;
        let p = |i: usize, j: usize| {
            let (u, v) = ((i % nu) as f32 / nu as f32 * std::f32::consts::TAU, (j % nv) as f32 / nv as f32 * std::f32::consts::TAU);
            let rr = 2.0 + 0.5 * (3.0 * u + t).sin();
            let r = 0.6 + 0.2 * (2.0 * u - t).cos();
            [(rr + r * v.cos()) * u.cos(), (rr + r * v.cos()) * u.sin(), r * v.sin() + 0.4 * (u + t).sin()]
        };
        let mut tris = vec![];
        for i in 0..nu {
            for j in 0..nv {
                let (a, b, c, e) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
                tris.extend([a, b, c, a, c, e]);
            }
        }
        let mut w = BufWriter::new(File::create(twist.join(format!("twist_{f:03}.stl"))).unwrap());
        w.write_all(&[0u8; 80]).unwrap();
        w.write_all(&(tris.len() as u32 / 3).to_le_bytes()).unwrap();
        for t in tris.chunks(3) {
            for v in normal(t) {
                w.write_all(&v.to_le_bytes()).unwrap();
            }
            for p in t {
                for v in p {
                    w.write_all(&v.to_le_bytes()).unwrap();
                }
            }
            w.write_all(&[0, 0]).unwrap();
        }
    }

    // Particle sequence with a changing point count: 1 point, then growing, one empty frame.
    let parts = d.join("particles");
    std::fs::create_dir_all(&parts).unwrap();
    let mut rng = Rng(0x2545F4914F6CDD1D);
    for f in 1..=10usize {
        let n = match f {
            1 => 1,
            6 => 0,
            _ => 1000 * (f - 1) + 11,
        };
        let pts: Vec<[f32; 3]> = (0..n).map(|_| [rng.gauss() * f as f32, rng.gauss() * f as f32, rng.next() * f as f32]).collect();
        let speed: Vec<f32> = pts.iter().map(|p| (p[0] * p[0] + p[1] * p[1]).sqrt() * 0.5 + f as f32).collect();
        let age: Vec<f32> = (0..n).map(|k| (k % 50) as f32).collect();
        write_ply_points(&parts.join(format!("particles_{f:04}.ply")), &pts, None, "binary_little_endian", &[("speed", speed), ("age", age)]);
    }

    // Legacy VTK volume meshes: a hexahedron and a tetrahedron grid at three resolutions.
    let vtk = d.join("vtk");
    std::fs::create_dir_all(&vtk).unwrap();
    for n in [1usize, 10, 100] {
        write_vtk_cube(&vtk.join(format!("hex_{n}x{n}x{n}.vtk")), n, false);
        write_vtk_cube(&vtk.join(format!("tet_{n}x{n}x{n}.vtk")), n, true);
    }

    // Optional: 6 frames of 10M points (stress test for cache and eviction).
    if big {
        let dir = d.join("big");
        std::fs::create_dir_all(&dir).unwrap();
        let mut rng = Rng(0xD1B54A32D192ED03);
        let base: Vec<[f32; 2]> = (0..10_000_000).map(|_| [rng.next() * 100.0 - 50.0, rng.next() * 100.0 - 50.0]).collect();
        for f in 0..6 {
            let t = f as f32 * 0.5;
            let pts: Vec<[f32; 3]> = base.iter().map(|&[x, y]| [x, y, 3.0 * (x * 0.15 - t).sin() * (y * 0.12).cos()]).collect();
            write_ply_points(&dir.join(format!("cloud_{f:04}.ply")), &pts, None, "binary_little_endian", &[]);
        }
    }
}
