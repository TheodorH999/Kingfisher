//! Menus with icons, pickers, the probe window and the plot panel.
use super::*;
use crate::tests::RunUi;

#[test]
fn a_colormap_in_the_menu_shows_its_colors_beside_its_name() {
    let ctx = egui::Context::default();
    let colors = [[255, 0, 0], [0, 255, 0], [0, 0, 255]];
    for (reversed, left) in [(false, egui::Color32::RED), (true, egui::Color32::BLUE)] {
        let mut item = Rect::NOTHING;
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 100.0))), ..Default::default() };
        let full = ctx.run_ui_clean(input, |ui| {
            item = colormap_item(ui, false, "Map", &colors, reversed).rect;
        });
        let strip = full
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Mesh(m) => Some(m.clone()),
                _ => None,
            })
            .expect("a strip of colors");
        assert_eq!((strip.vertices.len(), strip.vertices[0].color), (6, left));
        assert!(strip.vertices.iter().all(|v| item.expand(0.5).contains(v.pos)), "inside the row, so clicking it picks the map");
        assert!(strip.vertices[4].pos.x - strip.vertices[0].pos.x > 60.0);
    }
}

#[test]
fn every_point_look_has_its_own_icon_beside_its_name() {
    let ctx = egui::Context::default();
    let mut icons = vec![];
    for look in kf_render::PointLook::ALL {
        let mut item = Rect::NOTHING;
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 100.0))), ..Default::default() };
        let full = ctx.run_ui_clean(input, |ui| {
            item = look_item(ui, false, look).rect;
        });
        let drawn: Vec<egui::Shape> = full.shapes.into_iter().map(|s| s.shape).filter(|s| matches!(s, egui::Shape::Circle(_) | egui::Shape::Mesh(_))).collect();
        assert!(
            !drawn.is_empty() && drawn.iter().all(|s| item.expand(0.5).contains_rect(s.visual_bounding_rect())),
            "{} has an icon inside its row",
            look.name()
        );
        icons.push(format!("{drawn:?}"));
    }
    assert!(icons[0] != icons[1] && icons[1] != icons[2] && icons[0] != icons[2]);
}

#[test]
fn the_plot_panel_keeps_its_height_while_the_curves_come_in() {
    let dir = std::env::temp_dir().join(format!("kf-plot-panel-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for f in 0..4 {
        std::fs::write(dir.join(format!("f_{f:04}.ply")), format!("ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\nproperty float y\nproperty float z\nproperty float pressure\nend_header\n{f} 0 0 {f}\n")).unwrap();
    }
    let Some((mut h, ds, _)) = Harness::with_files(vec![dir.join("f_0000.ply")], 0) else { return };
    h.session.open_plot(ds[0], false);
    let mut heights = vec![];
    for k in 0..40 {
        h.session.update(&h.ctx, &h.device, &h.queue, 0.0);
        let input =
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700.0, 600.0))), time: Some(10.0 + k as f64 * 0.016), ..Default::default() };
        let session = &mut h.session;
        let _ = h.ctx.run_ui_clean(input, |ui| {
            let panel = egui::Panel::bottom("plot").resizable(true).default_size(230.0).min_size(130.0).show(ui, |ui| plot_panel(ui, session));
            heights.push(panel.response.rect.height());
        });
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(h.session.plot.as_ref().unwrap().traces[0].series.as_ref().unwrap().known() >= 1);
    assert!(heights[5..].iter().all(|v| (v - heights[5]).abs() < 0.5) && (150.0..300.0).contains(&heights[39]), "{heights:?}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn vectors_and_coordinates_are_offered_as_one_entry_each() {
    let names: Vec<String> = ["vx", "vy", "vz", "pressure", "ax", "ay", "az", "v magnitude", "x", "y", "z"].map(String::from).to_vec();
    let groups = attribute_groups(&names);
    let seen: Vec<(&str, Vec<&str>)> = groups.iter().map(|g| (g.0.as_str(), g.1.iter().map(|p| p.0).collect())).collect();
    assert_eq!(seen, [("Coordinate", vec!["X", "Y", "Z"]), ("v", vec!["Magnitude", "X", "Y", "Z"]), ("a", vec!["X", "Y", "Z"])]);
    assert_eq!(groups[1].1[0].1, "v magnitude");
}

#[test]
fn the_particle_window_shows_each_vector_and_the_coordinates_in_one_row() {
    let ctx = egui::Context::default();
    let attributes = [("vx", 3.5), ("vy", 4.5), ("vz", 0.5), ("pressure", 7.5), ("v magnitude", 5.75)].map(|(n, v)| (n.to_string(), v)).to_vec();
    let info = session::ProbeInfo {
        dataset: "cloud".into(),
        index: 2,
        id: None,
        shown: true,
        ds: 1,
        animated: false,
        cell: None,
        of_cell: false,
        values: Some(session::ProbeValues {
            position: Vec3::new(1.25, 2.25, 3.25),
            world: Vec3::new(1.25, 2.25, 3.25),
            diameter: 1.0,
            world_units: false,
            attributes,
        }),
    };
    let mut text = String::new();
    for k in 0..3 {
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 500.0))), time: Some(k as f64 * 0.1), ..Default::default() };
        let out = ctx.run_ui_clean(input, |ui| probe_contents(ui, &info));
        text = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::epaint::Shape::Text(t) => Some(format!("{}|", t.galley.text())),
                _ => None,
            })
            .collect();
    }
    for shown in ["Coordinate|", "X|", "1.25000 m|", "v|", "Magnitude|", "5.75000|", "pressure|", "7.50000|"] {
        assert!(text.contains(shown), "{shown} in {text}");
    }
    for hidden in ["vx|", "vy|", "v magnitude|", "3.50000|", "2.25000"] {
        assert!(!text.contains(hidden), "{hidden} in {text}");
    }
}

#[test]
fn values_are_written_the_way_the_dataset_asks() {
    let of = |n: Notation| [20260.584f32, 5.0e6, 0.0000125, 0.0].map(|v| n.short(v));
    assert_eq!(of(Notation::Auto), ["20260.584", "5.000e6", "1.250e-5", "0"]);
    assert_eq!(of(Notation::Scientific), ["2.026e4", "5.000e6", "1.250e-5", "0"]);
    assert_eq!(of(Notation::Decimal), ["20260.584", "5000000", "0.0000125", "0"]);
    assert_eq!(Notation::Scientific.exact(-1234.5), "-1.234500e3");
    assert_eq!(Notation::Decimal.exact(1.5e-7), "0.000000150000");
}
