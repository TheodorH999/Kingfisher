mod app;
mod axes;
mod capture;
mod cmap_maker;
mod displace;
mod gizmo;
mod hist;
mod history;
mod line_plot;
mod memory;
mod outliers;
mod overlay;
mod persist;
mod plot;
mod probe;
mod recent;
mod ruler;
mod session;
mod streaks;
mod transform_gizmo;
mod ui;
mod video;

use app::*;
use eframe::egui;
use glam::Vec3;
use kf_core::Bounds;
use kf_render::Renderer;
use kf_render::{Axis, Camera, CameraAnimation, Colormap, Representation, ViewTurn, Viewport};
use session::{
    Calculator, ClipPlane, ClipShape, ColorBy, Colorbar, Compare, CompareMethod, Dataset, Displace, Glyphs, Group, IsoLevel, Isosurface, MAX_ISO_LEVELS,
    MAX_STREAM_GRID, MAX_STREAM_SEEDS, ModOwner, Modifier, ModifierKind, NewModifier, Notation, Outliers, Pathlines, Ruler, Scan, Session, Streaklines,
    Streamlines, Threshold, Transform, Uncovered,
};
use std::path::PathBuf;
use ui::*;

/// The application icon (window, Dock and taskbar), embedded from `assets/icon.png`.
/// Regenerate it from the SVG with `assets/make_icon.sh`.
fn app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon.png")).expect("assets/icon.png is a valid PNG")
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 800.0]).with_title("Kingfisher").with_app_id("kingfisher").with_icon(app_icon()),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "Kingfisher",
        options,
        Box::new(|cc| App::new(cc).map(|a| Box::new(a) as Box<dyn eframe::App>).ok_or_else(|| "wgpu render state unavailable".into())),
    )
}

#[cfg(test)]
mod tests;
