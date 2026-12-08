//! Which points of space lie inside a closed triangle surface, sampled on a regular grid (for clipping by a mesh).
use glam::Vec3;

/// A grid of `res` voxels over a box: 255 where the voxel's centre is inside the surface, else 0.
/// X runs fastest, then Y, then Z.
pub struct InsideGrid {
    pub min: Vec3,
    pub max: Vec3,
    pub res: [usize; 3],
    pub data: Vec<u8>,
}

/// Mark the voxels inside the closed surface made of `triangles` (indices into `positions`, three each).
/// The box is the surface's own box, grown by a voxel on every side so the border is outside. Rays are cast
/// along X, one through each (y, z) column of voxels, and the voxels between an odd and the next crossing are
/// inside. A surface with holes or self-overlaps gives stripes along X where the rays miscount.
pub fn inside_grid(positions: &[Vec3], triangles: &[u32], res: [usize; 3]) -> Option<InsideGrid> {
    let b = crate::Bounds::from_points(positions);
    if b.is_empty() || res.contains(&0) || !b.min.is_finite() || !b.max.is_finite() {
        return None;
    }
    let step = |k: usize| ((b.max[k] - b.min[k]) / (res[k] as f32 - 2.0).max(1.0)).max(1e-9);
    let steps = Vec3::new(step(0), step(1), step(2));
    let (min, max) = (b.min - steps, b.min - steps + steps * Vec3::new(res[0] as f32, res[1] as f32, res[2] as f32));
    let mut columns: Vec<Vec<f32>> = vec![vec![]; res[1] * res[2]];
    // The rays pass a hair off the voxel centres, so that none runs exactly along an edge shared by two triangles.
    let jitter = steps * Vec3::new(0.0, 0.000_37, 0.000_53);
    let at = |i: usize, k: usize| min[k] + (i as f32 + 0.5) * steps[k] + jitter[k];
    for t in triangles.as_chunks::<3>().0 {
        let (Some(&a), Some(&bb), Some(&c)) = (positions.get(t[0] as usize), positions.get(t[1] as usize), positions.get(t[2] as usize)) else { continue };
        let d = (bb.y - a.y) * (c.z - a.z) - (bb.z - a.z) * (c.y - a.y); // twice the area seen along X
        if d.abs() < 1e-30 {
            continue;
        }
        let (lo_y, hi_y) = (a.y.min(bb.y).min(c.y), a.y.max(bb.y).max(c.y));
        let (lo_z, hi_z) = (a.z.min(bb.z).min(c.z), a.z.max(bb.z).max(c.z));
        let range = |lo: f32, hi: f32, k: usize, n: usize| {
            let first = (((lo - min[k]) / steps[k] - 0.5).floor().max(0.0)) as usize;
            let last = ((((hi - min[k]) / steps[k] - 0.5).ceil()).max(0.0) as usize).min(n - 1);
            first..=last
        };
        for iz in range(lo_z, hi_z, 2, res[2]) {
            let z = at(iz, 2);
            for iy in range(lo_y, hi_y, 1, res[1]) {
                let y = at(iy, 1);
                // Barycentric coordinates of (y, z) in the triangle's shadow.
                let (py, pz) = (y - a.y, z - a.z);
                let u = (py * (c.z - a.z) - pz * (c.y - a.y)) / d;
                let v = ((bb.y - a.y) * pz - (bb.z - a.z) * py) / d;
                if u >= 0.0 && v >= 0.0 && u + v < 1.0 {
                    columns[iz * res[1] + iy].push(a.x + u * (bb.x - a.x) + v * (c.x - a.x));
                }
            }
        }
    }
    let mut data = vec![0u8; res[0] * res[1] * res[2]];
    for iz in 0..res[2] {
        for iy in 0..res[1] {
            let xs = &mut columns[iz * res[1] + iy];
            xs.sort_by(|p, q| p.total_cmp(q));
            for pair in xs.as_chunks::<2>().0 {
                // The voxels whose centres lie between the two crossings.
                let first = (((pair[0] - min.x) / steps.x - 0.5).ceil().max(0.0)) as usize;
                let last = (((pair[1] - min.x) / steps.x - 0.5).floor()).min(res[0] as f32 - 1.0);
                if last < 0.0 {
                    continue;
                }
                for ix in first..=(last as usize) {
                    data[(iz * res[1] + iy) * res[0] + ix] = 255;
                }
            }
        }
    }
    Some(InsideGrid { min, max, res, data })
}

impl InsideGrid {
    /// Whether the voxel containing `p` is inside (false outside the box).
    pub fn contains(&self, p: Vec3) -> bool {
        let q = (p - self.min) / (self.max - self.min);
        if q.cmplt(Vec3::ZERO).any() || q.cmpge(Vec3::ONE).any() {
            return false;
        }
        let i = |k: usize| ((q[k] * self.res[k] as f32) as usize).min(self.res[k] - 1);
        self.data[(i(2) * self.res[1] + i(1)) * self.res[0] + i(0)] != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box from `lo` to `hi` as 12 triangles.
    fn cuboid(lo: Vec3, hi: Vec3) -> (Vec<Vec3>, Vec<u32>) {
        let p = (0..8)
            .map(|i| Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }))
            .collect();
        let quads = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 2, 6, 4], [1, 5, 7, 3], [0, 4, 5, 1], [2, 3, 7, 6]];
        (p, quads.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect())
    }

    #[test]
    fn a_box_is_inside_and_its_surroundings_are_not() {
        let (p, i) = cuboid(Vec3::new(1.0, 2.0, 3.0), Vec3::new(3.0, 5.0, 4.0));
        let g = inside_grid(&p, &i, [32, 32, 32]).unwrap();
        assert!(g.contains(Vec3::new(2.0, 3.5, 3.5)));
        assert!(!g.contains(Vec3::new(0.5, 3.5, 3.5)) && !g.contains(Vec3::new(2.0, 5.5, 3.5)) && !g.contains(Vec3::new(2.0, 3.5, 4.5)));
        assert!(!g.contains(Vec3::new(100.0, 0.0, 0.0)), "outside the grid");
        // The volume of what is marked is close to the box's (2 x 3 x 1 = 6).
        let voxel = (g.max - g.min) / Vec3::new(32.0, 32.0, 32.0);
        let volume = g.data.iter().filter(|v| **v != 0).count() as f32 * voxel.x * voxel.y * voxel.z;
        assert!((volume - 6.0).abs() < 0.8, "{volume}");
        // The border of the grid is outside.
        assert!(g.data[0] == 0 && g.data[g.data.len() - 1] == 0);
    }

    #[test]
    fn an_open_or_empty_surface_gives_nothing_to_crash_on() {
        assert!(inside_grid(&[], &[], [8, 8, 8]).is_none());
        let flat = vec![Vec3::ZERO, Vec3::X, Vec3::Y];
        let g = inside_grid(&flat, &[0, 1, 2], [8, 8, 8]).unwrap();
        assert!(g.data.iter().all(|v| *v == 0), "one triangle encloses nothing");
        assert!(inside_grid(&flat, &[0, 1, 9], [8, 8, 8]).is_some(), "bad indices are skipped");
    }
}
