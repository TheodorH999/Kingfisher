//! Tensors kept as one attribute per component, and what is computed from them.

/// The components of a full tensor, row by row.
const FULL: [&str; 9] = ["xx", "xy", "xz", "yx", "yy", "yz", "zx", "zy", "zz"];

/// Where the components of the tensor `name` are among `names`: all 9 row by row, or for a symmetric tensor that
/// has only 6 the same places with the mirrored ones filled in. The flag says whether all 9 are there.
///
/// Understood are `name_xx`, `name_xy`, ... (also with a dot or nothing in between, in either case) and the
/// numbered components of the VTK formats: `name_0` .. `name_8`, or `name_0` .. `name_5` in VTK's order for
/// symmetric tensors (xx, yy, zz, xy, yz, xz).
pub fn tensor_components(names: &[String], name: &str) -> Option<([usize; 9], bool)> {
    let find = |wanted: &str| names.iter().position(|n| n == wanted);
    let numbered = |k: usize| find(&format!("{name}_{k}"));
    if let Some(all) = (0..9).map(numbered).collect::<Option<Vec<_>>>() {
        return Some((all.try_into().ok()?, true));
    }
    if let Some(s) = (0..6).map(numbered).collect::<Option<Vec<_>>>()
        && numbered(6).is_none()
    {
        return Some(([s[0], s[3], s[5], s[3], s[1], s[4], s[5], s[4], s[2]], false));
    }
    let lettered =
        |part: &str| ["_", ".", ""].iter().find_map(|sep| find(&format!("{name}{sep}{part}")).or_else(|| find(&format!("{name}{sep}{}", part.to_uppercase()))));
    let parts: [Option<usize>; 9] = std::array::from_fn(|k| lettered(FULL[k]));
    if let Some(all) = parts.into_iter().collect::<Option<Vec<_>>>() {
        return Some((all.try_into().ok()?, true));
    }
    // Six of them, each shear stress under either of its two names.
    let either = |a: usize, b: usize| parts[a].or(parts[b]);
    let (xx, yy, zz, xy, yz, xz) = (parts[0]?, parts[4]?, parts[8]?, either(1, 3)?, either(5, 7)?, either(2, 6)?);
    Some(([xx, xy, xz, xy, yy, yz, xz, yz, zz], false))
}

/// The tensors among `names`, each with whether all 9 of its components are there.
pub fn tensors(names: &[String]) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = vec![];
    for n in names {
        // What the first component of a tensor is called: take the rest as its name.
        let lower = n.to_ascii_lowercase();
        let head = if let Some(h) = n.strip_suffix("_0") {
            h
        } else if lower.ends_with("xx") {
            n[..n.len() - 2].trim_end_matches(['_', '.'])
        } else {
            continue;
        };
        if head.is_empty() || out.iter().any(|t| t.0 == head) {
            continue;
        }
        if let Some((_, full)) = tensor_components(names, head) {
            out.push((head.to_string(), full));
        }
    }
    out
}

/// The von Mises stress of a stress tensor given row by row.
pub fn von_mises(t: [f32; 9]) -> f32 {
    let [xx, xy, xz, yx, yy, yz, zx, zy, zz] = t.map(f64::from);
    let (a, b, c) = ((xy + yx) * 0.5, (yz + zy) * 0.5, (xz + zx) * 0.5);
    (0.5 * ((xx - yy).powi(2) + (yy - zz).powi(2) + (zz - xx).powi(2)) + 3.0 * (a * a + b * b + c * c)).sqrt() as f32
}

/// The Q-criterion of a velocity gradient given row by row: half of what the rotation's square exceeds the strain
/// rate's by, so positive where the flow turns more than it is stretched. (Rows or columns first gives the same.)
pub fn q_criterion(g: [f32; 9]) -> f32 {
    let [xx, xy, xz, yx, yy, yz, zx, zy, zz] = g.map(f64::from);
    (-0.5 * (xx * xx + yy * yy + zz * zz) - (xy * yx + xz * zx + yz * zy)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn tensors_are_found_by_their_component_names_or_numbers() {
        let full = names(&["g_0", "g_1", "g_2", "g_3", "g_4", "g_5", "g_6", "g_7", "g_8"]);
        assert_eq!(tensor_components(&full, "g"), Some(([0, 1, 2, 3, 4, 5, 6, 7, 8], true)));
        let six = names(&["s_0", "s_1", "s_2", "s_3", "s_4", "s_5"]);
        assert_eq!(tensor_components(&six, "s"), Some(([0, 3, 5, 3, 1, 4, 5, 4, 2], false)), "VTK's order");
        let lettered = names(&["p", "SXX", "SYY", "SZZ", "SXY", "SYZ", "SZX"]);
        assert_eq!(tensor_components(&lettered, "S"), Some(([1, 4, 6, 4, 2, 5, 6, 5, 3], false)));
        assert_eq!(
            tensors(&names(&["id", "stress_xx", "stress_yy", "stress_zz", "stress_xy", "stress_yz", "stress_xz", "g_0", "vx"])),
            vec![("stress".to_string(), false)]
        );
        assert_eq!(tensors(&full), vec![("g".to_string(), true)]);
        // Three components, or five, are no tensor.
        assert_eq!(tensor_components(&six[..5], "s"), None);
        assert!(tensors(&names(&["v_0", "v_1", "v_2"])).is_empty());
    }

    #[test]
    fn von_mises_of_simple_states() {
        let sym = |xx, yy, zz, xy| von_mises([xx, xy, 0.0, xy, yy, 0.0, 0.0, 0.0, zz]);
        assert_eq!(sym(7.0, 0.0, 0.0, 0.0), 7.0, "pull in one direction");
        assert_eq!(sym(5.0, 5.0, 5.0, 0.0), 0.0, "pressure alone");
        assert!((sym(0.0, 0.0, 0.0, 2.0) - 2.0 * 3f32.sqrt()).abs() < 1e-6, "pure shear");
        // Large stresses do not lose the difference between them.
        assert!((sym(1e8 + 8.0, 1e8, 1e8, 0.0) - 8.0).abs() < 1e-3);
    }

    #[test]
    fn q_is_positive_in_rotation_and_negative_in_strain() {
        assert_eq!(q_criterion([0.0, -2.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0]), 4.0, "turning like a solid body");
        assert_eq!(q_criterion([1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0]), -1.0, "stretching");
        assert_eq!(q_criterion([0.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), 0.0, "a shear layer");
    }
}
