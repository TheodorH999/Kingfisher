//! How good the elements of a mesh are: the shape measures finite element programs ask for. A cell that is a regular
//! tetrahedron, a cube or a straight prism is as good as it gets; slivers, needles and inverted (turned inside out) cells are not.
use crate::volume::{HEX, PYRAMID, TET, VOXEL, WEDGE, faces_of, nodes_of};
use crate::{Stat, Volume};
use glam::Vec3;

/// Names of the per-element values (the data a quality modifier gives the elements).
pub const EDGE_RATIO: &str = "edge ratio";
pub const SCALED_JACOBIAN: &str = "scaled Jacobian";
pub const MIN_ANGLE: &str = "min angle";
pub const MAX_ANGLE: &str = "max angle";
pub const QUALITY_NAMES: [&str; 4] = [EDGE_RATIO, SCALED_JACOBIAN, MIN_ANGLE, MAX_ANGLE];

/// The measures of every element, in the order of the elements.
#[derive(Clone, Debug, Default)]
pub struct Quality {
    /// The longest edge over the shortest: 1 is best.
    pub edge_ratio: Vec<f32>,
    /// How square the corners are, the worst of them (1 is best, 0 is flat, below 0 is inverted).
    pub scaled_jacobian: Vec<f32>,
    /// The smallest and the largest angle between two edges of a face, in degrees.
    pub min_angle: Vec<f32>,
    pub max_angle: Vec<f32>,
}

impl Quality {
    /// The four lists with their names.
    pub fn named(self) -> [(&'static str, Vec<f32>); 4] {
        [(EDGE_RATIO, self.edge_ratio), (SCALED_JACOBIAN, self.scaled_jacobian), (MIN_ANGLE, self.min_angle), (MAX_ANGLE, self.max_angle)]
    }

    pub fn report(&self) -> QualityReport {
        QualityReport {
            count: self.edge_ratio.len(),
            inverted: self.scaled_jacobian.iter().filter(|j| **j <= 0.0).count(),
            edge_ratio: Stat::of(self.edge_ratio.iter().copied()),
            scaled_jacobian: Stat::of(self.scaled_jacobian.iter().copied()),
            min_angle: Stat::of(self.min_angle.iter().copied()),
            max_angle: Stat::of(self.max_angle.iter().copied()),
        }
    }
}

/// A summary of the measures over all elements.
#[derive(Clone, Debug, PartialEq)]
pub struct QualityReport {
    pub count: usize,
    /// Elements with a corner that is flat or turned inside out (a scaled Jacobian of 0 or less).
    pub inverted: usize,
    pub edge_ratio: Option<Stat>,
    pub scaled_jacobian: Option<Stat>,
    pub min_angle: Option<Stat>,
    pub max_angle: Option<Stat>,
}

/// The corners of a cell type of a unit size, to tell which way a corner turns when the cell is right.
fn reference(ty: u8) -> &'static [[f32; 3]] {
    match ty {
        TET => &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        HEX | VOXEL => {
            &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]]
        }
        WEDGE => &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [0.0, 1.0, 1.0]],
        PYRAMID => &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.5, 0.5, 1.0]],
        _ => &[],
    }
}

/// What a corner of a regular element scores before it is scaled to 1.
fn scale_of(ty: u8) -> f32 {
    match ty {
        TET => std::f32::consts::SQRT_2,
        WEDGE => 2.0 / 3.0f32.sqrt(),
        _ => 1.0,
    }
}

/// A corner and the three corners it is joined to.
type Corners = Vec<(usize, [usize; 3])>;

/// The corners of a cell type with the three corners they are joined to, in the order that turns right in a good cell.
fn corners_of(ty: u8) -> Corners {
    let reference = reference(ty);
    let mut neighbours: Vec<Vec<usize>> = vec![vec![]; reference.len()];
    for face in faces_of(ty) {
        for (k, &c) in face.iter().enumerate() {
            for n in [face[(k + 1) % face.len()], face[(k + face.len() - 1) % face.len()]] {
                if !neighbours[c].contains(&n) {
                    neighbours[c].push(n);
                }
            }
        }
    }
    let at = |i: usize| Vec3::from(reference[i]);
    neighbours
        .iter()
        .enumerate()
        .filter(|(_, n)| n.len() == 3)
        .map(|(c, n)| {
            let det = (at(n[0]) - at(c)).dot((at(n[1]) - at(c)).cross(at(n[2]) - at(c)));
            (c, if det >= 0.0 { [n[0], n[1], n[2]] } else { [n[0], n[2], n[1]] })
        })
        .collect()
}

/// The angle in degrees at `b` between the lines to `a` and `c`.
fn angle(a: Vec3, b: Vec3, c: Vec3) -> f32 {
    let (u, v) = (a - b, c - b);
    let cos = u.dot(v) / (u.length() * v.length());
    if cos.is_finite() { cos.clamp(-1.0, 1.0).acos().to_degrees() } else { f32::NAN }
}

impl Volume {
    /// The quality of every cell. A cell that has an unknown type or points outside the mesh gets NaN.
    pub fn quality(&self) -> Quality {
        let corners: Vec<(u8, Corners)> = [TET, HEX, VOXEL, WEDGE, PYRAMID].iter().map(|&t| (t, corners_of(t))).collect();
        let starts = self.cell_starts();
        let rows: Vec<[f32; 4]> = crate::par::ranges(self.types.len(), |r| r.map(|i| self.cell_quality(i, starts[i], &corners)).collect());
        let mut q = Quality::default();
        for [ratio, jacobian, low, high] in rows {
            q.edge_ratio.push(ratio);
            q.scaled_jacobian.push(jacobian);
            q.min_angle.push(low);
            q.max_angle.push(high);
        }
        q
    }

    /// The edge ratio, scaled Jacobian, smallest and largest angle of one cell, with no allocation.
    fn cell_quality(&self, cell: usize, at: usize, corners: &[(u8, Corners)]) -> [f32; 4] {
        const NONE: [f32; 4] = [f32::NAN; 4];
        let ty = self.types[cell];
        let n = nodes_of(ty).unwrap_or(0);
        let Some(nodes) = self.nodes(at, n) else { return NONE };
        if nodes.is_empty() || nodes.len() > 8 {
            return NONE;
        }
        let mut p = [Vec3::ZERO; 8];
        for (slot, &node) in p.iter_mut().zip(nodes.iter()) {
            let Some(&point) = self.positions.get(node as usize) else { return NONE };
            *slot = point;
        }
        let (mut shortest, mut longest, mut smallest, mut largest) = (f32::INFINITY, 0.0f32, f32::INFINITY, 0.0f32);
        for face in faces_of(ty) {
            for k in 0..face.len() {
                let (a, b, c) = (p[face[(k + face.len() - 1) % face.len()]], p[face[k]], p[face[(k + 1) % face.len()]]);
                let length = (c - b).length();
                shortest = shortest.min(length);
                longest = longest.max(length);
                let alpha = angle(a, b, c);
                smallest = smallest.min(alpha);
                largest = largest.max(alpha);
            }
        }
        // The corners, turned the way the cell is: a good cell turns all of them the same way.
        let list = corners.iter().find(|c| c.0 == ty).map(|c| &c.1[..]).unwrap_or(&[]);
        let score = |&(c, [a, b, d]): &(usize, [usize; 3])| {
            let (u, v, w) = (p[a] - p[c], p[b] - p[c], p[d] - p[c]);
            u.dot(v.cross(w)) / (u.length() * v.length() * w.length())
        };
        let turn = if list.iter().map(score).sum::<f32>() < 0.0 { -1.0 } else { 1.0 };
        let jacobian = list.iter().map(|c| score(c) * turn).fold(f32::INFINITY, f32::min) * scale_of(ty);
        [if shortest > 0.0 { longest / shortest } else { f32::INFINITY }, jacobian, smallest, largest]
    }

    /// The same cells with the quality of the cells added as data on the cells.
    pub fn add_quality(&mut self) -> QualityReport {
        let q = self.quality();
        let report = q.report();
        self.cell_attrs.retain(|a| !QUALITY_NAMES.contains(&a.name.as_str()));
        for (name, values) in q.named() {
            self.cell_attrs.push(crate::Attribute::new(name, values));
        }
        report
    }
}

/// The quality of every triangle: the edge ratio, the angles, and as the scaled Jacobian the smallest sine of an angle
/// over that of a regular triangle (so that 1 is best and a needle or a flat triangle is near 0).
pub fn triangle_quality(positions: &[Vec3], indices: &[u32]) -> Quality {
    let sine60 = 3.0f32.sqrt() / 2.0;
    let triangles = indices.as_chunks::<3>().0;
    let rows: Vec<[f32; 4]> = crate::par::ranges(triangles.len(), |r| {
        triangles[r]
            .iter()
            .map(|t| {
                let (Some(&a), Some(&b), Some(&c)) = (positions.get(t[0] as usize), positions.get(t[1] as usize), positions.get(t[2] as usize)) else {
                    return [f32::NAN; 4];
                };
                let p = [a, b, c];
                let lengths = [(p[1] - p[0]).length(), (p[2] - p[1]).length(), (p[0] - p[2]).length()];
                let (shortest, longest) = (lengths.iter().copied().fold(f32::INFINITY, f32::min), lengths.iter().copied().fold(0.0, f32::max));
                let angles = [angle(p[2], p[0], p[1]), angle(p[0], p[1], p[2]), angle(p[1], p[2], p[0])];
                [
                    if shortest > 0.0 { longest / shortest } else { f32::INFINITY },
                    angles.iter().map(|a| a.to_radians().sin()).fold(f32::INFINITY, f32::min) / sine60,
                    angles.iter().copied().fold(f32::INFINITY, f32::min),
                    angles.iter().copied().fold(0.0, f32::max),
                ]
            })
            .collect()
    });
    let mut q = Quality::default();
    for [ratio, jacobian, low, high] in rows {
        q.edge_ratio.push(ratio);
        q.scaled_jacobian.push(jacobian);
        q.min_angle.push(low);
        q.max_angle.push(high);
    }
    q
}

/// The worst value of each measure among the triangles that meet at a vertex, for a surface that can only show data at
/// its vertices. (The edge ratio and the largest angle are worst when large, the others when small.)
pub fn worst_at_vertices(q: &Quality, indices: &[u32], vertex_count: usize) -> Quality {
    let lowest = |values: &[f32], initial: f32, pick: fn(f32, f32) -> f32| {
        let mut out = vec![initial; vertex_count];
        for (t, v) in indices.as_chunks::<3>().0.iter().zip(values) {
            for &i in t {
                if let Some(o) = out.get_mut(i as usize) {
                    *o = pick(*o, *v);
                }
            }
        }
        // Vertices of no triangle have nothing to show.
        out.iter_mut().for_each(|o| {
            if *o == initial {
                *o = f32::NAN
            }
        });
        out
    };
    Quality {
        edge_ratio: lowest(&q.edge_ratio, f32::NEG_INFINITY, f32::max),
        scaled_jacobian: lowest(&q.scaled_jacobian, f32::INFINITY, f32::min),
        min_angle: lowest(&q.min_angle, f32::INFINITY, f32::min),
        max_angle: lowest(&q.max_angle, f32::NEG_INFINITY, f32::max),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(ty: u8, points: &[Vec3]) -> Volume {
        Volume { positions: points.to_vec().into(), types: vec![ty].into(), conn: (0..points.len() as u32).collect::<Vec<_>>().into(), ..Default::default() }
    }

    fn unit_cube() -> Vec<Vec3> {
        reference(HEX).iter().map(|p| Vec3::from(*p)).collect()
    }

    #[test]
    fn the_regular_cells_are_the_best() {
        let q = cell(HEX, &unit_cube()).quality();
        assert_eq!((q.edge_ratio[0], q.min_angle[0].round(), q.max_angle[0].round()), (1.0, 90.0, 90.0));
        assert!((q.scaled_jacobian[0] - 1.0).abs() < 1e-5);
        let h = 3.0f32.sqrt() / 2.0;
        let regular = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.5, h, 0.0), Vec3::new(0.5, h / 3.0, (2.0f32 / 3.0).sqrt())];
        let q = cell(TET, &regular).quality();
        assert!((q.edge_ratio[0] - 1.0).abs() < 1e-4 && (q.scaled_jacobian[0] - 1.0).abs() < 1e-4, "{q:?}");
        assert!((q.min_angle[0] - 60.0).abs() < 0.01 && (q.max_angle[0] - 60.0).abs() < 0.01);
        // A straight prism on an equilateral triangle.
        let prism = [regular[0], regular[1], regular[2], regular[0] + Vec3::Z, regular[1] + Vec3::Z, regular[2] + Vec3::Z];
        let q = cell(WEDGE, &prism).quality();
        assert!((q.scaled_jacobian[0] - 1.0).abs() < 1e-4 && (q.edge_ratio[0] - 1.0).abs() < 1e-4, "{q:?}");
    }

    #[test]
    fn flat_needle_and_inverted_cells_score_badly_whichever_way_they_are_listed() {
        let mut slab = unit_cube();
        for p in &mut slab {
            p.z *= 0.01;
        }
        let q = cell(HEX, &slab).quality();
        assert!((q.edge_ratio[0] - 100.0).abs() < 0.01);
        // A corner pushed through the cell turns it inside out.
        let mut twisted = unit_cube();
        twisted[6] = Vec3::new(-0.5, -0.5, -0.5);
        assert!(cell(HEX, &twisted).quality().scaled_jacobian[0] < 0.0);
        // The cell as a mirror image is as good: only the corners that disagree matter.
        let mirrored: Vec<Vec3> = unit_cube().iter().map(|p| Vec3::new(-p.x, p.y, p.z)).collect();
        assert!((cell(HEX, &mirrored).quality().scaled_jacobian[0] - 1.0).abs() < 1e-5);
        // A flat tetrahedron.
        let flat = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::new(0.5, 0.5, 0.0)];
        assert!(cell(TET, &flat).quality().scaled_jacobian[0].abs() < 1e-5);
        // A cell with a missing point has no value, and the report counts the bad ones.
        let broken = Volume { positions: vec![Vec3::ZERO].into(), types: vec![TET].into(), conn: vec![0, 1, 2, 3].into(), ..Default::default() };
        assert!(broken.quality().edge_ratio[0].is_nan());
        let mut two = cell(HEX, &twisted);
        std::sync::Arc::make_mut(&mut two.positions).extend(unit_cube());
        std::sync::Arc::make_mut(&mut two.types).push(HEX);
        std::sync::Arc::make_mut(&mut two.conn).extend(8..16);
        let r = two.quality().report();
        assert_eq!((r.count, r.inverted), (2, 1));
    }

    #[test]
    fn triangles_and_their_worst_at_the_vertices() {
        let p = [Vec3::ZERO, Vec3::X, Vec3::new(0.5, 3.0f32.sqrt() / 2.0, 0.0), Vec3::new(20.0, 0.01, 0.0)];
        let idx = [0, 1, 2, 1, 3, 2];
        let q = triangle_quality(&p, &idx);
        assert!((q.edge_ratio[0] - 1.0).abs() < 1e-4 && (q.scaled_jacobian[0] - 1.0).abs() < 1e-3 && (q.min_angle[0] - 60.0).abs() < 0.01);
        assert!(q.edge_ratio[1] > 5.0 && q.scaled_jacobian[1] < 0.2 && q.min_angle[1] < 5.0);
        let w = worst_at_vertices(&q, &idx, 5);
        // Vertex 0 has the good triangle only, vertex 1 both, and 4 none.
        assert!((w.edge_ratio[0] - 1.0).abs() < 1e-4 && w.edge_ratio[1] > 5.0 && w.min_angle[3] < 5.0);
        assert!(w.edge_ratio[4].is_nan());
        assert_eq!(q.clone().named()[1].0, SCALED_JACOBIAN);
    }
}
