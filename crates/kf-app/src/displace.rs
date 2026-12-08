//! Moving the points of a dataset by one of its vectors, such as the displacements of a structural analysis.
use glam::Vec3;
use kf_core::{Attribute, Bounds};

/// The vectors that are added to the positions, each with the factor it is multiplied by, in order.
pub type Steps = Vec<(String, f32)>;

/// The three components of the vector `group` among `attrs`, if it is there with a value for each of `count` points.
pub fn components<'a>(attrs: &'a [Attribute], group: &str, count: usize) -> Option<[&'a [f32]; 3]> {
    let names: Vec<String> = attrs.iter().map(|a| a.name.clone()).collect();
    let (_, at) = kf_core::vector_groups(&names).into_iter().find(|(n, _)| n == group)?;
    at.iter().all(|&i| attrs[i].values.len() == count).then(|| at.map(|i| attrs[i].values.as_slice()))
}

/// `positions` moved by the steps that `attrs` has the vectors for. A point whose vector is not a number stays.
pub fn apply(positions: &[Vec3], attrs: &[Attribute], steps: &Steps) -> Vec<Vec3> {
    let mut out = positions.to_vec();
    for (group, factor) in steps {
        let Some([x, y, z]) = components(attrs, group, out.len()) else { continue };
        for (i, p) in out.iter_mut().enumerate() {
            let moved = *p + Vec3::new(x[i], y[i], z[i]) * *factor;
            if moved.is_finite() {
                *p = moved;
            }
        }
    }
    out
}

/// The box around the finite ones of `positions`.
pub fn bounds(positions: &[Vec3]) -> Bounds {
    positions.iter().filter(|p| p.is_finite()).fold(Bounds::EMPTY, |b, &p| b.union(&Bounds { min: p, max: p }))
}

/// The vector to start with: one whose name speaks of displacement, else the first.
pub fn likely(names: &[String]) -> Option<String> {
    let groups: Vec<String> = kf_core::vector_groups(names).into_iter().map(|g| g.0).collect();
    groups
        .iter()
        .find(|n| {
            let n = n.to_lowercase();
            n.contains("disp") || n == "u"
        })
        .or(groups.first())
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attrs() -> Vec<Attribute> {
        [("ux", [1.0, 0.0]), ("uy", [0.0, 2.0]), ("uz", [0.0, f32::NAN])].map(|(n, v)| Attribute::new(n, v.to_vec())).to_vec()
    }

    #[test]
    fn points_move_by_the_vector_times_the_factor() {
        let at = [Vec3::ZERO, Vec3::X];
        assert_eq!(apply(&at, &attrs(), &vec![("u".into(), 10.0)]), [Vec3::new(10.0, 0.0, 0.0), Vec3::X], "no number, no move");
        assert_eq!(apply(&at, &attrs(), &vec![("u".into(), 1.0), ("u".into(), 2.0)])[0], Vec3::new(3.0, 0.0, 0.0), "steps add up");
        assert_eq!(apply(&at, &attrs(), &vec![("gone".into(), 1.0)]), at);
        assert_eq!(apply(&at[..1], &attrs(), &vec![("u".into(), 1.0)]), at[..1], "values for other points do nothing");
    }

    #[test]
    fn a_vector_named_like_a_displacement_is_picked_first() {
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(likely(&names(&["vx", "vy", "vz", "Displacement_x", "Displacement_y", "Displacement_z"])).as_deref(), Some("Displacement"));
        assert_eq!(likely(&names(&["vx", "vy", "vz", "ux", "uy", "uz"])).as_deref(), Some("u"));
        assert_eq!(likely(&names(&["vx", "vy", "vz"])).as_deref(), Some("v"));
        assert_eq!(likely(&names(&["pressure"])), None);
    }
}
