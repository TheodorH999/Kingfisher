//! Volume rendering.
use super::analysis::write_sheet_frames;
use super::*;
use kf_render::{Camera, Representation};

const N: usize = 12;

/// A box of N³ hexahedra from 0 to 1 whose point value `blob` is high in the middle and 0 on the surface,
/// with the number of the layer as cell data.
fn blob_file(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kf-volume-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = N + 1;
    let mut out = format!("# vtk DataFile Version 3.0\nblob\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS {} float\n", p * p * p);
    let mut values = String::new();
    for k in 0..p {
        for j in 0..p {
            for i in 0..p {
                let at = |n: usize| n as f32 / N as f32;
                out += &format!("{} {} {}\n", at(i), at(j), at(k));
                let bump = |n: usize| (std::f32::consts::PI * at(n)).sin().max(0.0);
                values += &format!("{}\n", 1000.0 * bump(i) * bump(j) * bump(k));
            }
        }
    }
    out += &format!("CELLS {} {}\n", N * N * N, N * N * N * 9);
    let id = |i: usize, j: usize, k: usize| i + p * (j + p * k);
    let mut layers = String::new();
    for k in 0..N {
        for j in 0..N {
            for i in 0..N {
                out += &format!(
                    "8 {} {} {} {} {} {} {} {}\n",
                    id(i, j, k),
                    id(i + 1, j, k),
                    id(i + 1, j + 1, k),
                    id(i, j + 1, k),
                    id(i, j, k + 1),
                    id(i + 1, j, k + 1),
                    id(i + 1, j + 1, k + 1),
                    id(i, j + 1, k + 1)
                );
                layers += &format!("{k}\n");
            }
        }
    }
    out += &format!("CELL_TYPES {}\n{}", N * N * N, "12\n".repeat(N * N * N));
    out += &format!("POINT_DATA {}\nSCALARS blob float 1\nLOOKUP_TABLE default\n{values}", p * p * p);
    out += &format!("CELL_DATA {}\nSCALARS layer float 1\nLOOKUP_TABLE default\n{layers}", N * N * N);
    let path = dir.join("blob.vtk");
    std::fs::write(&path, out).unwrap();
    path
}

#[test]
fn a_volume_mesh_can_be_rendered_as_a_volume() {
    let Some((dev, q)) = gpu() else { return };
    let path = blob_file("render");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let (ds, obj) = (s.datasets[0].id, s.datasets[0].object.unwrap());
    s.datasets[0].color_by = ColorBy::Attribute("blob".into());
    let update = |s: &mut Session| {
        for _ in 0..3 {
            s.update(&ctx, &dev, &q, 0.0)
        }
    };
    update(&mut s);
    assert!(s.datasets[0].has_cells() && !s.renderer.has_volume(obj));
    // The surface holds zeros only.
    assert!(s.renderer.object(obj).unwrap().style.scalar_range[1] < 1.0);

    s.renderer.object_mut(obj).unwrap().style.representation = Representation::Volume;
    s.renderer.object_mut(obj).unwrap().style.volume_resolution = 64;
    update(&mut s);
    assert!(s.renderer.has_volume(obj) && s.renderer.object(obj).unwrap().as_volume);
    assert_eq!(s.datasets[0].volume_note(), Some(Ok([64, 64, 64])));
    let range = s.renderer.object(obj).unwrap().style.scalar_range;
    assert!(range[1] > 950.0 && range[0] < 50.0, "the range is that of the inside: {range:?}");

    // The middle of the picture is fog of the high values, the corners are background.
    s.renderer.overlays = false;
    s.renderer.background = [[0.0; 3]; 2];
    let mut camera = Camera::default();
    camera.fit(&s.renderer.scene_bounds());
    const SIZE: usize = 200;
    let shot = |s: &Session, name: &str| {
        let rgba = s.renderer.render_to_rgba(&dev, &q, &camera, [SIZE as u32; 2], false);
        if let Some(out) = std::env::var_os("KF_PICTURES") {
            crate::capture::write_png(&PathBuf::from(out).join(format!("{name}.png")), [SIZE as u32; 2], &rgba).unwrap();
        }
        rgba
    };
    let at = |rgba: &[u8], x: usize, y: usize| {
        let i = 4 * (y * SIZE + x);
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    let light = |c: [u8; 3]| c.iter().map(|&v| v as u32).sum::<u32>();
    let fog = shot(&s, "volume");
    assert!(light(at(&fog, SIZE / 2, SIZE / 2)) > 150, "{:?}", at(&fog, SIZE / 2, SIZE / 2));
    assert_eq!(at(&fog, 2, 2), [0; 3]);
    // Turbo: red for high values in the middle.
    let mid = at(&fog, SIZE / 2, SIZE / 2);
    assert!(mid[0] > mid[2], "{mid:?}");

    // Thinner fog is darker over black; nothing shows if only the very top of the range would.
    s.renderer.object_mut(obj).unwrap().style.volume_density = 0.1;
    assert!(light(at(&shot(&s, "thin"), SIZE / 2, SIZE / 2)) < light(mid));
    s.renderer.object_mut(obj).unwrap().style.volume_density = 1.0;

    // A solid wall facing the camera hides what is behind it: all the fog, half of it or none.
    let toward = (camera.eye() - camera.target).normalize();
    let (right, up) = (toward.any_orthonormal_vector(), toward.cross(toward.any_orthonormal_vector()));
    let wall = |s: &mut Session, offset: f32| {
        let c = camera.target + toward * offset;
        let positions: Vec<Vec3> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().map(|&(a, b)| c + right * a + up * b).collect();
        let mesh = kf_core::TriMesh { normals: vec![toward; 4], positions, indices: vec![0, 1, 2, 0, 2, 3], ..Default::default() };
        let id = s.renderer.add(&dev, &Geometry::Mesh(mesh));
        let with = at(&s.renderer.render_to_rgba(&dev, &q, &camera, [SIZE as u32; 2], false), SIZE / 2, SIZE / 2);
        s.renderer.object_mut(obj).unwrap().style.visible = false;
        let alone = at(&s.renderer.render_to_rgba(&dev, &q, &camera, [SIZE as u32; 2], false), SIZE / 2, SIZE / 2);
        s.renderer.object_mut(obj).unwrap().style.visible = true;
        s.renderer.remove(id);
        let difference: u32 = (0..3).map(|i| with[i].abs_diff(alone[i]) as u32).sum();
        difference
    };
    let (in_front, middle, behind) = (wall(&mut s, 1.5), wall(&mut s, 0.0), wall(&mut s, -1.5));
    assert_eq!(in_front, 0);
    assert!(middle > 20 && behind > middle, "{middle} {behind}");

    // A transparent picture keeps the fog and nothing else.
    let clear = s.renderer.render_to_rgba(&dev, &q, &camera, [SIZE as u32; 2], true);
    assert_eq!(clear[3], 0);
    assert!(clear[4 * (SIZE / 2 * SIZE + SIZE / 2) + 3] > 100);

    // A clip plane cuts the fog: keeping x <= 0.1 leaves little of it.
    let clip = s.add_modifier(ds, None, NewModifier::ClipPlane).unwrap();
    let set = |s: &mut Session, id: u64, origin: Vec3, normal: Vec3| {
        let m = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == id).unwrap();
        let ModifierKind::ClipPlane(c) = &mut m.kind else { panic!() };
        (c.origin, c.normal, c.invert) = (origin, normal, false);
    };
    set(&mut s, clip, Vec3::new(0.08, 0.0, 0.0), Vec3::NEG_X);
    update(&mut s);
    assert!(s.renderer.has_volume(obj));
    let clipped = shot(&s, "clipped");
    let total = |rgba: &[u8]| rgba.as_chunks::<4>().0.iter().map(|c| light([c[0], c[1], c[2]]) as u64).sum::<u64>();
    assert!(total(&clipped) < total(&fog) / 4);
    s.remove_modifier(ds, clip);
    update(&mut s);

    // A threshold leaves cells out of the grid.
    let threshold = s.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    let m = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == threshold).unwrap();
    m.kind = ModifierKind::Threshold(Threshold { attribute: Some("layer".into()), lo: 0.0, hi: 2.0, log: false, invert: false });
    update(&mut s);
    let cut = s.renderer.object(obj).unwrap().style.scalar_range;
    assert!(cut[1] < 800.0, "only the lower layers are left: {cut:?}");
    shot(&s, "threshold");
    s.remove_modifier(ds, threshold);

    // Calculated values are worked out inside the cells, also from cell data.
    add_calculator(&mut s, ds, "twice", "2 * blob");
    add_calculator(&mut s, ds, "up", "layer + 1");
    add_calculator(&mut s, ds, "both", "layer * 0 + blob");
    for (name, top) in [("twice", 2000.0), ("up", N as f32), ("both", 1000.0)] {
        update(&mut s);
        s.datasets[0].color_by = ColorBy::Attribute(name.into());
        update(&mut s);
        assert!(s.renderer.has_volume(obj), "{name}: {:?}", s.datasets[0].volume_note());
        let r = s.renderer.object(obj).unwrap().style.scalar_range;
        assert!((r[1] - top).abs() < 0.05 * top, "{name}: {r:?}");
    }

    // The settings are part of what a session saves.
    let style = &mut s.renderer.object_mut(obj).unwrap().style;
    (style.volume_density, style.volume_from, style.volume_to) = (3.0, 0.25, 0.75);
    let saved = crate::persist::SavedStyle::of(style, &[]);
    let mut other = style.clone();
    (other.representation, other.volume_density, other.volume_from, other.volume_to, other.volume_resolution) = (Representation::Surface, 1.0, 0.0, 1.0, 256);
    saved.apply(&mut other, &[]);
    assert_eq!(
        (other.representation, other.volume_density, other.volume_from, other.volume_to, other.volume_resolution),
        (Representation::Volume, 3.0, 0.25, 0.75, 64)
    );

    // A slice takes the volume's place, and the surface comes back when asked for.
    s.datasets[0].color_by = ColorBy::Attribute("blob".into());
    let slice = s.add_modifier(ds, None, NewModifier::Slice).unwrap();
    update(&mut s);
    assert!(!s.renderer.has_volume(obj));
    s.remove_modifier(ds, slice);
    update(&mut s);
    assert!(s.renderer.has_volume(obj));
    s.renderer.object_mut(obj).unwrap().style.representation = Representation::Surface;
    update(&mut s);
    assert!(!s.renderer.has_volume(obj) && !s.renderer.object(obj).unwrap().as_volume);
    assert!(s.renderer.object(obj).unwrap().style.scalar_range[1] < 1.0);
    std::fs::remove_dir_all(path.parent().unwrap()).ok();
}

#[test]
fn an_iso_surface_is_cut_where_a_value_is_reached_also_of_a_calculated_one() {
    let Some((dev, q)) = gpu() else { return };
    let path = blob_file("iso");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let (ds, obj) = (s.datasets[0].id, s.datasets[0].object.unwrap());
    let update = |s: &mut Session| {
        for _ in 0..3 {
            s.update(&ctx, &dev, &q, 0.0)
        }
    };
    assert!(any_fits([&s.datasets[0]], NewModifier::Isosurface));
    let m = s.add_modifier(ds, None, NewModifier::Isosurface).unwrap();
    let ModifierKind::Isosurface(first) = s.modifiers_of(ds.into()).unwrap()[0].kind.clone() else { panic!() };
    assert!(first.attribute.is_some() && first.hide_data);
    let set = |s: &mut Session, name: &str, level: f32, hide: bool| {
        if let Some(ModifierKind::Isosurface(i)) = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == m).map(|x| &mut x.kind) {
            (i.attribute, i.levels, i.hide_data) = (Some(name.into()), vec![IsoLevel { value: level, opacity: 1.0 }], hide);
            i.smooth = true;
        }
    };
    set(&mut s, "blob", 500.0, true);
    update(&mut s);
    let iso = s.datasets[0].iso.first().expect("a surface");
    let (vertices, o) = (iso.attrs[0].values.len(), iso.object.unwrap());
    assert!(vertices > 100);
    // It lies at the level, inside the box, and the data steps aside.
    let blob = iso.attrs.iter().find(|a| a.name == "blob").unwrap();
    assert!(blob.values.iter().all(|v| (v - 500.0).abs() < 1.0), "{:?}", &blob.values[..4]);
    assert!(s.renderer.object(obj).unwrap().masked && !s.renderer.object(o).unwrap().masked);
    // Smooth by default, whatever the data itself is shaded like; facet by facet when asked.
    s.renderer.object_mut(obj).unwrap().style.flat_shading = true;
    update(&mut s);
    assert!(!s.renderer.object(o).unwrap().style.flat_shading);
    if let Some(ModifierKind::Isosurface(i)) = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == m).map(|x| &mut x.kind) {
        i.smooth = false;
    }
    update(&mut s);
    assert!(s.renderer.object(o).unwrap().style.flat_shading);
    set(&mut s, "blob", 500.0, true);
    let b = s.renderer.object(o).unwrap().bounds;
    assert!(b.min.min_element() > 0.0 && b.max.max_element() < 1.0, "{b:?}");
    // Without hiding, the data stays.
    set(&mut s, "blob", 500.0, false);
    update(&mut s);
    assert!(!s.renderer.object(obj).unwrap().masked);
    // A calculated attribute has its surfaces too: twice the blob at twice the level is the same surface.
    let c = s.add_modifier(ds, None, NewModifier::Calculator).unwrap();
    if let ModifierKind::Calculator(x) = &mut s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == c).unwrap().kind {
        (x.name, x.expr) = ("twice".into(), "blob * 2".into());
    }
    set(&mut s, "twice", 1000.0, true);
    update(&mut s);
    let again = &s.datasets[0].iso[0];
    assert_eq!(again.attrs.iter().find(|a| a.name == "blob").unwrap().values.len(), vertices);
    // Colored by an attribute it carries, the surface is colored by it.
    s.datasets[0].color_by = ColorBy::Attribute("blob".into());
    update(&mut s);
    assert_eq!(s.datasets[0].iso[0].scalar.as_deref(), Some("blob"));
    // Also by data on the cells (the layer of each cell), averaged to the points for the surface.
    s.datasets[0].color_by = ColorBy::Attribute("layer".into());
    update(&mut s);
    let layer = s.datasets[0].iso[0].attrs.iter().find(|a| a.name == "layer").expect("the surface carries the cell data it is colored by");
    assert!(layer.values.len() > 100 && layer.values.iter().all(|v| (0.0..N as f32).contains(v)));
    assert_eq!(s.datasets[0].iso[0].scalar.as_deref(), Some("layer"));
    s.datasets[0].color_by = ColorBy::Attribute("blob".into());
    update(&mut s);
    // Several levels make several surfaces, each as opaque as asked; fewer levels take the last away.
    if let Some(ModifierKind::Isosurface(i)) = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == m).map(|x| &mut x.kind) {
        (i.attribute, i.levels) = (Some("blob".into()), vec![IsoLevel { value: 300.0, opacity: 0.25 }, IsoLevel { value: 600.0, opacity: 1.0 }]);
    }
    update(&mut s);
    assert_eq!(s.datasets[0].iso.len(), 2);
    assert!(s.modifier_stats().contains("iso ") && s.datasets[0].iso_timing.is_some_and(|t| t.levels == 2));
    // The selection outline goes round the iso-surfaces too.
    let outlined = s.outline_objects(s.datasets[0].id);
    assert!(s.datasets[0].iso.iter().filter_map(|c| c.object).count() == 2 && s.datasets[0].iso.iter().filter_map(|c| c.object).all(|o| outlined.contains(&o)));
    let (o1, o2) = (s.datasets[0].iso[0].object.unwrap(), s.datasets[0].iso[1].object.unwrap());
    assert!(o1 != o2 && s.renderer.object(o1).unwrap().style.opacity == 0.25 && s.renderer.object(o2).unwrap().style.opacity == 1.0);
    if let Some(ModifierKind::Isosurface(i)) = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == m).map(|x| &mut x.kind) {
        i.levels.pop();
    }
    update(&mut s);
    assert_eq!(s.datasets[0].iso.len(), 1);
    assert!(s.renderer.object(o2).is_none() && s.renderer.object(o1).is_some());
    // Taking the modifier away takes the surface with it, and brings the data back.
    s.remove_modifier(ds, m);
    update(&mut s);
    assert!(s.datasets[0].iso.is_empty() && !s.renderer.object(obj).unwrap().masked);
    assert!(s.renderer.object(o1).is_none());
    let _ = std::fs::remove_file(path);
}

#[test]
fn the_quality_of_cells_and_triangles_is_measured_as_data() {
    let Some((dev, q)) = gpu() else { return };
    let path = blob_file("quality");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    let update = |s: &mut Session| {
        for _ in 0..3 {
            s.update(&ctx, &dev, &q, 0.0)
        }
    };
    assert!(any_fits([&s.datasets[0]], NewModifier::Quality));
    let m = s.add_modifier(ds, None, NewModifier::Quality).unwrap();
    update(&mut s);
    // The cells of a volume mesh: cubes, each as good as can be.
    let names = s.datasets[0].size_attr_names();
    assert!(kf_core::QUALITY_NAMES.iter().all(|n| names.iter().any(|x| x == n)), "{names:?}");
    let r = s.datasets[0].quality_report().expect("a report");
    assert_eq!((r.count, r.inverted), (N * N * N, 0));
    assert!((r.edge_ratio.unwrap().max - 1.0).abs() < 1e-3 && (r.scaled_jacobian.unwrap().min - 1.0).abs() < 1e-3);
    assert!((r.min_angle.unwrap().min - 90.0).abs() < 0.1);
    // They can be colored by, and are given up with the modifier.
    s.datasets[0].color_by = ColorBy::Attribute("scaled Jacobian".into());
    update(&mut s);
    assert!(s.datasets[0].any_attr("scaled Jacobian").is_some());
    s.remove_modifier(ds, m);
    update(&mut s);
    assert!(s.datasets[0].size_attr_names().is_empty() && s.datasets[0].quality_report().is_none());
    assert_eq!(s.datasets[0].color_by, ColorBy::Solid);
    let _ = std::fs::remove_file(path);

    // A surface of right triangles gets the worst of them at each vertex.
    let root = std::env::temp_dir().join(format!("kf-quality-{}", std::process::id()));
    write_sheet_frames(&root, 1, 4, 1.0, 0.0);
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![root.join("f_0000.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    let m = s.add_modifier(ds, None, NewModifier::Quality).unwrap();
    update(&mut s);
    let r = s.datasets[0].quality_report().expect("a report");
    assert_eq!(r.count, 32);
    assert!(
        (r.edge_ratio.unwrap().max - 2.0f32.sqrt()).abs() < 1e-3
            && (r.min_angle.unwrap().min - 45.0).abs() < 0.1
            && (r.max_angle.unwrap().max - 90.0).abs() < 0.1
    );
    let edge = s.datasets[0].static_attrs.iter().find(|a| a.name == "edge ratio").expect("data at the vertices");
    assert_eq!(edge.values.len(), 25);
    assert!(edge.values.iter().all(|v| (v - 2.0f32.sqrt()).abs() < 1e-3));
    assert!(s.datasets[0].attr_names.iter().any(|n| n == "min angle"));
    s.remove_modifier(ds, m);
    update(&mut s);
    assert!(s.datasets[0].static_attrs.iter().all(|a| !kf_core::QUALITY_NAMES.contains(&a.name.as_str())));
    assert!(!s.datasets[0].attr_names.iter().any(|n| n == "min angle") && s.datasets[0].quality_report().is_none());
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn an_openfoam_case_opens_as_a_sequence_of_its_times_with_its_cell_fields() {
    let Some((dev, q)) = gpu() else { return };
    let case = std::env::temp_dir().join(format!("kf-foam-case-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&case);
    let mesh = case.join("constant").join("polyMesh");
    std::fs::create_dir_all(&mesh).unwrap();
    let head = |class: &str, object: &str| format!("FoamFile\n{{\n    version 2.0;\n    format ascii;\n    class {class};\n    object {object};\n}}\n");
    // One cube.
    let corners = ["0 0 0", "1 0 0", "1 1 0", "0 1 0", "0 0 1", "1 0 1", "1 1 1", "0 1 1"];
    std::fs::write(
        mesh.join("points"),
        format!("{}8\n(\n{}\n)\n", head("vectorField", "points"), corners.iter().map(|c| format!("({c})")).collect::<Vec<_>>().join("\n")),
    )
    .unwrap();
    let faces = kf_core::volume::faces_of(kf_core::volume::HEX);
    std::fs::write(
        mesh.join("faces"),
        format!(
            "{}6\n(\n{}\n)\n",
            head("faceList", "faces"),
            faces.iter().map(|f| format!("4({} {} {} {})", f[0], f[1], f[2], f[3])).collect::<Vec<_>>().join("\n")
        ),
    )
    .unwrap();
    std::fs::write(mesh.join("owner"), format!("{}6\n(\n0\n0\n0\n0\n0\n0\n)\n", head("labelList", "owner"))).unwrap();
    std::fs::write(mesh.join("neighbour"), format!("{}0\n(\n)\n", head("labelList", "neighbour"))).unwrap();
    for t in 0..3 {
        let dir = case.join(t.to_string());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("p"), format!("{}dimensions [0 0 0 0 0 0 0];\ninternalField uniform {};\n", head("volScalarField", "p"), t * 10)).unwrap();
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![case.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let d = &s.datasets[0];
    assert_eq!(d.frames.len(), 3);
    assert!(d.name.starts_with("kf-foam-case"), "{}", d.name);
    assert!(d.active_volume().is_some_and(|v| *v.types == vec![kf_core::volume::HEX]));
    assert!(d.active_volume().is_some_and(|v| v.cell_attrs.iter().any(|a| a.name == "p")));
    let _ = std::fs::remove_dir_all(&case);
}

#[test]
fn an_ensight_case_with_time_steps_opens_as_a_sequence() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-ensight-case-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // One cube, and a value at its points that changes from step to step.
    let mut geo = String::from("g\ng\nnode id off\nelement id off\npart\n1\ncube\ncoordinates\n8\n");
    let corners = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]];
    for axis in 0..3 {
        for c in &corners {
            geo += &format!("{}\n", c[axis]);
        }
    }
    geo += "hexa8\n1\n1 2 3 4 5 6 7 8\n";
    std::fs::write(dir.join("c.geo"), geo).unwrap();
    for step in 0..3 {
        let values: String = (0..8).map(|i| format!("{}\n", i + step * 10)).collect();
        std::fs::write(dir.join(format!("p.{step}")), format!("d\npart\n1\ncoordinates\n{values}")).unwrap();
    }
    let case = dir.join("c.case");
    std::fs::write(&case, "FORMAT\ntype: ensight gold\nGEOMETRY\nmodel: c.geo\nVARIABLE\nscalar per node: 1 p p.*\nTIME\ntime set: 1\nnumber of steps: 3\nfilename start number: 0\nfilename increment: 1\ntime values: 0 1 2\n").unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![case]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let d = &s.datasets[0];
    assert_eq!(d.frames.len(), 3);
    assert_eq!(d.frames.iter().map(|f| f.number).collect::<Vec<_>>(), vec![0, 1, 2]);
    assert!(d.active_volume().is_some_and(|v| *v.types == vec![kf_core::volume::HEX]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same box with a flow instead of the blob: along x, turning towards +y with height (`flow`, a vector at the points).
fn flow_file(tag: &str) -> PathBuf {
    let blob = blob_file(tag);
    let text = std::fs::read_to_string(&blob).unwrap();
    let (head, rest) = text.split_once("POINT_DATA").unwrap();
    let (_, cells) = rest.split_once("CELL_DATA").unwrap();
    let p = N + 1;
    let mut vectors = String::new();
    for k in 0..p {
        for _ in 0..p * p {
            vectors += &format!("1 {} 0\n", k as f32 / N as f32 * 0.5);
        }
    }
    let out = format!("{head}POINT_DATA {}\nVECTORS flow float\n{vectors}CELL_DATA{cells}", p * p * p);
    std::fs::write(&blob, out).unwrap();
    blob
}

#[test]
fn streamlines_of_a_sequence_with_the_same_mesh_reuse_the_grid_but_follow_the_new_data() {
    let Some((dev, q)) = gpu() else { return };
    let first = flow_file("streams-seq");
    let text = std::fs::read_to_string(&first).unwrap();
    // The second frame: the same mesh, twice the speed.
    let (head, vectors) = text.split_once("VECTORS flow float\n").unwrap();
    let (vectors, tail) = vectors.split_once("CELL_DATA").unwrap();
    let faster: String =
        vectors.lines().map(|l| l.split(' ').map(|v| (v.parse::<f32>().unwrap() * 2.0).to_string()).collect::<Vec<_>>().join(" ") + "\n").collect();
    let dir = first.parent().unwrap().to_path_buf();
    let (a, b) = (dir.join("flow_0.vtk"), dir.join("flow_1.vtk"));
    std::fs::write(&a, &text).unwrap();
    std::fs::write(&b, format!("{head}VECTORS flow float\n{faster}CELL_DATA{tail}")).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![a, b]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 1 && s.datasets[0].shown == Some(0));
    let ds = s.datasets[0].id;
    s.add_modifier(ds, None, NewModifier::Streamlines).unwrap();
    s.datasets[0].color_by = ColorBy::Attribute("flow magnitude".into());
    for _ in 0..4 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    let speed = |s: &Session| s.datasets[0].streams.as_ref().unwrap().attrs[0].values.clone();
    let t = s.datasets[0].stream_timing.expect("timed");
    assert!(!t.reused && t.total > 0.0 && speed(&s).iter().all(|v| (0.99..1.2).contains(v)));
    assert!(s.modifier_stats().contains("\nstreamlines ") && s.modifier_stats().contains("frame sync"));
    // The next frame brings a volume of its own, but its points and cells are the same: the grid stays, the lines are new.
    s.timeline.cur = 1;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown == Some(1));
    for _ in 0..4 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    assert!(s.datasets[0].stream_timing.expect("timed").reused, "{}", s.modifier_stats());
    let faster = speed(&s);
    assert!(faster.len() > 100 && faster.iter().all(|v| (1.98..2.4).contains(v)), "{:?}", &faster[..4]);
    assert!(s.modifier_stats().contains("reused"));
    // The two frames hold one copy of the mesh between them, each its own data.
    let d = &s.datasets[0];
    let mesh = |i: usize| d.cache[&i].data.mesh.clone().expect("a mesh of its own");
    let (m0, m1) = (mesh(0), mesh(1));
    let (v0, v1) = (m0.volume.as_ref().unwrap(), m1.volume.as_ref().unwrap());
    assert!(Arc::ptr_eq(&m0.indices, &m1.indices) && Arc::ptr_eq(&v0.conn, &v1.conn) && Arc::ptr_eq(&v0.positions, &v1.positions));
    assert_ne!(v0.point_attrs[0].values, v1.point_attrs[0].values, "the data is not shared");
    let one = d.cache[&0].data.byte_size();
    assert!(s.cached_bytes() < 2 * one, "{} vs {}", s.cached_bytes(), 2 * one);
}

#[test]
fn streamlines_follow_a_vector_through_a_volume_mesh() {
    let Some((dev, q)) = gpu() else { return };
    let path = flow_file("streams");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    assert!(any_fits([&s.datasets[0]], NewModifier::Streamlines));
    let m = s.add_modifier(ds, None, NewModifier::Streamlines).unwrap();
    let ModifierKind::Streamlines(x) = s.modifiers_of(ds.into()).unwrap()[0].kind.clone() else { panic!() };
    assert_eq!(x.vector.as_deref(), Some("flow"));
    for _ in 0..3 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    let lines = s.datasets[0].streams.as_ref().and_then(|c| c.object).expect("lines");
    // They are drawn as lines, whatever the mesh looks like.
    let o = s.renderer.object(lines).unwrap();
    assert_eq!((o.style.representation, o.style.opacity), (Representation::Wireframe, 1.0));
    // Coloured by the speed, every point of the lines has it: at least the 1 of the flow along x, and not much more.
    s.datasets[0].color_by = ColorBy::Attribute("flow magnitude".into());
    for _ in 0..3 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    let speed = &s.datasets[0].streams.as_ref().unwrap().attrs[0].values;
    assert!(speed.len() > 100 && speed.iter().all(|v| (0.99..1.2).contains(v)), "{} {:?}", speed.len(), &speed[..4]);
    // A cutoff length shortens the lines, and the seeds can be marked.
    let full = speed.len();
    assert!(s.datasets[0].stream_seeds.is_none());
    if let Some(ModifierKind::Streamlines(x)) = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == m).map(|x| &mut x.kind) {
        (x.cutoff, x.show_seeds) = (Some(0.2), true);
    }
    for _ in 0..3 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    let cut = s.datasets[0].streams.as_ref().unwrap().attrs[0].values.len();
    assert!(cut * 2 < full, "{cut} points with the cutoff, {full} without");
    assert!(s.datasets[0].stream_seeds.as_ref().is_some_and(|c| c.object.is_some()));
    if let Some(ModifierKind::Streamlines(x)) = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == m).map(|x| &mut x.kind) {
        (x.cutoff, x.show_seeds) = (None, false);
    }
    for _ in 0..3 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    assert!(s.datasets[0].stream_seeds.is_none());
    // Seen: the lines are in the picture, with the mesh out of the way.
    let camera = Camera { target: Vec3::splat(0.5), distance: 3.0, ..Camera::default() };
    let with = s.renderer.render_to_rgba(&dev, &q, &camera, [128, 128], false);
    let obj = s.datasets[0].object.unwrap();
    s.renderer.object_mut(obj).unwrap().style.visible = false;
    s.modifiers_of_mut(ds.into()).unwrap()[0].enabled = false;
    for _ in 0..3 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    let without = s.renderer.render_to_rgba(&dev, &q, &camera, [128, 128], false);
    let differing = with.as_chunks::<4>().0.iter().zip(without.as_chunks::<4>().0.iter()).filter(|(a, b)| a != b).count();
    assert!(differing > 30, "{differing} pixels show the lines");
    s.modifiers_of_mut(ds.into()).unwrap()[0].enabled = true;
    s.renderer.object_mut(obj).unwrap().style.visible = true;
    for _ in 0..3 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    // The mesh steps aside by default, and comes back when asked to show.
    let obj = s.datasets[0].object.unwrap();
    assert!(s.renderer.object(obj).unwrap().masked);
    if let Some(ModifierKind::Streamlines(x)) = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == m).map(|x| &mut x.kind) {
        x.show_data = true;
    }
    for _ in 0..3 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    assert!(!s.renderer.object(obj).unwrap().masked);
    // Removing the modifier removes the lines.
    s.remove_modifier(ds, m);
    for _ in 0..3 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    assert!(s.datasets[0].streams.is_none());
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn forgetting_a_colormap_puts_what_used_it_back_on_turbo() {
    let Some((dev, q)) = gpu() else { return };
    let path = blob_file("forget");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let cm = s.renderer.add_custom_colormap(&q, "mine", "/maps/mine.txt", vec![[1, 2, 3]; kf_render::LUT_WIDTH]).unwrap();
    let obj = s.datasets[0].object.unwrap();
    s.renderer.object_mut(obj).unwrap().style.colormap = cm;
    assert!(s.forget_colormap(cm));
    assert_eq!(s.renderer.object(obj).unwrap().style.colormap, kf_render::Colormap::Turbo);
    assert!(s.renderer.custom_colormaps().is_empty());
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn resetting_the_display_brings_every_choice_back_to_its_default() {
    let Some((dev, q)) = gpu() else { return };
    let path = blob_file("reset");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let obj = s.datasets[0].object.unwrap();
    let fresh = s.renderer.object(obj).unwrap().style.clone();
    {
        let st = &mut s.renderer.object_mut(obj).unwrap().style;
        (st.colormap, st.reverse_map, st.opacity, st.log_scale, st.below) = (kf_render::Colormap::Viridis, true, 0.3, true, Some([0.0; 3]));
    }
    (s.renderer.highlights, s.renderer.background, s.renderer.grid.show, s.renderer.cavity.on) = (false, [[1.0; 3]; 2], false, true);
    let d = &mut s.datasets[0];
    (d.notation, d.manual_range, d.symmetric, d.color_by) = (Notation::Scientific, Some([1.0, 2.0]), true, ColorBy::Attribute("blob".into()));
    s.reset_display();
    let st = &s.renderer.object(obj).unwrap().style;
    assert_eq!((st.colormap, st.reverse_map, st.opacity, st.log_scale, st.below), (fresh.colormap, false, 1.0, false, None));
    assert!(s.renderer.highlights && s.renderer.grid.show && !s.renderer.cavity.on);
    assert_eq!(s.renderer.background, kf_render::DEFAULT_BACKGROUND);
    let d = &s.datasets[0];
    assert_eq!((d.notation, d.manual_range, d.symmetric, d.color_by.clone()), (Notation::Auto, None, false, ColorBy::Solid));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// A box of 5³ hexahedra whose point data is the velocity of a solid rotation about the z axis, `u = (−y, x, 0)`,
/// and a pressure `p = x²`.
fn swirl_file(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kf-swirl-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (n, p) = (5usize, 6usize);
    let mut out = format!("# vtk DataFile Version 3.0\nswirl\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS {} float\n", p * p * p);
    let (mut velocity, mut pressure) = (String::new(), String::new());
    for k in 0..p {
        for j in 0..p {
            for i in 0..p {
                let (x, y, z) = (i as f32 / n as f32, j as f32 / n as f32, k as f32 / n as f32);
                out += &format!("{x} {y} {z}\n");
                velocity += &format!("{} {x} 0\n", -y);
                pressure += &format!("{}\n", x * x);
            }
        }
    }
    out += &format!("CELLS {} {}\n", n * n * n, n * n * n * 9);
    let id = |i: usize, j: usize, k: usize| i + p * (j + p * k);
    for k in 0..n {
        for j in 0..n {
            for i in 0..n {
                let c = [
                    id(i, j, k),
                    id(i + 1, j, k),
                    id(i + 1, j + 1, k),
                    id(i, j + 1, k),
                    id(i, j, k + 1),
                    id(i + 1, j, k + 1),
                    id(i + 1, j + 1, k + 1),
                    id(i, j + 1, k + 1),
                ];
                out += &format!("8 {}\n", c.map(|v| v.to_string()).join(" "));
            }
        }
    }
    out += &format!("CELL_TYPES {}\n{}", n * n * n, "12\n".repeat(n * n * n));
    out += &format!("POINT_DATA {}\nVECTORS u float\n{velocity}SCALARS p float 1\nLOOKUP_TABLE default\n{pressure}", p * p * p);
    let path = dir.join("swirl.vtk");
    std::fs::write(&path, out).unwrap();
    path
}

#[test]
fn a_gradient_modifier_gives_the_cells_the_vorticity_q_and_lambda2_of_a_velocity() {
    let Some((dev, q)) = gpu() else { return };
    let path = swirl_file("vortex");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    let update = |s: &mut Session| {
        for _ in 0..3 {
            s.update(&ctx, &dev, &q, 0.0)
        }
    };
    update(&mut s);
    assert!(s.datasets[0].size_attr_names().is_empty(), "nothing is made until asked for");
    // The modifier starts on the velocity, the vector there is.
    let m = s.add_modifier(ds, None, NewModifier::Gradient).unwrap();
    let ModifierKind::Gradient(g) = &s.datasets[0].modifiers[0].kind else { panic!("a gradient") };
    assert_eq!(g.attribute.as_deref(), Some("u"));
    update(&mut s);
    let names = s.datasets[0].size_attr_names();
    for wanted in ["Q criterion", "vorticity_x", "vorticity_y", "vorticity_z", "vorticity magnitude", "lambda2"] {
        assert!(names.iter().any(|n| n == wanted), "{wanted} in {names:?}");
    }
    assert_eq!(s.datasets[0].made_by(m), names);
    let every = |s: &Session, name: &str, want: f32| {
        let v = s.datasets[0].active_volume().unwrap();
        let a = v.cell_attrs.iter().find(|a| a.name == name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(a.values.len(), 125);
        assert!(a.values.iter().all(|x| (x - want).abs() < 1e-3), "{name}: {:?}", &a.values[..3]);
    };
    // A solid rotation at 1 radian per second: the vorticity is 2 along z, Q is 1 and lambda2 is -1.
    every(&s, "Q criterion", 1.0);
    every(&s, "vorticity_z", 2.0);
    every(&s, "vorticity_x", 0.0);
    every(&s, "lambda2", -1.0);
    // They can be colored by and thresholded on, and a threshold on them finds them.
    assert!(s.datasets[0].attribute_ranges().iter().any(|(n, r)| n == "Q criterion" && (r.0 - 1.0).abs() < 1e-3));
    s.datasets[0].color_by = ColorBy::Attribute("Q criterion".into());
    update(&mut s);
    // The other things asked for.
    let ModifierKind::Gradient(g) = &mut s.datasets[0].modifiers[0].kind else { panic!() };
    g.outputs = kf_core::gradient::Outputs { tensor: true, divergence: true, q: false, vorticity: false, lambda2: false };
    g.method = kf_core::gradient::Method::LeastSquares;
    update(&mut s);
    let names = s.datasets[0].size_attr_names();
    assert!(names.contains(&"divergence".to_string()) && names.contains(&"grad_u_yx".to_string()) && !names.contains(&"Q criterion".to_string()));
    assert_eq!(s.datasets[0].color_by, ColorBy::Solid, "what it was colored by is gone");
    every(&s, "grad_u_yx", 1.0);
    every(&s, "grad_u_xy", -1.0);
    every(&s, "divergence", 0.0);
    // A scalar's gradient is a vector: p = x² has d/dx = 2x, which is 0.2 .. 1.8 over the cells.
    let ModifierKind::Gradient(g) = &mut s.datasets[0].modifiers[0].kind else { panic!() };
    g.attribute = Some("p".into());
    update(&mut s);
    let v = s.datasets[0].active_volume().unwrap();
    let gx = v.cell_attrs.iter().find(|a| a.name == "grad_p_x").expect("the gradient of p");
    assert!((gx.range.0 - 0.2).abs() < 1e-3 && (gx.range.1 - 1.8).abs() < 1e-3, "{:?}", gx.range);
    assert!(v.cell_attrs.iter().any(|a| a.name == "grad_p magnitude"));
    // An iso-surface can be cut through what a gradient made: x-derivative of p is 1 at x = 0.5.
    let iso = s.add_modifier(ds, None, NewModifier::Isosurface).unwrap();
    let ModifierKind::Isosurface(x) = &mut s.datasets[0].modifiers.iter_mut().find(|m| m.id == iso).unwrap().kind else { panic!() };
    x.attribute = Some("grad_p_x".into());
    x.levels = vec![IsoLevel { value: 1.0, opacity: 1.0 }];
    update(&mut s);
    assert!(s.datasets[0].iso.first().and_then(|c| c.object).is_some(), "the surface where the gradient is 1");
    s.remove_modifier(ds, iso);
    update(&mut s);
    // Removing the modifier takes what it made away again.
    s.remove_modifier(ds, m);
    update(&mut s);
    assert!(s.datasets[0].size_attr_names().is_empty() && s.datasets[0].made_by(m).is_empty());
    std::fs::remove_dir_all(path.parent().unwrap()).ok();
}

#[test]
fn a_plot_over_a_line_reads_a_volume_where_the_line_runs_and_leaves_a_gap_outside_of_it() {
    let Some((dev, q)) = gpu() else { return };
    let path = swirl_file("line");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    // From inside the box, out of it at the far side: u_y = x there.
    let ruler = s.add_line(glam::Vec3::new(0.1, 0.5, 0.5), glam::Vec3::new(1.5, 0.5, 0.5));
    assert_eq!(s.line_of(ruler), Some((glam::Vec3::new(0.1, 0.5, 0.5), glam::Vec3::new(1.5, 0.5, 0.5))));
    assert!(s.line_is_volume(ds));
    assert!(s.line_attributes(ds).iter().any(|n| n == "u_y"));
    let spec = crate::line_plot::Spec { count: 8, datasets: vec![ds], attributes: vec!["u_y".into(), "p".into(), "nothing".into()], ..Default::default() };
    let mut plot = crate::line_plot::LinePlot::new(ruler, spec);
    s.update_line_plot(&mut plot, &dev, &q);
    let samples = &plot.samples;
    assert_eq!(samples.distance.len(), 8);
    assert!((samples.distance[7] - 1.4).abs() < 1e-5);
    assert_eq!(samples.curves.len(), 2, "an attribute the data has not is left out");
    let u = &samples.curves[0].values;
    for (i, v) in u.iter().enumerate() {
        let x = 0.1 + samples.distance[i];
        if x <= 1.0 {
            assert!((v - x).abs() < 1e-4, "u_y at x={x}: {v}");
        } else {
            assert!(v.is_nan(), "outside the box at x={x}: {v}");
        }
    }
    // What the calculator makes of the data can be plotted too, though the volume does not hold it.
    let c = s.add_modifier(ds, None, NewModifier::Calculator).unwrap();
    if let ModifierKind::Calculator(x) = &mut s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == c).unwrap().kind {
        (x.name, x.expr) = ("twice".into(), "u_y * 2".into());
    }
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].attr_names.iter().any(|n| n == "twice"));
    assert!(s.line_attributes(ds).iter().any(|n| n == "twice"));
    plot.spec.attributes = vec!["twice".into()];
    s.update_line_plot(&mut plot, &dev, &q);
    let twice = &plot.samples.curves[0].values;
    assert!((twice[0] - 2.0 * 0.1).abs() < 1e-3 && twice[7].is_nan(), "{twice:?}");
    plot.spec.attributes = vec!["u_y".into(), "p".into(), "nothing".into()];
    s.update_line_plot(&mut plot, &dev, &q);
    // Unchanged settings read nothing again; a change does.
    let key = plot.key;
    s.update_line_plot(&mut plot, &dev, &q);
    assert_eq!(plot.key, key);
    plot.spec.count = 3;
    s.update_line_plot(&mut plot, &dev, &q);
    assert_eq!(plot.samples.distance.len(), 3);
    // Moving the ruler samples along the new line.
    s.rulers[0].b = glam::Vec3::new(0.6, 0.5, 0.5);
    s.update_line_plot(&mut plot, &dev, &q);
    assert!((plot.samples.curves[0].values[2] - 0.6).abs() < 1e-4);
}

#[test]
fn an_integral_modifier_adds_a_field_up_over_the_cells_a_plane_and_an_iso_surface() {
    let Some((dev, q)) = gpu() else { return };
    let path = swirl_file("integral");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    let update = |s: &mut Session| {
        for _ in 0..3 {
            s.update(&ctx, &dev, &q, 0.0)
        }
    };
    update(&mut s);
    assert!(s.datasets[0].integral_report().is_none(), "nothing is worked out until asked for");
    s.add_modifier(ds, None, NewModifier::Integrate).unwrap();
    // It starts on the vector there is.
    let ModifierKind::Integrate(x) = &s.datasets[0].modifiers[0].kind else { panic!("an integral") };
    assert_eq!(x.attribute.as_deref(), Some("u"));
    update(&mut s);
    // The velocity of a solid rotation over the unit cube: the integral of (-y, x, 0) is (-1/2, 1/2, 0).
    let r = s.datasets[0].integral_report().expect("a report").expect("an integral");
    assert!(r.volume && r.integral.count == 125 && (r.integral.measure - 1.0).abs() < 1e-5);
    let t = &r.integral.totals;
    assert!((t[0] + 0.5).abs() < 1e-4 && (t[1] - 0.5).abs() < 1e-4 && t[2].abs() < 1e-6, "{t:?}");
    assert!(r.integral.flux.is_none());
    assert!(!r.text().contains("flux") && r.text().contains("u_x\t"));
    // A scalar: the mean of x² over the cube is a third.
    let ModifierKind::Integrate(x) = &mut s.datasets[0].modifiers[0].kind else { panic!() };
    x.attribute = Some("p".into());
    update(&mut s);
    let r = s.datasets[0].integral_report().unwrap().unwrap();
    assert!((r.integral.means()[0] - 1.0 / 3.0).abs() < 0.01, "{:?}", r.integral.means());
    // Through the plane x = 1/2: the flux of u is the integral of -y over it.
    let ModifierKind::Integrate(x) = &mut s.datasets[0].modifiers[0].kind else { panic!() };
    x.attribute = Some("u".into());
    x.over = IntegrateOver::Plane { origin: Vec3::new(0.5, 0.5, 0.5), normal: Vec3::X };
    update(&mut s);
    let r = s.datasets[0].integral_report().unwrap().unwrap();
    assert!(!r.volume && (r.integral.measure - 1.0).abs() < 1e-4);
    assert!((r.integral.flux.unwrap() + 0.5).abs() < 1e-4, "{:?}", r.integral.flux);
    // The other way round, the sign changes; through z = 1/2 nothing flows.
    let ModifierKind::Integrate(x) = &mut s.datasets[0].modifiers[0].kind else { panic!() };
    x.over = IntegrateOver::Plane { origin: Vec3::new(0.5, 0.5, 0.5), normal: -Vec3::X };
    update(&mut s);
    assert!((s.datasets[0].integral_report().unwrap().unwrap().integral.flux.unwrap() - 0.5).abs() < 1e-4);
    let ModifierKind::Integrate(x) = &mut s.datasets[0].modifiers[0].kind else { panic!() };
    x.over = IntegrateOver::Plane { origin: Vec3::new(0.5, 0.5, 0.5), normal: Vec3::Z };
    update(&mut s);
    assert!(s.datasets[0].integral_report().unwrap().unwrap().integral.flux.unwrap().abs() < 1e-5);
    // Over the iso-surface where p is a quarter (near x = 1/2), towards higher p, so towards +x.
    let ModifierKind::Integrate(x) = &mut s.datasets[0].modifiers[0].kind else { panic!() };
    x.over = IntegrateOver::Iso { attribute: Some("p".into()), level: 0.25 };
    update(&mut s);
    let r = s.datasets[0].integral_report().unwrap().unwrap();
    assert!((r.integral.measure - 1.0).abs() < 1e-3 && (r.integral.flux.unwrap() + 0.5).abs() < 1e-3, "{:?}", r.integral);
    // A plane that misses the mesh has nothing to integrate over, and says so.
    let ModifierKind::Integrate(x) = &mut s.datasets[0].modifiers[0].kind else { panic!() };
    x.over = IntegrateOver::Plane { origin: Vec3::new(5.0, 0.0, 0.0), normal: Vec3::X };
    update(&mut s);
    assert_eq!(s.datasets[0].integral_report().unwrap().unwrap().integral.count, 0);
    // Switching it off takes the numbers away.
    s.datasets[0].modifiers[0].enabled = false;
    update(&mut s);
    assert!(s.datasets[0].integral_report().is_none());
    std::fs::remove_dir_all(path.parent().unwrap()).ok();
}

#[test]
fn an_integral_modifier_over_a_surface_gives_its_area_and_the_flux_of_a_vector_through_it() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-integral-surface-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sheet.vtk");
    // A sheet of 2 x 1 in the plane z = 0, wound towards +z, with s = x and a flow of (0, 0, 3) through it.
    let vtk = "# vtk DataFile Version 3.0\nsheet\nASCII\nDATASET POLYDATA\nPOINTS 4 float\n0 0 0\n2 0 0\n2 1 0\n0 1 0\nPOLYGONS 2 8\n3 0 1 2\n3 0 2 3\nPOINT_DATA 4\nSCALARS s float 1\nLOOKUP_TABLE default\n0 2 2 0\nVECTORS flow float\n0 0 3\n0 0 3\n0 0 3\n0 0 3\n";
    std::fs::write(&path, vtk).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    s.add_modifier(ds, None, NewModifier::Integrate).unwrap();
    for _ in 0..3 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    // (The vector comes first.)
    let r = s.datasets[0].integral_report().expect("a report").expect("an integral");
    assert!(!r.volume && (r.integral.measure - 2.0).abs() < 1e-5, "{:?}", r.integral);
    assert!((r.integral.flux.unwrap() - 6.0).abs() < 1e-4);
    let ModifierKind::Integrate(x) = &mut s.datasets[0].modifiers[0].kind else { panic!() };
    x.attribute = Some("s".into());
    for _ in 0..3 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    // The mean of x over the sheet is 1.
    let r = s.datasets[0].integral_report().unwrap().unwrap();
    assert!((r.integral.means()[0] - 1.0).abs() < 1e-5 && (r.integral.totals[0] - 2.0).abs() < 1e-5, "{:?}", r.integral);
    // A plane needs a volume mesh.
    let ModifierKind::Integrate(x) = &mut s.datasets[0].modifiers[0].kind else { panic!() };
    x.over = IntegrateOver::Plane { origin: Vec3::ZERO, normal: Vec3::X };
    for _ in 0..3 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    assert!(s.datasets[0].integral_report().unwrap().is_err());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_dataset_can_be_read_with_only_some_of_its_data_and_all_its_frames_follow() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-select-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for f in 0..3 {
        let mut text = String::from(
            "ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nproperty float temperature\nproperty float junk\nproperty float vx\nproperty float vy\nproperty float vz\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n",
        );
        for i in 0..3 {
            text += &format!("{i} {} 0 {} 9 1 0 0\n", f, 10 * f + i);
        }
        text += "3 0 1 2\n";
        std::fs::write(dir.join(format!("f_{f:04}.ply")), text).unwrap();
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.first().is_some_and(|d| d.object.is_some()));
    let ds = s.datasets[0].id;
    assert!(s.datasets[0].attr_names.contains(&"junk".to_string()));
    // Ask what the files have.
    s.list_data(&ctx, ds);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].available.is_some());
    assert_eq!(s.datasets[0].available.clone().unwrap(), ["temperature", "junk", "vx", "vy", "vz"]);
    // Read only the temperature and the velocity.
    s.set_select(&ctx, ds, kf_io::Select::only(["temperature", "vx", "vy", "vz"].map(String::from)));
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some() && s.datasets[0].shown_frame().is_some());
    let names = s.datasets[0].attr_names.clone();
    assert!(!names.contains(&"junk".to_string()) && names.contains(&"temperature".to_string()) && names.contains(&"v magnitude".to_string()), "{names:?}");
    // The other frames are read the same way.
    s.timeline.cur = 2;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown_frame() == Some(2));
    assert!(s.datasets[0].shown_attr("temperature").is_some() && s.datasets[0].shown_attr("junk").is_none());
    // It is saved with the dataset, and a session restored from it reads the same.
    let saved = s.saved_dataset(&s.datasets[0], true);
    assert_eq!(saved.load_only.as_ref().map(|n| n.len()), Some(4));
    // All of it again.
    s.set_select(&ctx, ds, kf_io::Select::all());
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].attr_names.contains(&"junk".to_string()));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_particle_sequence_can_be_read_in_part_with_the_same_particles_in_every_frame() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-part-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for f in 0..3 {
        let mut text =
            String::from("ply\nformat ascii 1.0\nelement vertex 400\nproperty float x\nproperty float y\nproperty float z\nproperty float id\nend_header\n");
        for i in 0..400 {
            // The cloud drifts along x from frame to frame.
            text += &format!("{} {} {} {i}\n", (i % 20) as f32 + 2.0 * f as f32, (i / 20) as f32, 0);
        }
        std::fs::write(dir.join(format!("p_{f:04}.ply")), text).unwrap();
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.first().is_some_and(|d| d.object.is_some()));
    let ds = s.datasets[0].id;
    assert_eq!(s.datasets[0].shown_count, 400);
    // One in 4, spread out, and only the left half (x below 10 in the first frame).
    let part = kf_io::Subset::new(Some([glam::Vec3::new(-1.0, -1.0, -1.0), glam::Vec3::new(9.5, 99.0, 1.0)]), kf_io::Thin::Spaced(4));
    s.set_select(&ctx, ds, kf_io::Select::all().with_subset(part));
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown_frame().is_some() && s.datasets[0].shown_count < 400);
    let loaded = s.datasets[0].frames.len();
    assert_eq!(loaded, 3);
    assert_eq!(s.datasets[0].shown_count, 50);
    let ids = |s: &Session| s.datasets[0].shown_attr("id").unwrap().values.clone();
    let first = ids(&s);
    // The particles are the same in the other frames, though the cloud has moved on.
    s.timeline.cur = 2;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown_frame() == Some(2));
    assert_eq!(ids(&s), first);
    // It is saved, and a restored session reads the same part.
    let saved = s.saved_dataset(&s.datasets[0], true);
    let part = saved.load_part.clone().expect("saved");
    assert_eq!((part.spaced, part.every, part.region.is_some()), (4, 0, true));
    assert_eq!(part.to_subset(), s.datasets[0].select.subset);
    // All of it again.
    s.set_select(&ctx, ds, kf_io::Select::all());
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown_count == 400);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_part_with_nothing_in_it_is_given_up_and_what_was_read_stays() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-part-empty-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for f in 0..2 {
        let mut text = String::from("ply\nformat ascii 1.0\nelement vertex 30\nproperty float x\nproperty float y\nproperty float z\nend_header\n");
        for i in 0..30 {
            text += &format!("{} {} {f}\n", i % 5, i / 5);
        }
        std::fs::write(dir.join(format!("p_{f:04}.ply")), text).unwrap();
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.first().is_some_and(|d| d.object.is_some()));
    let ds = s.datasets[0].id;
    let nowhere = kf_io::Subset::new(Some([glam::Vec3::splat(100.0), glam::Vec3::splat(101.0)]), kf_io::Thin::All);
    s.set_select(&ctx, ds, kf_io::Select::all().with_subset(nowhere));
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.status.contains("Could not reload"));
    assert!(s.datasets[0].select.subset.is_all(), "the choice that failed is given up");
    // The frames are read as before.
    s.timeline.cur = 1;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown_frame() == Some(1));
    assert_eq!(s.datasets[0].shown_count, 30);
    std::fs::remove_dir_all(dir).ok();
}
