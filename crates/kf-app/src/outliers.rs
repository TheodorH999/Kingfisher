//! Finding the points that look wrong in a frame: values that are not numbers, points that left the rest,
//! points outside a box and points whose value of an attribute is too high or too low.
use glam::Vec3;
use kf_core::{Attribute, Bounds};

/// A value or coordinate is NaN or infinite.
pub const BROKEN: u8 = 1;
/// Far from where the rest of the points are.
pub const FAR: u8 = 2;
/// Outside the box.
pub const OUTSIDE: u8 = 4;
/// The value of the attribute is above the highest that is fine (a vector's length: faster than the limit).
pub const HIGH: u8 = 8;
/// The value of the attribute is below the lowest that is fine.
pub const LOW: u8 = 16;

/// At most this many of the points found are kept one by one (for marking and listing them).
pub const MAX_KEPT: usize = 2000;

/// Points sampled to tell where "the rest" is.
const SAMPLES: usize = 50_000;
/// The share of the points at either end of each axis that do not count toward where the rest is.
const TRIM: f32 = 0.005;

/// What counts as an outlier. Everything is in the data's own coordinates.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Rules {
    pub broken: bool,
    /// Farther from the box around the rest than this many times that box's longest side.
    pub far: Option<f32>,
    /// Planes of a box (`ax + by + cz + d >= 0` inside).
    pub outside: Option<Vec<[f32; 4]>>,
    /// The attribute, and the highest value that is fine. A vector (its name without the axis) is looked at by its
    /// length, anything else by its value.
    pub above: Option<(String, f32)>,
    /// The attribute, and the lowest value that is fine.
    pub below: Option<(String, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub index: u32,
    /// Which rules it breaks ([`BROKEN`] and so on).
    pub why: u8,
    pub position: Vec3,
}

#[derive(Debug)]
pub struct Report {
    /// How many points break some rule.
    pub total: usize,
    pub broken: usize,
    pub far: usize,
    pub outside: usize,
    pub high: usize,
    pub low: usize,
    /// The highest and the lowest value there are of the attribute that is looked at.
    pub highest: Option<f32>,
    pub lowest: Option<f32>,
    /// The first [`MAX_KEPT`] of them.
    pub found: Vec<Found>,
    /// Around all of them that have a place.
    pub bounds: Bounds,
}

/// The box around all but the outermost points along each axis.
fn core_box(positions: &[Vec3]) -> Option<(Vec3, Vec3)> {
    let stride = positions.len().div_ceil(SAMPLES).max(1);
    let (mut lo, mut hi) = (Vec3::ZERO, Vec3::ZERO);
    let mut values: Vec<f32> = Vec::with_capacity(positions.len() / stride + 1);
    for k in 0..3 {
        values.clear();
        values.extend(positions.iter().step_by(stride).map(|p| p[k]).filter(|v| v.is_finite()));
        let n = values.len();
        if n < 3 {
            return None;
        }
        let trim = ((n as f32 * TRIM).ceil() as usize).min((n - 1) / 2);
        lo[k] = *values.select_nth_unstable_by(trim, f32::total_cmp).1;
        hi[k] = *values.select_nth_unstable_by(n - 1 - trim, f32::total_cmp).1;
    }
    Some((lo, hi))
}

/// Check every point of a frame against the rules.
pub fn check(positions: &[Vec3], attrs: &[Attribute], rules: &Rules) -> Report {
    let mut report = Report { total: 0, broken: 0, far: 0, outside: 0, high: 0, low: 0, highest: None, lowest: None, found: vec![], bounds: Bounds::EMPTY };
    let far = rules.far.and_then(|factor| {
        let (lo, hi) = core_box(positions)?;
        let side = (hi - lo).max_element();
        (side > 0.0).then_some((lo, hi, side * factor.max(0.0)))
    });
    // The values of an attribute that is a scalar, or the lengths of a vector (its `"<name> magnitude"`).
    let values_of = |name: &str| -> Option<&[f32]> {
        let magnitude = kf_core::magnitude_name(name);
        attrs
            .iter()
            .find(|a| a.name == magnitude && a.values.len() == positions.len())
            .or_else(|| attrs.iter().find(|a| a.name == name && a.values.len() == positions.len()))
            .map(|a| &a.values[..])
    };
    let above = rules.above.as_ref().and_then(|(name, limit)| values_of(name).map(|v| (v, *limit)));
    let below = rules.below.as_ref().and_then(|(name, limit)| values_of(name).map(|v| (v, *limit)));
    // Which attributes hold something that is no number at all, so that the others need no second look.
    let suspects: Vec<&[f32]> = if rules.broken {
        attrs.iter().filter(|a| a.values.len() == positions.len() && a.values.iter().any(|v| !v.is_finite())).map(|a| &a.values[..]).collect()
    } else {
        vec![]
    };
    for (i, &p) in positions.iter().enumerate() {
        let mut why = 0;
        if rules.broken && (!p.is_finite() || suspects.iter().any(|v| !v[i].is_finite())) {
            why |= BROKEN;
        }
        if p.is_finite() {
            if far.is_some_and(|(lo, hi, reach)| p.distance_squared(p.clamp(lo, hi)) > reach * reach) {
                why |= FAR;
            }
            if rules.outside.as_ref().is_some_and(|planes| planes.iter().any(|c| c[0] * p.x + c[1] * p.y + c[2] * p.z + c[3] < 0.0)) {
                why |= OUTSIDE;
            }
        }
        for (rule, flag) in [(above, HIGH), (below, LOW)] {
            if let Some((values, limit)) = rule {
                let v = values[i];
                if v.is_finite() {
                    report.highest = Some(report.highest.map_or(v, |f| f.max(v)));
                    report.lowest = Some(report.lowest.map_or(v, |f| f.min(v)));
                    if (flag == HIGH && v > limit) || (flag == LOW && v < limit) {
                        why |= flag;
                    }
                }
            }
        }
        if why == 0 {
            continue;
        }
        report.total += 1;
        for (flag, count) in
            [(BROKEN, &mut report.broken), (FAR, &mut report.far), (OUTSIDE, &mut report.outside), (HIGH, &mut report.high), (LOW, &mut report.low)]
        {
            if why & flag != 0 {
                *count += 1;
            }
        }
        if p.is_finite() {
            report.bounds = report.bounds.union(&Bounds { min: p, max: p });
        }
        if report.found.len() < MAX_KEPT {
            report.found.push(Found { index: i as u32, why, position: p });
        }
    }
    report
}

/// What a point does wrong, in words.
pub fn reasons(why: u8) -> String {
    [(BROKEN, "not a number"), (FAR, "far away"), (OUTSIDE, "outside the box"), (HIGH, "too high"), (LOW, "too low")]
        .iter()
        .filter(|r| why & r.0 != 0)
        .map(|r| r.1)
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block() -> Vec<Vec3> {
        (0..1000).map(|i| Vec3::new((i % 10) as f32, (i / 10 % 10) as f32, (i / 100) as f32) * 0.1).collect()
    }

    #[test]
    fn broken_values_are_found_in_positions_and_attributes() {
        let mut p = block();
        p[3].y = f32::NAN;
        let mut pressure = vec![1.0; p.len()];
        pressure[7] = f32::INFINITY;
        let attrs = [Attribute::new("pressure", pressure)];
        let r = check(&p, &attrs, &Rules { broken: true, ..Rules::default() });
        assert_eq!((r.total, r.broken), (2, 2));
        assert_eq!(r.found.iter().map(|f| f.index).collect::<Vec<_>>(), [3, 7]);
        assert_eq!(check(&p, &attrs, &Rules::default()).total, 0, "no rules, nothing found");
    }

    #[test]
    fn a_point_that_left_the_rest_is_far_but_a_spreading_cloud_is_not() {
        let rules = Rules { far: Some(0.5), ..Rules::default() };
        let mut p = block();
        assert_eq!(check(&p, &[], &rules).total, 0);
        p[500] = Vec3::new(40.0, 0.0, 0.0);
        let r = check(&p, &[], &rules);
        assert_eq!((r.total, r.far, r.found[0].index), (1, 1, 500));
        assert_eq!(r.bounds.min, p[500]);
        let stretched: Vec<Vec3> = block().iter().map(|v| *v * Vec3::new(20.0, 1.0, 1.0)).collect();
        assert_eq!(check(&stretched, &[], &rules).total, 0);
        assert_eq!(check(&[Vec3::ONE; 10], &[], &rules).total, 0);
    }

    #[test]
    fn a_scalar_is_looked_at_by_its_value_and_can_be_too_high_or_too_low() {
        let p = block();
        let mut pressure = vec![5.0; p.len()];
        pressure[10] = 400.0;
        pressure[20] = -300.0;
        pressure[30] = f32::NAN;
        let attrs = [Attribute::new("pressure", pressure)];
        let above = check(&p, &attrs, &Rules { above: Some(("pressure".into(), 100.0)), ..Rules::default() });
        assert_eq!((above.total, above.high, above.low, above.found[0].index), (1, 1, 0, 10));
        assert_eq!((above.highest, above.lowest), (Some(400.0), Some(-300.0)));
        let both = check(&p, &attrs, &Rules { above: Some(("pressure".into(), 100.0)), below: Some(("pressure".into(), -100.0)), ..Rules::default() });
        assert_eq!((both.total, both.high, both.low), (2, 1, 1));
        assert_eq!(reasons(both.found[1].why), "too low");
        // A name that is no attribute finds nothing; a vector by its name is looked at by its length.
        assert_eq!(check(&p, &attrs, &Rules { above: Some(("nothing".into(), 0.0)), ..Rules::default() }).total, 0);
        let v = [Attribute::new("v magnitude", vec![50.0; p.len()]), Attribute::new("v", vec![0.0; p.len()])];
        assert_eq!(check(&p, &v, &Rules { above: Some(("v".into(), 10.0)), ..Rules::default() }).high, p.len());
    }

    #[test]
    fn speed_and_box_rules_count_and_name_what_they_find() {
        let p = block();
        let mut speed = vec![1.0; p.len()];
        speed[0] = 30.0;
        speed[999] = 12.0;
        let attrs = [Attribute::new("v magnitude", speed)];
        // Inside: x <= 0.85.
        let rules = Rules { outside: Some(vec![[-1.0, 0.0, 0.0, 0.85]]), above: Some(("v".into(), 10.0)), ..Rules::default() };
        let r = check(&p, &attrs, &rules);
        assert_eq!((r.outside, r.high, r.highest), (100, 2, Some(30.0)));
        assert_eq!(r.total, 101, "the last point is both");
        assert_eq!(reasons(r.found.iter().find(|f| f.index == 999).unwrap().why), "outside the box, too high");
        let many = check(&vec![Vec3::splat(f32::NAN); MAX_KEPT + 5], &[], &Rules { broken: true, ..Rules::default() });
        assert_eq!((many.total, many.found.len()), (MAX_KEPT + 5, MAX_KEPT));
    }
}
