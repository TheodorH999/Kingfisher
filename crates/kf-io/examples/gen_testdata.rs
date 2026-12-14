//! Dev tool: writes sample STL/PLY/VTK files. Usage: gen_testdata <out_dir> [--parallel-only]
//! With `--parallel-only` only the parallel VTK XML files (`<out_dir>/vtk/parallel` and `<out_dir>/vtk/parallel_series`) are written.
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
    if std::env::args().nth(2).as_deref() == Some("--parallel-only") {
        write_parallel(&d.join("vtk").join("parallel"));
        write_parallel_series(&d.join("vtk").join("parallel_series"));
        return;
    }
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

    // Parallel VTK XML files: a grid in three pieces that share their border points.
    write_parallel(&vtk.join("parallel"));
    write_parallel_series(&vtk.join("parallel_series"));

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

/// A grid of 24 x 12 x 12 cells written as the three pieces of a parallel run (cells 0..8, 8..16 and 16..24 along x; the
/// pieces share the points at their borders), as `.pvti`, `.pvtr` and `.pvts` files with ASCII pieces. The point data
/// `wave` is a function of where a point lies (so shared points agree), the cell data `piece` says which piece a cell
/// belongs to (it shows where the pieces meet).
fn write_parallel(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    for ext in ["vti", "vtr", "vts", "vtu", "vtp"] {
        write_parallel_frame(dir, ext, &format!("wave_{ext}"), 0.0);
    }
}

/// Ten time steps of each kind of parallel file, in a folder of its own per kind (`vti`, `vtr`, `vts`, `vtu`, `vtp`):
/// `wave_0000.pvti` with its pieces `wave_0000_0.vti` and so on, then `wave_0001.pvti`, ... The wave in the data travels
/// along x (and the sheet of the `.vtp` moves with it). `pvd` holds the same for `.pvtu` as a ParaView collection:
/// `run.pvd` lists the index files of the time steps, which lie in `pvd/frames`.
fn write_parallel_series(dir: &Path) {
    const FRAMES: usize = 10;
    for ext in ["vti", "vtr", "vts", "vtu", "vtp"] {
        let sub = dir.join(ext);
        std::fs::create_dir_all(&sub).unwrap();
        for f in 0..FRAMES {
            write_parallel_frame(&sub, ext, &format!("wave_{f:04}"), f as f32 * 0.5);
        }
    }
    let frames = dir.join("pvd").join("frames");
    std::fs::create_dir_all(&frames).unwrap();
    let mut pvd = String::from("<?xml version=\"1.0\"?>\n<VTKFile type=\"Collection\" version=\"0.1\" byte_order=\"LittleEndian\">\n  <Collection>\n");
    for f in 0..FRAMES {
        write_parallel_frame(&frames, "vtu", &format!("wave_{f:04}"), f as f32 * 0.5);
        pvd += &format!("    <DataSet timestep=\"{}\" group=\"\" part=\"0\" file=\"frames/wave_{f:04}.pvtu\"/>\n", f as f32 * 0.1);
    }
    pvd += "  </Collection>\n</VTKFile>\n";
    std::fs::write(dir.join("pvd").join("run.pvd"), pvd).unwrap();
}

/// One time step of one kind of parallel file (`only`: its extension), named `name` (`{name}.pvti`, `{name}_0.vti`, ...), the
/// wave in its data at time `t`.
fn write_parallel_frame(dir: &Path, only: &str, name: &str, t: f32) {
    if matches!(only, "vtu" | "vtp") {
        write_parallel_unstructured(dir, only, name, t);
        return;
    }
    const N: [usize; 3] = [24, 12, 12];
    const CUTS: [usize; 4] = [0, 8, 16, 24];
    let numbers = |v: &[f32]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" ");
    // Where the point (i, j, k) of the whole grid lies, for each kind of grid.
    let image = |i: usize, j: usize, k: usize| [i as f32 * 0.5, j as f32 * 0.5, k as f32 * 0.5];
    // Spacing that grows along x and shrinks along z.
    let rectilinear = |i: usize, j: usize, k: usize| [0.02 * (i * i) as f32 + 0.2 * i as f32, j as f32 * 0.5, 6.0 * (1.0 - (1.0 - k as f32 / 12.0).powi(2))];
    // A quarter of a ring, turned about the z axis.
    let structured = |i: usize, j: usize, k: usize| {
        let (angle, radius) = (i as f32 / 24.0 * std::f32::consts::FRAC_PI_2, 4.0 + j as f32 * 0.5);
        [radius * angle.cos(), radius * angle.sin(), k as f32 * 0.5]
    };
    for (kind, ext, at) in [
        ("ImageData", "vti", &image as &dyn Fn(usize, usize, usize) -> [f32; 3]),
        ("RectilinearGrid", "vtr", &rectilinear),
        ("StructuredGrid", "vts", &structured),
    ] {
        if ext != only {
            continue;
        }
        let whole = format!("0 {} 0 {} 0 {}", N[0], N[1], N[2]);
        let mut pvt = format!(
            "<?xml version=\"1.0\"?>\n<VTKFile type=\"P{kind}\" version=\"0.1\" byte_order=\"LittleEndian\">\n  <P{kind} WholeExtent=\"{whole}\" GhostLevel=\"0\"{}>\n    <PPointData Scalars=\"wave\">\n      <PDataArray type=\"Float32\" Name=\"wave\"/>\n    </PPointData>\n    <PCellData Scalars=\"piece\">\n      <PDataArray type=\"Float32\" Name=\"piece\"/>\n    </PCellData>\n",
            if kind == "ImageData" { " Origin=\"0 0 0\" Spacing=\"0.5 0.5 0.5\"" } else { "" }
        );
        for (piece, w) in CUTS.windows(2).enumerate() {
            let (lo, hi) = (w[0], w[1]);
            let extent = format!("{lo} {hi} 0 {} 0 {}", N[1], N[2]);
            // x runs fastest, then y, then z.
            let points: Vec<[f32; 3]> =
                (0..=N[2]).flat_map(|k| (0..=N[1]).flat_map(move |j| (lo..=hi).map(move |i| (i, j, k)))).map(|(i, j, k)| at(i, j, k)).collect();
            let wave: Vec<f32> = points.iter().map(|p| (p[0] * 0.8 - 0.6 * t).sin() * (p[1] * 0.9).cos() + p[2] * 0.2).collect();
            let cells = (hi - lo) * N[1] * N[2];
            let marks = vec![piece as f32; cells];
            let mut xml = format!("<?xml version=\"1.0\"?>\n<VTKFile type=\"{kind}\" version=\"0.1\" byte_order=\"LittleEndian\">\n");
            let head = match kind {
                "ImageData" => format!("  <ImageData WholeExtent=\"{whole}\" Origin=\"0 0 0\" Spacing=\"0.5 0.5 0.5\">\n"),
                _ => format!("  <{kind} WholeExtent=\"{whole}\">\n"),
            };
            xml += &head;
            xml += &format!("    <Piece Extent=\"{extent}\">\n");
            xml += &format!(
                "      <PointData Scalars=\"wave\">\n        <DataArray type=\"Float32\" Name=\"wave\" format=\"ascii\">{}</DataArray>\n      </PointData>\n",
                numbers(&wave)
            );
            xml += &format!(
                "      <CellData Scalars=\"piece\">\n        <DataArray type=\"Float32\" Name=\"piece\" format=\"ascii\">{}</DataArray>\n      </CellData>\n",
                numbers(&marks)
            );
            match kind {
                "RectilinearGrid" => {
                    let xs: Vec<f32> = (lo..=hi).map(|i| at(i, 0, 0)[0]).collect();
                    let ys: Vec<f32> = (0..=N[1]).map(|j| at(0, j, 0)[1]).collect();
                    let zs: Vec<f32> = (0..=N[2]).map(|k| at(0, 0, k)[2]).collect();
                    xml += "      <Coordinates>\n";
                    for v in [&xs, &ys, &zs] {
                        xml += &format!("        <DataArray type=\"Float32\" format=\"ascii\">{}</DataArray>\n", numbers(v));
                    }
                    xml += "      </Coordinates>\n";
                }
                "StructuredGrid" => {
                    let flat: Vec<f32> = points.iter().flatten().copied().collect();
                    xml += &format!(
                        "      <Points>\n        <DataArray type=\"Float32\" NumberOfComponents=\"3\" format=\"ascii\">{}</DataArray>\n      </Points>\n",
                        numbers(&flat)
                    );
                }
                _ => {}
            }
            xml += &format!("    </Piece>\n  </{kind}>\n</VTKFile>\n");
            std::fs::write(dir.join(format!("{name}_{piece}.{ext}")), xml).unwrap();
            pvt += &format!("    <Piece Extent=\"{extent}\" Source=\"{name}_{piece}.{ext}\"/>\n");
        }
        pvt += &format!("  </P{kind}>\n</VTKFile>\n");
        std::fs::write(dir.join(format!("{name}.p{ext}")), pvt).unwrap();
    }
}

/// `wave_vtu.pvtu` (tetrahedra, 24 x 12 x 12 boxes cut into 6 each) and `wave_vtp.pvtp` (a wavy sheet of 48 x 24 squares cut into
/// 2 triangles each), each in three pieces along x. As a parallel run writes them, every piece has the points it needs
/// of its own, so the points where pieces meet are there twice and are welded when the file is read. The point data
/// `wave` depends on where a point lies; the cell data `piece` is the number of the piece.
fn write_parallel_unstructured(dir: &Path, only: &str, name: &str, t: f32) {
    let numbers = |v: &[f32]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" ");
    let ints = |v: &[u32]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" ");
    let wave = |p: [f32; 3]| (p[0] * 0.8 - 0.6 * t).sin() * (p[1] * 0.9).cos() + p[2] * 0.2;
    // One piece: points, point data, cells (connectivity, ends, type) and the cell data.
    let piece = |kind: &str, points: &[[f32; 3]], conn: &[u32], width: u32, ty: u32, piece: usize| {
        let cells = conn.len() as u32 / width;
        let values: Vec<f32> = points.iter().map(|p| wave(*p)).collect();
        let flat: Vec<f32> = points.iter().flatten().copied().collect();
        let ends: Vec<u32> = (1..=cells).map(|c| c * width).collect();
        let (group, extra) = if kind == "PolyData" {
            ("Polys", format!(" NumberOfVerts=\"0\" NumberOfLines=\"0\" NumberOfStrips=\"0\" NumberOfPolys=\"{cells}\""))
        } else {
            ("Cells", format!(" NumberOfCells=\"{cells}\""))
        };
        let mut xml = format!(
            "<?xml version=\"1.0\"?>\n<VTKFile type=\"{kind}\" version=\"0.1\" byte_order=\"LittleEndian\">\n  <{kind}>\n    <Piece NumberOfPoints=\"{}\"{extra}>\n",
            points.len()
        );
        xml += &format!(
            "      <PointData Scalars=\"wave\">\n        <DataArray type=\"Float32\" Name=\"wave\" format=\"ascii\">{}</DataArray>\n      </PointData>\n",
            numbers(&values)
        );
        xml += &format!(
            "      <CellData Scalars=\"piece\">\n        <DataArray type=\"Float32\" Name=\"piece\" format=\"ascii\">{}</DataArray>\n      </CellData>\n",
            numbers(&vec![piece as f32; cells as usize])
        );
        xml += &format!(
            "      <Points>\n        <DataArray type=\"Float32\" NumberOfComponents=\"3\" format=\"ascii\">{}</DataArray>\n      </Points>\n",
            numbers(&flat)
        );
        xml += &format!("      <{group}>\n        <DataArray type=\"Int32\" Name=\"connectivity\" format=\"ascii\">{}</DataArray>\n", ints(conn));
        xml += &format!("        <DataArray type=\"Int32\" Name=\"offsets\" format=\"ascii\">{}</DataArray>\n", ints(&ends));
        if kind != "PolyData" {
            xml +=
                &format!("        <DataArray type=\"UInt8\" Name=\"types\" format=\"ascii\">{}</DataArray>\n", vec![ty.to_string(); cells as usize].join(" "));
        }
        xml += &format!("      </{group}>\n    </Piece>\n  </{kind}>\n</VTKFile>\n");
        xml
    };
    let index = |kind: &str, files: &[String]| {
        let mut xml = format!(
            "<?xml version=\"1.0\"?>\n<VTKFile type=\"P{kind}\" version=\"0.1\" byte_order=\"LittleEndian\">\n  <P{kind} GhostLevel=\"0\">\n    <PPointData Scalars=\"wave\">\n      <PDataArray type=\"Float32\" Name=\"wave\"/>\n    </PPointData>\n    <PCellData Scalars=\"piece\">\n      <PDataArray type=\"Float32\" Name=\"piece\"/>\n    </PCellData>\n    <PPoints>\n      <PDataArray type=\"Float32\" NumberOfComponents=\"3\"/>\n    </PPoints>\n"
        );
        for f in files {
            xml += &format!("    <Piece Source=\"{f}\"/>\n");
        }
        xml + &format!("  </P{kind}>\n</VTKFile>\n")
    };
    const CUTS: [usize; 4] = [0, 8, 16, 24];

    if only == "vtu" {
        // Tetrahedra: the points of x = lo..=hi, x running fastest; each box is cut into 6 around its diagonal from corner 0 to 6.
        let (ny, nz) = (12usize, 12usize);
        let mut files = vec![];
        for (n, w) in CUTS.windows(2).enumerate() {
            let (lo, hi) = (w[0], w[1]);
            let nx = hi - lo;
            let at = |i: usize, j: usize, k: usize| (i + (nx + 1) * (j + (ny + 1) * k)) as u32;
            let points: Vec<[f32; 3]> =
                (0..=nz).flat_map(|k| (0..=ny).flat_map(move |j| (0..=nx).map(move |i| [(lo + i) as f32 * 0.5, j as f32 * 0.5, k as f32 * 0.5]))).collect();
            let mut conn = vec![];
            for k in 0..nz {
                for j in 0..ny {
                    for i in 0..nx {
                        let c = [
                            at(i, j, k),
                            at(i + 1, j, k),
                            at(i + 1, j + 1, k),
                            at(i, j + 1, k),
                            at(i, j, k + 1),
                            at(i + 1, j, k + 1),
                            at(i + 1, j + 1, k + 1),
                            at(i, j + 1, k + 1),
                        ];
                        for t in [[0, 1, 2, 6], [0, 2, 3, 6], [0, 3, 7, 6], [0, 7, 4, 6], [0, 4, 5, 6], [0, 5, 1, 6]] {
                            conn.extend(t.map(|v| c[v]));
                        }
                    }
                }
            }
            let file = format!("{name}_{n}.vtu");
            std::fs::write(dir.join(&file), piece("UnstructuredGrid", &points, &conn, 4, 10, n)).unwrap();
            files.push(file);
        }
        std::fs::write(dir.join(format!("{name}.pvtu")), index("UnstructuredGrid", &files)).unwrap();
    }

    if only == "vtp" {
        // A sheet: z follows a wave over x and y; the squares are cut into two triangles.
        let ny = 24usize;
        let cuts = [0usize, 16, 32, 48];
        let mut files = vec![];
        for (n, w) in cuts.windows(2).enumerate() {
            let (lo, hi) = (w[0], w[1]);
            let nx = hi - lo;
            let at = |i: usize, j: usize| (i + (nx + 1) * j) as u32;
            let height = |x: f32, y: f32| 0.8 * (x * 0.5 - 0.5 * t).sin() * (y * 0.6).cos();
            let points: Vec<[f32; 3]> = (0..=ny)
                .flat_map(|j| {
                    (0..=nx).map(move |i| {
                        let (x, y) = ((lo + i) as f32 * 0.25, j as f32 * 0.25);
                        [x, y, height(x, y)]
                    })
                })
                .collect();
            let mut conn = vec![];
            for j in 0..ny {
                for i in 0..nx {
                    conn.extend([at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
                }
            }
            let file = format!("{name}_{n}.vtp");
            std::fs::write(dir.join(&file), piece("PolyData", &points, &conn, 3, 5, n)).unwrap();
            files.push(file);
        }
        std::fs::write(dir.join(format!("{name}.pvtp")), index("PolyData", &files)).unwrap();
    }
}
