//! How big things are: area, volume, and the sizes of the single elements (triangles, cells).
use crate::volume::{faces_of, nodes_of, tets_of};
use crate::{Attribute, Volume, build_edges};
use glam::Vec3;

/// The smallest, largest and average of a list of values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stat {
    pub min: f32,
    pub max: f32,
    pub mean: f32,
}

impl Stat {
    pub fn of(values: impl IntoIterator<Item = f32>) -> Option<Stat> {
        let (mut min, mut max, mut sum, mut n) = (f32::INFINITY, f32::NEG_INFINITY, 0.0f64, 0usize);
        for v in values.into_iter().filter(|v| v.is_finite()) {
            min = min.min(v);
            max = max.max(v);
            sum += v as f64;
            n += 1;
        }
        (n > 0).then(|| Stat { min, max, mean: (sum / n as f64) as f32 })
    }
}

/// What the data is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeKind {
    Points,
    /// A surface of triangles; `closed` when it has no open edge (so it encloses a volume).
    Surface {
        closed: bool,
    },
    /// Volume cells.
    Cells,
}

/// The measurements of a dataset, in the units of its coordinates (before any move or scale of the object).
#[derive(Clone, Debug, PartialEq)]
pub struct SizeReport {
    pub kind: SizeKind,
    /// Points, triangles or cells.
    pub count: usize,
    /// The extent of the bounding box along X, Y and Z.
    pub extent: Vec3,
    /// The corners of the bounding box with the smallest and the largest coordinates (zero for nothing).
    pub min: Vec3,
    pub max: Vec3,
    /// Area of the surface (the outside of a volume).
    pub area: f32,
    /// What a closed surface or a volume mesh encloses.
    pub volume: Option<f32>,
    /// Per cell.
    pub cell_volume: Option<Stat>,
    /// Per triangle.
    pub triangle_area: Option<Stat>,
    /// The shortest and the longest edge of any element.
    pub shortest_edge: Option<f32>,
    pub longest_edge: Option<f32>,
}

/// Names of the per-cell values a volume mesh gets from a size modifier.
pub const CELL_VOLUME: &str = "cell volume";
pub const CELL_MIN_EDGE: &str = "cell min edge";
pub const CELL_MAX_EDGE: &str = "cell max edge";

/// Per cell: its volume, and its shortest and longest edge.
pub struct CellSizes {
    pub volume: Vec<f32>,
    pub min_edge: Vec<f32>,
    pub max_edge: Vec<f32>,
}

fn tri_area(a: Vec3, b: Vec3, c: Vec3) -> f32 {
    (b - a).cross(c - a).length() * 0.5
}

impl Volume {
    /// Volume and edge lengths of every cell.
    pub fn cell_sizes(&self) -> CellSizes {
        let n = self.cell_count();
        let starts = self.cell_starts();
        let rows: Vec<[f32; 3]> = crate::par::ranges(n, |r| {
            r.map(|c| {
                let ty = self.types[c];
                let count = nodes_of(ty).unwrap_or(0);
                let cell = self.nodes_at(starts[c], count);
                let p = |i: usize| self.positions[cell[i] as usize];
                let volume = tets_of(ty).iter().map(|t| (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).dot(p(t[3]) - p(t[0])).abs() / 6.0).sum();
                // The edges are the sides of the faces (an edge met twice does not change the shortest or the longest).
                let (mut lo, mut hi) = (f32::INFINITY, 0.0f32);
                for face in faces_of(ty) {
                    for k in 0..face.len() {
                        let l = (self.positions[cell[face[k]] as usize] - self.positions[cell[face[(k + 1) % face.len()]] as usize]).length();
                        lo = lo.min(l);
                        hi = hi.max(l);
                    }
                }
                [volume, if lo.is_finite() { lo } else { 0.0 }, hi]
            })
            .collect()
        });
        CellSizes { volume: rows.iter().map(|r| r[0]).collect(), min_edge: rows.iter().map(|r| r[1]).collect(), max_edge: rows.iter().map(|r| r[2]).collect() }
    }

    /// The same cells with the sizes of the cells added as data on the cells.
    pub fn with_sizes(&self) -> Volume {
        let sizes = self.cell_sizes();
        let mut v = self.clone();
        v.cell_attrs.retain(|a| ![CELL_VOLUME, CELL_MIN_EDGE, CELL_MAX_EDGE].contains(&a.name.as_str()));
        v.cell_attrs.push(Attribute::new(CELL_VOLUME, sizes.volume));
        v.cell_attrs.push(Attribute::new(CELL_MIN_EDGE, sizes.min_edge));
        v.cell_attrs.push(Attribute::new(CELL_MAX_EDGE, sizes.max_edge));
        v
    }

    /// The measurements of the cells, with the area of `surface` (positions and triangles of their outside).
    pub fn report(&self, surface: (&[Vec3], &[u32])) -> SizeReport {
        let sizes = self.cell_sizes();
        let bounds = crate::Bounds::from_points(&self.positions);
        SizeReport {
            kind: SizeKind::Cells,
            count: self.cell_count(),
            extent: if bounds.is_empty() { Vec3::ZERO } else { bounds.max - bounds.min },
            min: if bounds.is_empty() { Vec3::ZERO } else { bounds.min },
            max: if bounds.is_empty() { Vec3::ZERO } else { bounds.max },
            area: surface.1.as_chunks::<3>().0.iter().map(|&[a, b, c]| tri_area(surface.0[a as usize], surface.0[b as usize], surface.0[c as usize])).sum(),
            volume: Some(sizes.volume.iter().sum()),
            cell_volume: Stat::of(sizes.volume.iter().copied()),
            triangle_area: None,
            shortest_edge: sizes.min_edge.iter().copied().filter(|l| *l > 0.0).reduce(f32::min),
            longest_edge: sizes.max_edge.iter().copied().reduce(f32::max),
        }
    }
}

/// Whether every edge of the triangles has two of them (so that the surface encloses a volume). It depends on the
/// connectivity only, so it can be kept while the points move.
pub fn surface_closed(indices: &[u32]) -> bool {
    !indices.is_empty() && build_edges(indices).iter().all(|e| e[3] != crate::EDGE_BOUNDARY && e[3] != crate::EDGE_NONMANIFOLD)
}

/// The measurements of a surface of triangles.
pub fn surface_report(positions: &[Vec3], indices: &[u32]) -> SizeReport {
    surface_report_with(positions, indices, surface_closed(indices))
}

/// Like [`surface_report`], for a surface already known to be closed or not.
pub fn surface_report_with(positions: &[Vec3], indices: &[u32], closed: bool) -> SizeReport {
    let tris = indices.as_chunks::<3>().0;
    let at = |i: u32| positions.get(i as usize).copied().unwrap_or(Vec3::ZERO);
    // Per triangle, on all threads: its area, a sixth of the volume under it, and its shortest and longest edge.
    let rows: Vec<[f32; 4]> = crate::par::ranges(tris.len(), |r| {
        tris[r]
            .iter()
            .map(|&[a, b, c]| {
                let (lo, hi) = [(a, b), (b, c), (c, a)]
                    .iter()
                    .map(|&(p, q)| (at(p) - at(q)).length())
                    .fold((f32::INFINITY, 0.0f32), |(lo, hi), l| (if l > 0.0 { lo.min(l) } else { lo }, hi.max(l)));
                [tri_area(at(a), at(b), at(c)), at(a).dot(at(b).cross(at(c))) / 6.0, lo, hi]
            })
            .collect()
    });
    let signed: f32 = rows.iter().map(|r| r[1]).sum();
    let lo = rows.iter().map(|r| r[2]).fold(f32::INFINITY, f32::min);
    let hi = rows.iter().map(|r| r[3]).fold(0.0f32, f32::max);
    let areas: Vec<f32> = rows.iter().map(|r| r[0]).collect();
    let bounds = crate::Bounds::from_points(positions);
    SizeReport {
        kind: SizeKind::Surface { closed },
        count: tris.len(),
        extent: if bounds.is_empty() { Vec3::ZERO } else { bounds.max - bounds.min },
        min: if bounds.is_empty() { Vec3::ZERO } else { bounds.min },
        max: if bounds.is_empty() { Vec3::ZERO } else { bounds.max },
        area: areas.iter().sum(),
        volume: closed.then_some(signed.abs()),
        cell_volume: None,
        triangle_area: Stat::of(areas),
        shortest_edge: lo.is_finite().then_some(lo),
        longest_edge: (hi > 0.0).then_some(hi),
    }
}

/// The measurements of a point cloud: how many, and how far they reach.
pub fn points_report(positions: &[Vec3]) -> SizeReport {
    let bounds = crate::Bounds::from_points(positions);
    SizeReport {
        kind: SizeKind::Points,
        count: positions.len(),
        extent: if bounds.is_empty() { Vec3::ZERO } else { bounds.max - bounds.min },
        min: if bounds.is_empty() { Vec3::ZERO } else { bounds.min },
        max: if bounds.is_empty() { Vec3::ZERO } else { bounds.max },
        area: 0.0,
        volume: None,
        cell_volume: None,
        triangle_area: None,
        shortest_edge: None,
        longest_edge: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::volume::{HEX, TET};

    /// The unit cube as 12 triangles, outward facing.
    fn cube(scale: f32) -> (Vec<Vec3>, Vec<u32>) {
        let p: Vec<Vec3> = (0..8).map(|i| Vec3::new((i & 1) as f32, ((i >> 1) & 1) as f32, ((i >> 2) & 1) as f32) * scale).collect();
        let idx = vec![0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5];
        (p, idx)
    }

    #[test]
    fn a_closed_cube_has_its_area_volume_and_edges() {
        let (p, i) = cube(2.0);
        let r = surface_report(&p, &i);
        assert_eq!(r.kind, SizeKind::Surface { closed: true });
        assert!((r.area - 24.0).abs() < 1e-4, "{}", r.area);
        assert!((r.volume.unwrap() - 8.0).abs() < 1e-4);
        assert_eq!(r.count, 12);
        assert_eq!(r.extent, Vec3::splat(2.0));
        assert_eq!(r.max - r.min, r.extent, "the corners are the box the extent belongs to");
        assert!((r.shortest_edge.unwrap() - 2.0).abs() < 1e-5 && (r.longest_edge.unwrap() - 8f32.sqrt()).abs() < 1e-5, "{:?}", r);
        let t = r.triangle_area.unwrap();
        assert!((t.min - 2.0).abs() < 1e-5 && (t.max - 2.0).abs() < 1e-5 && (t.mean - 2.0).abs() < 1e-5);
    }

    #[test]
    fn an_open_surface_has_an_area_but_no_volume() {
        let (p, mut i) = cube(1.0);
        i.truncate(30); // a face less
        let r = surface_report(&p, &i);
        assert_eq!(r.kind, SizeKind::Surface { closed: false });
        assert!(r.volume.is_none() && (r.area - 5.0).abs() < 1e-4);
    }

    #[test]
    fn cells_know_their_volume_and_edges() {
        // A unit cube cell and a tetrahedron with legs of 2.
        let mut positions: Vec<Vec3> = (0..8).map(|i| Vec3::new((i & 1) as f32, ((i >> 1) & 1) as f32, ((i >> 2) & 1) as f32)).collect();
        // The corner order of a hexahedron: bottom square, then the one above.
        positions = vec![positions[0], positions[1], positions[3], positions[2], positions[4], positions[5], positions[7], positions[6]];
        let base = positions.len() as u32;
        positions.extend([Vec3::new(5.0, 0.0, 0.0), Vec3::new(7.0, 0.0, 0.0), Vec3::new(5.0, 2.0, 0.0), Vec3::new(5.0, 0.0, 2.0)]);
        let v = Volume {
            positions: positions.into(),
            types: vec![HEX, TET].into(),
            conn: vec![0, 1, 2, 3, 4, 5, 6, 7, base, base + 1, base + 2, base + 3].into(),
            ..Default::default()
        };
        let s = v.cell_sizes();
        assert!((s.volume[0] - 1.0).abs() < 1e-5 && (s.volume[1] - 4.0 / 3.0).abs() < 1e-5, "{:?}", s.volume);
        assert!((s.min_edge[0] - 1.0).abs() < 1e-5 && (s.max_edge[0] - 1.0).abs() < 1e-5, "a cube has 12 edges of 1");
        assert!((s.min_edge[1] - 2.0).abs() < 1e-5 && (s.max_edge[1] - 8f32.sqrt()).abs() < 1e-5);
        let w = v.with_sizes();
        let names: Vec<&str> = w.cell_attrs.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec![CELL_VOLUME, CELL_MIN_EDGE, CELL_MAX_EDGE]);
        // Asking again does not pile them up.
        assert_eq!(w.with_sizes().cell_attrs.len(), 3);
        let r = v.report((&[], &[]));
        assert!((r.volume.unwrap() - (1.0 + 4.0 / 3.0)).abs() < 1e-5 && r.cell_volume.unwrap().max > r.cell_volume.unwrap().min);
        assert!((r.shortest_edge.unwrap() - 1.0).abs() < 1e-5 && (r.longest_edge.unwrap() - 8f32.sqrt()).abs() < 1e-5);
    }

    #[test]
    fn points_have_a_count_and_an_extent() {
        let r = points_report(&[Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 2.0, 0.0)]);
        assert_eq!((r.kind, r.count, r.extent), (SizeKind::Points, 2, Vec3::new(3.0, 0.0, 3.0)));
        assert_eq!((r.min, r.max), (Vec3::new(1.0, 2.0, 0.0), Vec3::new(4.0, 2.0, 3.0)));
        let empty = points_report(&[]);
        assert_eq!((empty.min, empty.max, empty.extent), (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO));
        assert!(r.volume.is_none());
    }
}
