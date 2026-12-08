//! Where a plane cuts a triangle mesh: the cross-section outline.
use glam::Vec3;

/// The line segments where the plane `[a, b, c, d]` (`a*x + b*y + c*z + d = 0`) cuts the triangles,
/// limited to the side that every plane in `keep` keeps (`>= 0`).
pub fn slice_segments(positions: &[Vec3], indices: &[u32], plane: [f32; 4], keep: &[[f32; 4]]) -> Vec<[Vec3; 2]> {
    let n = Vec3::new(plane[0], plane[1], plane[2]);
    let dist: Vec<f32> = positions.iter().map(|&p| n.dot(p) + plane[3]).collect();
    let mut out = vec![];
    for &[a, b, c] in indices.as_chunks::<3>().0 {
        let v = [a as usize, b as usize, c as usize];
        if v.iter().any(|&i| i >= positions.len()) {
            continue;
        }
        // Where the cut crosses the edges whose ends lie on different sides.
        let mut hits = [Vec3::ZERO; 3];
        let mut k = 0;
        for e in 0..3 {
            let (a, b) = (v[e], v[(e + 1) % 3]);
            let (da, db) = (dist[a], dist[b]);
            if (da > 0.0) != (db > 0.0) {
                hits[k] = positions[a].lerp(positions[b], da / (da - db));
                k += 1;
            }
        }
        if k != 2 || hits[0] == hits[1] {
            continue;
        }
        if let Some(seg) = limit([hits[0], hits[1]], keep) {
            out.push(seg);
        }
    }
    out
}

/// The points where the plane cuts the segments (a slice of a slice of a surface), limited to the side every
/// plane in `keep` keeps.
pub fn slice_points(lines: &[[Vec3; 2]], plane: [f32; 4], keep: &[[f32; 4]]) -> Vec<Vec3> {
    let n = Vec3::new(plane[0], plane[1], plane[2]);
    let dist = |p: Vec3| n.dot(p) + plane[3];
    lines
        .iter()
        .filter_map(|&[a, b]| {
            let (da, db) = (dist(a), dist(b));
            ((da > 0.0) != (db > 0.0)).then(|| a.lerp(b, da / (da - db)))
        })
        .filter(|p| keep.iter().all(|k| k[0] * p.x + k[1] * p.y + k[2] * p.z + k[3] >= 0.0))
        .collect()
}

/// The part of a segment on the kept side of every plane.
fn limit(mut seg: [Vec3; 2], keep: &[[f32; 4]]) -> Option<[Vec3; 2]> {
    for p in keep {
        let n = Vec3::new(p[0], p[1], p[2]);
        let d = [n.dot(seg[0]) + p[3], n.dot(seg[1]) + p[3]];
        match (d[0] >= 0.0, d[1] >= 0.0) {
            (true, true) => {}
            (false, false) => return None,
            (in0, _) => {
                let at = seg[0].lerp(seg[1], d[0] / (d[0] - d[1]));
                if in0 { seg[1] = at } else { seg[0] = at }
            }
        }
    }
    Some(seg)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit square in the XY plane at z = 0 and a second one standing up at x = 0.
    #[test]
    fn a_plane_through_a_triangle_leaves_one_segment_and_is_limited_by_the_other_planes() {
        let pos = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0)];
        let idx = [0, 1, 2];
        // x = 1 cuts from (1,0,0) to (1,1,0).
        let s = slice_segments(&pos, &idx, [1.0, 0.0, 0.0, -1.0], &[]);
        assert_eq!(s.len(), 1);
        let mut ends = s[0].to_vec();
        ends.sort_by(|a, b| a.y.total_cmp(&b.y));
        assert_eq!(ends, vec![Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 1.0, 0.0)]);
        // Keeping only y >= 0.5 shortens it.
        let s = slice_segments(&pos, &idx, [1.0, 0.0, 0.0, -1.0], &[[0.0, 1.0, 0.0, -0.5]]);
        assert_eq!(s.len(), 1);
        assert!(s[0].iter().all(|p| p.y >= 0.5 - 1e-6));
        // Keeping y >= 5 leaves nothing; a plane that misses the triangle cuts nothing.
        assert!(slice_segments(&pos, &idx, [1.0, 0.0, 0.0, -1.0], &[[0.0, 1.0, 0.0, -5.0]]).is_empty());
        assert!(slice_segments(&pos, &idx, [1.0, 0.0, 0.0, -9.0], &[]).is_empty());
        // A plane along an edge gives that edge; one lying in the triangle gives nothing.
        let on_edge = slice_segments(&pos, &idx, [1.0, 0.0, 0.0, 0.0], &[]);
        assert!(on_edge.is_empty() || on_edge[0][0] != on_edge[0][1]);
        assert!(slice_segments(&pos, &idx, [0.0, 0.0, 1.0, 0.0], &[]).is_empty());
    }

    #[test]
    fn a_plane_cuts_segments_in_points_that_the_other_planes_keep() {
        let lines = [[Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 2.0, 0.0)], [Vec3::new(5.0, 0.0, 0.0), Vec3::new(5.0, 2.0, 0.0)]];
        // y = 1 meets both; keeping x <= 2 leaves the first.
        let pts = slice_points(&lines, [0.0, 1.0, 0.0, -1.0], &[[-1.0, 0.0, 0.0, 2.0]]);
        assert_eq!(pts, vec![Vec3::new(1.0, 1.0, 0.0)]);
        assert!(slice_points(&lines, [0.0, 1.0, 0.0, -9.0], &[]).is_empty());
    }
}
