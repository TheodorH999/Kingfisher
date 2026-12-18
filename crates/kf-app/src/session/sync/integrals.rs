//! The integral modifier: a field integrated over the data, a plane through a volume mesh, or an iso-surface in it.
use super::*;
use kf_core::gradient::Field;
use kf_core::{Direction, Integral, integrate_surface};
use std::hash::{Hash, Hasher};

/// Names of the components of the field to integrate: the three of a vector group, or the attribute itself.
fn components(names: &[String], attribute: &str) -> Vec<String> {
    match kf_core::vector_groups(names).into_iter().find(|g| g.0 == attribute) {
        Some((_, axes)) => axes.iter().map(|&i| names[i].clone()).collect(),
        None => vec![attribute.to_string()],
    }
}

fn report(modifier: &Integrate, names: Vec<String>, over: &str, volume: bool, integral: Integral) -> IntegralReport {
    IntegralReport { attribute: modifier.attribute.clone().unwrap_or_default(), names, over: over.into(), volume, integral }
}

/// The integral over a volume mesh (the cells `keep` marks), a plane through it, or an iso-surface in it.
fn over_volume(v: &Volume, calcs: &[Calc], modifier: &Integrate, keep: Option<&[bool]>) -> Result<IntegralReport, String> {
    let attribute = modifier.attribute.as_deref().ok_or("Choose a field")?;
    let names: Vec<String> = v.point_attrs.iter().chain(&v.cell_attrs).map(|a| a.name.clone()).chain(calcs.iter().map(|c| c.name.clone())).collect();
    let columns = components(&names, attribute);
    let values = |name: &str| cell_values(v, calcs, name).ok_or_else(|| format!("{name} is not in the data"));
    let to_points = |(values, per_cell): (Vec<f32>, bool)| if per_cell { kf_core::streamline::cells_to_points(v, &values) } else { values };
    match &modifier.over {
        IntegrateOver::Data => {
            let found = columns.iter().map(|c| values(c)).collect::<Result<Vec<_>, _>>()?;
            // (A field with some components on the cells and some at the points is taken to the points.)
            let at_points = found.iter().any(|f| !f.1);
            let found: Vec<Vec<f32>> = found.into_iter().map(|f| if at_points { to_points(f) } else { f.0 }).collect();
            let field = Field { columns: found.iter().map(|f| &f[..]).collect(), at_points };
            Ok(report(modifier, columns, "the cells", true, v.integrate(&field, keep)))
        }
        over => {
            // The data the cut face or the surface carries: what the mesh holds, with what is calculated added at the points.
            let held = columns.iter().all(|c| v.point_attrs.iter().chain(&v.cell_attrs).any(|a| a.name == *c));
            let mut with = None;
            if !held {
                let mut extended = v.clone();
                for c in &columns {
                    if !extended.point_attrs.iter().chain(&extended.cell_attrs).any(|a| a.name == *c) {
                        extended.point_attrs.push(Attribute::new(c.clone(), to_points(values(c)?)));
                    }
                }
                with = Some(extended);
            }
            let source = with.as_ref().unwrap_or(v);
            let (section, direction, what) = match over {
                IntegrateOver::Plane { origin, normal } => {
                    let n = normal.normalize_or_zero();
                    if n == Vec3::ZERO {
                        return Err("The plane has no normal".into());
                    }
                    (source.slice(&[[n.x, n.y, n.z, -n.dot(*origin)]], &[], keep), Some(n), "the plane")
                }
                IntegrateOver::Iso { attribute: Some(a), level } => {
                    let points = to_points(values(a)?);
                    (source.iso_surface(&points, *level, keep), None, "the iso-surface")
                }
                _ => return Err("Choose the field of the iso-surface".into()),
            };
            let cols: Vec<&[f32]> = columns
                .iter()
                .map(|c| section.attrs.iter().find(|a| a.name == *c).map(|a| &a.values[..]).ok_or_else(|| format!("{c} is not on the surface")))
                .collect::<Result<_, _>>()?;
            let direction = match direction {
                Some(n) => Direction::Along(n),
                None => Direction::Normals(&section.normals),
            };
            Ok(report(modifier, columns, what, false, integrate_surface(&section.positions, &section.indices, &cols, direction)))
        }
    }
}

/// Integrate the field over the dataset the modifier is on, again when what it depends on has changed. The integral is
/// over the data as it is in the file (a transform is not applied), of the cells a threshold or a crinkle clip keeps.
pub(in crate::session) fn sync_integral(renderer: &Renderer, device: &wgpu::Device, queue: &wgpu::Queue, d: &mut Dataset, active: &[Modifier]) {
    let modifier = active.iter().find_map(|m| match &m.kind {
        ModifierKind::Integrate(i) if i.attribute.is_some() => Some(i.clone()),
        _ => None,
    });
    let (Some(modifier), Some(parent)) = (modifier, d.object) else {
        d.integral = None;
        return;
    };
    let volume = d.active_volume();
    let mask = d.shell.as_ref().and_then(|s| s.mask.clone());
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (format!("{modifier:?}"), d.shown, volume.as_ref().map(|v| Arc::as_ptr(v) as usize), mask.as_ref().map(|m| Arc::as_ptr(m) as usize)).hash(&mut hasher);
    d.calcs.iter().for_each(|c| (&c.name, &c.expr).hash(&mut hasher));
    let key = hasher.finish();
    if d.integral.as_ref().is_some_and(|(k, _)| *k == key) {
        return;
    }
    let result = match &volume {
        Some(v) => over_volume(v, &d.calcs, &modifier, mask.as_ref().map(|m| &m[..])),
        None => surface_integral(renderer, device, queue, d, parent, &modifier),
    };
    d.integral = Some((key, result.map(Arc::new)));
}

/// The integral over the triangles of a surface mesh.
fn surface_integral(
    renderer: &Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    d: &Dataset,
    parent: u64,
    modifier: &Integrate,
) -> Result<IntegralReport, String> {
    if modifier.over != IntegrateOver::Data {
        return Err("A plane or an iso-surface needs a volume mesh".into());
    }
    let attribute = modifier.attribute.as_deref().ok_or("Choose a field")?;
    let indices = d.topology.as_ref().and_then(|t| t.indices.clone()).ok_or("There are no triangles")?;
    let positions: Vec<Vec3> = if d.is_animated() {
        d.frame_positions().cloned()
    } else {
        match &d.rest {
            Some((rest, _)) => Some(rest.as_ref().clone()),
            None => renderer.read_positions(device, queue, parent),
        }
    }
    .ok_or("The surface is not loaded yet")?;
    let columns = components(&d.attr_names, attribute);
    let values: Vec<&[f32]> =
        columns.iter().map(|c| d.shown_attr(c).map(|a| &a.values[..]).ok_or_else(|| format!("{c} is not loaded yet"))).collect::<Result<_, _>>()?;
    Ok(report(modifier, columns, "the surface", false, integrate_surface(&positions, &indices, &values, Direction::Winding)))
}
