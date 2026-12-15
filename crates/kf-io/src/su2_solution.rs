//! SU2 solution files: the restart file written as text (`RESTART_ASCII`, `.dat`) and the results written as `.csv`.
//! Both are a table with a header line of the column names, `"PointID","x","y",...`, and a row for each point.
//!
//! A solution is shown on its mesh if there is one: the one `.su2` file next to it (or the one of them that has as many
//! points as the table has rows), whose points the `PointID` column numbers. Without a mesh it is a point cloud at the
//! coordinates in the table. The columns become attributes (`Velocity_x`, `Velocity_y`, ... make a vector); files that
//! differ only in a trailing number make a sequence. The binary restart files are not read.
use crate::LoadError;
use kf_core::{Attribute, Geometry, PointCloud};
use std::path::Path;

fn err<T>(s: impl Into<String>) -> Result<T, LoadError> {
    Err(LoadError::Format(format!("SU2 solution: {}", s.into())))
}

/// The column names of a header line: quoted and separated by commas or blanks.
fn names(line: &str) -> Vec<String> {
    let line = line.trim_start_matches('\u{feff}');
    if line.contains('"') {
        line.split('"').skip(1).step_by(2).map(|n| n.trim().to_string()).collect()
    } else if line.contains(',') {
        line.split(',').map(|n| n.trim().to_string()).collect()
    } else {
        line.split_whitespace().map(str::to_string).collect()
    }
}

/// Whether a column is the number of the point.
fn is_id(name: &str) -> bool {
    matches!(name.to_ascii_lowercase().replace('_', "").as_str(), "pointid" | "globalindex")
}

/// Whether this is a file of the kind: a `.csv` or `.dat` whose first line names a point number column.
pub fn is_solution(path: &Path) -> bool {
    use std::io::Read;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext != "csv" && ext != "dat" {
        return false;
    }
    let mut head = [0u8; 2048];
    let Ok(n) = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)) else { return false };
    let first = String::from_utf8_lossy(&head[..n]);
    let first = first.lines().next().unwrap_or("");
    let cols = names(first);
    cols.len() >= 2 && cols.iter().any(|c| is_id(c))
}

/// The numbers of a row, or `None` if it is not one (the lines that follow the table of a restart file).
fn row(line: &str, comma: bool) -> Option<Vec<f32>> {
    if comma { line.split(',').map(|v| v.trim().parse().ok()).collect() } else { line.split_whitespace().map(|v| v.parse().ok()).collect() }
}

pub fn load(path: &Path) -> Result<Geometry, LoadError> {
    let text = String::from_utf8_lossy(&std::fs::read(path)?).into_owned();
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let Some(header) = lines.next() else { return err("the file is empty") };
    let cols = names(header);
    let comma = !header.contains('\t') && header.contains(',');
    let mut columns: Vec<Vec<f32>> = vec![vec![]; cols.len()];
    for l in lines {
        // (What follows the table, `EXT_ITER= 10` and the like, ends it.)
        let Some(values) = row(l, comma).filter(|v| v.len() == cols.len()) else { break };
        for (c, v) in columns.iter_mut().zip(values) {
            c.push(v);
        }
    }
    let rows = columns.first().map_or(0, Vec::len);
    if rows == 0 {
        return err("the table has no rows");
    }
    let find = |n: &str| cols.iter().position(|c| c.eq_ignore_ascii_case(n));
    let id = cols.iter().position(|c| is_id(c));
    let coordinates = [find("x"), find("y"), find("z")];

    // Which row belongs to each point of a mesh: the one the PointID says, or row by row if the numbers are not a permutation.
    let row_of = |points: usize| -> Option<Vec<usize>> {
        if points != rows {
            return None;
        }
        let Some(id) = id else { return Some((0..rows).collect()) };
        let mut at = vec![usize::MAX; rows];
        for (r, &v) in columns[id].iter().enumerate() {
            let slot = v as usize;
            if v < 0.0 || v.fract() != 0.0 || slot >= rows || at[slot] != usize::MAX {
                return Some((0..rows).collect());
            }
            at[slot] = r;
        }
        Some(at)
    };
    let data: Vec<usize> = (0..cols.len()).filter(|&i| Some(i) != id && !coordinates.contains(&Some(i))).collect();

    // The mesh next to it.
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut meshes: Vec<_> = std::fs::read_dir(&dir)
        .map(|d| d.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("su2"))).collect())
        .unwrap_or_default();
    meshes.sort();
    for mesh_path in meshes {
        let Ok(mesh) = crate::su2::read_cached(&mesh_path) else { continue };
        let Some(order) = row_of(mesh.points.len()) else { continue };
        let point = data.iter().map(|&c| (cols[c].clone(), order.iter().map(|&r| columns[c][r]).collect())).collect();
        return Ok(mesh.build(point));
    }

    // No mesh: the points of the table.
    let (Some(x), Some(y)) = (coordinates[0], coordinates[1]) else {
        return err("there is no .su2 mesh with this many points next to it, and the table has no x and y columns");
    };
    let positions = (0..rows).map(|r| glam::Vec3::new(columns[x][r], columns[y][r], coordinates[2].map_or(0.0, |z| columns[z][r]))).collect();
    let attrs = data.iter().map(|&c| Attribute::new(cols[c].clone(), columns[c].clone())).collect();
    Ok(Geometry::Points(PointCloud { positions, colors: None, attrs }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("kf_su2sol_{}_{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const MESH: &str = "NDIME= 2\nNELEM= 2\n5 0 1 2\n5 1 3 2\nNPOIN= 4\n0 0 0\n1 0 1\n0 1 2\n1 1 3\n";

    #[test]
    fn a_restart_file_is_shown_on_its_mesh_in_the_order_of_the_point_numbers() {
        let d = dir("restart");
        std::fs::write(d.join("square.su2"), MESH).unwrap();
        // The rows are not in the order of the points; the lines after the table are not part of it.
        let restart = "\"PointID\"\t\"x\"\t\"y\"\t\"Pressure\"\t\"Velocity_x\"\t\"Velocity_y\"\t\"Velocity_z\"\n2\t0\t1\t30\t3\t0\t0\n0\t0\t0\t10\t1\t0\t0\n3\t1\t1\t40\t4\t0\t0\n1\t1\t0\t20\t2\t0\t0\nEXT_ITER= 5\nAOA= 0.0\n";
        std::fs::write(d.join("restart_flow.dat"), restart).unwrap();
        assert!(is_solution(&d.join("restart_flow.dat")) && !is_solution(&d.join("square.su2")));
        let Geometry::Mesh(m) = crate::load(&d.join("restart_flow.dat")).unwrap() else { panic!("a mesh") };
        let pressure = m.attrs.iter().find(|a| a.name == "Pressure").expect("pressure");
        // Each vertex carries the value of its own point: the vertex of point 3 (at 1, 1) has 40.
        let at = |x: f32, y: f32| m.positions.iter().position(|p| p.x == x && p.y == y).unwrap();
        assert_eq!(pressure.values[at(0.0, 0.0)], 10.0);
        assert_eq!(pressure.values[at(1.0, 1.0)], 40.0);
        assert!(m.attrs.iter().any(|a| a.name == "Velocity magnitude"), "a vector has its length");
    }

    #[test]
    fn a_csv_without_a_mesh_is_a_point_cloud_and_a_mismatch_is_not_taken_for_a_mesh() {
        let d = dir("csv");
        std::fs::write(d.join("flow.csv"), "\"PointID\",\"x\",\"y\",\"z\",\"Density\"\n0,0,0,0,1.0\n1,1,0,0,1.5\n2,0,1,2,2.0\n").unwrap();
        let Geometry::Points(p) = crate::load(&d.join("flow.csv")).unwrap() else { panic!("points") };
        assert_eq!(p.positions.len(), 3);
        assert_eq!(p.positions[2], glam::Vec3::new(0.0, 1.0, 2.0));
        assert_eq!(p.attrs[0].name, "Density");
        // A mesh with another number of points is not this solution's.
        std::fs::write(d.join("other.su2"), MESH).unwrap();
        assert!(matches!(crate::load(&d.join("flow.csv")).unwrap(), Geometry::Points(_)));
        // Other tables are not solutions.
        std::fs::write(d.join("table.csv"), "a,b\n1,2\n").unwrap();
        assert!(!is_solution(&d.join("table.csv")));
        assert!(crate::load(&d.join("table.csv")).is_err());
    }

    #[test]
    fn the_numbered_solutions_of_a_run_are_a_sequence_on_one_mesh() {
        let d = dir("series");
        std::fs::write(d.join("square.su2"), MESH).unwrap();
        for (i, k) in [(10, 1.0f32), (20, 2.0)] {
            let rows: String = (0..4).map(|p| format!("{p},{},{},{}\n", p % 2, p / 2, k * p as f32)).collect();
            std::fs::write(d.join(format!("flow_{i:05}.csv")), format!("\"PointID\",\"x\",\"y\",\"Pressure\"\n{rows}")).unwrap();
        }
        let files = crate::expand_dirs(vec![d.clone()]);
        let groups = crate::group(&files);
        let solution = groups.iter().find(|g| g.frames.len() == 2).expect("a sequence of two frames");
        let first = crate::load(&solution.frames[0].path).unwrap();
        let topology = kf_core::Topology::of(&first);
        let frame = crate::load_frame(&solution.frames[1].path, &topology).unwrap();
        assert_eq!(frame.attrs.iter().find(|a| a.name == "Pressure").unwrap().values.iter().cloned().fold(0.0, f32::max), 6.0);
    }
}
