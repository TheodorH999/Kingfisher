//! The colormap maker: colors picked by hand, optionally in a number of flat steps, with their own colors for what lies
//! below and above the range. The map is saved as a text file (one `#rrggbb` per line), which is also how a session finds it again.
use eframe::egui;

/// The state of the window.
pub(crate) struct Maker {
    pub(crate) open: bool,
    /// What it is called (and its file).
    pub(crate) name: String,
    /// The colors from low to high.
    pub(crate) stops: Vec<[f32; 3]>,
    /// Flat steps: 0 for a smooth blend, else the number of bands.
    pub(crate) steps: u32,
    /// Colors of values below and above the range (the ends of the map when off).
    pub(crate) below: Option<[f32; 3]>,
    pub(crate) above: Option<[f32; 3]>,
}

/// Left in the context by the colormap menu to ask for the window.
#[derive(Clone, Default)]
pub(crate) struct Asked;

/// Left in the context by the colormap menu to delete a colormap.
#[derive(Clone, Default)]
pub(crate) struct Deleted(pub(crate) Option<kf_render::Colormap>);

/// Left in the context by the colormap menu to save a colormap to a file (and whether it is run backwards).
#[derive(Clone, Default)]
pub(crate) struct Export(pub(crate) Option<(kf_render::Colormap, bool)>);

/// Left in the context by the colormap menu to start the maker from a colormap: it, whether it is run backwards, and the colors
/// below and above the range.
#[derive(Clone, Default)]
pub(crate) struct Adapt(pub(crate) Option<AdaptFrom>);

/// A colormap, whether it is run backwards, and the colors below and above the range.
pub(crate) type AdaptFrom = (kf_render::Colormap, bool, Option<[f32; 3]>, Option<[f32; 3]>);

/// How many colors a colormap is taken apart in to be adapted.
pub(crate) const ADAPT_STOPS: usize = 9;

/// The text of a file for colors: one `#rrggbb` per line.
pub(crate) fn text_of(colors: &[[u8; 3]]) -> String {
    colors.iter().map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}\n")).collect()
}

/// What the window asks for.
pub(crate) enum Wish {
    /// Save the map and use it.
    Create,
}

pub(crate) const MAX_STOPS: usize = 16;
pub(crate) const MAX_STEPS: u32 = 64;

impl Default for Maker {
    fn default() -> Self {
        Self {
            open: false,
            name: "My colormap".into(),
            stops: vec![[0.10, 0.15, 0.55], [0.95, 0.95, 0.85], [0.80, 0.20, 0.10]],
            steps: 0,
            below: None,
            above: None,
        }
    }
}

fn bytes(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// The colors of the map at `count` evenly spaced places from low to high: blended between the stops, or in
/// `steps` flat bands (the colors of the bands are the blend at evenly spaced places, the first and last stops included).
pub(crate) fn colors(stops: &[[f32; 3]], steps: u32, count: usize) -> Vec<[u8; 3]> {
    let stops: Vec<[u8; 3]> = stops.iter().copied().map(bytes).collect();
    (0..count)
        .map(|i| {
            let t = if count > 1 { i as f32 / (count - 1) as f32 } else { 0.0 };
            let t = match steps {
                0 | 1 => t,
                n => ((t * n as f32).floor().min(n as f32 - 1.0)) / (n - 1) as f32,
            };
            kf_render::sample_ramp(&stops, t)
        })
        .collect()
}

/// A file name for a colormap called `name` in `dir` that is not taken yet.
pub(crate) fn free_file(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let stem: String = name.trim().chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') { c } else { '_' }).collect();
    let stem = if stem.trim().is_empty() { "colormap".to_string() } else { stem.trim().chars().take(60).collect() };
    let mut path = dir.join(format!("{stem}.txt"));
    for n in 2.. {
        if !path.exists() {
            break;
        }
        path = dir.join(format!("{stem} {n}.txt"));
    }
    path
}

/// The text of the file for a map of `count` colors.
pub(crate) fn file_text(stops: &[[f32; 3]], steps: u32, count: usize) -> String {
    text_of(&colors(stops, steps, count))
}

impl Maker {
    /// Start from the colors of an existing map, sampled evenly (`sample` gives the color at 0..1), under a new name.
    pub(crate) fn adapt(&mut self, name: &str, sample: impl Fn(f32) -> [u8; 3], below: Option<[f32; 3]>, above: Option<[f32; 3]>) {
        self.stops = (0..ADAPT_STOPS).map(|i| sample(i as f32 / (ADAPT_STOPS - 1) as f32).map(|v| v as f32 / 255.0)).collect();
        (self.name, self.steps, self.below, self.above, self.open) = (format!("{name} adapted"), 0, below, above, true);
    }

    /// Show the window. Returns what the user asked for.
    pub(crate) fn show(&mut self, ctx: &egui::Context) -> Option<Wish> {
        if !self.open {
            return None;
        }
        let mut wish = None;
        let mut open = true;
        egui::Window::new("Create colormap").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            // The preview: below, the map, above.
            let (rect, _) = ui.allocate_exact_size(egui::vec2(300.0, 26.0), egui::Sense::hover());
            let painter = ui.painter_at(rect);
            let end = 22.0;
            let side = |c: Option<[f32; 3]>, fallback: [u8; 3], x0: f32| {
                let [r, g, b] = c.map_or(fallback, bytes);
                painter.rect_filled(
                    egui::Rect::from_min_max(egui::pos2(x0, rect.top()), egui::pos2(x0 + end, rect.bottom())),
                    0.0,
                    egui::Color32::from_rgb(r, g, b),
                );
            };
            let map = colors(&self.stops, self.steps, 128);
            side(self.below, map[0], rect.left());
            side(self.above, map[127], rect.right() - end);
            let (x0, x1) = (rect.left() + end + 4.0, rect.right() - end - 4.0);
            for (i, [r, g, b]) in map.iter().enumerate() {
                let a = egui::lerp(x0..=x1, i as f32 / 128.0);
                let z = egui::lerp(x0..=x1, (i + 1) as f32 / 128.0);
                painter.rect_filled(
                    egui::Rect::from_min_max(egui::pos2(a, rect.top()), egui::pos2(z + 0.5, rect.bottom())),
                    0.0,
                    egui::Color32::from_rgb(*r, *g, *b),
                );
            }
            ui.horizontal(|ui| {
                ui.weak("below the range");
                ui.add_space(ui.available_width() - 100.0);
                ui.weak("above the range");
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Name");
                ui.text_edit_singleline(&mut self.name);
            });
            ui.label("Colors, from low to high");
            let mut remove = None;
            let many = self.stops.len();
            for (i, c) in self.stops.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.color_edit_button_rgb(c);
                    ui.label(format!("#{:02x}{:02x}{:02x}", bytes(*c)[0], bytes(*c)[1], bytes(*c)[2]));
                    if ui.add_enabled(many > 2, egui::Button::new("x").small()).on_hover_text("Remove this color").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                self.stops.remove(i);
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(self.stops.len() < MAX_STOPS, egui::Button::new("Add color")).on_hover_text("A new color at the high end").clicked() {
                    let last = self.stops.last().copied().unwrap_or([1.0; 3]);
                    self.stops.push(last);
                }
                if ui.button("Flip").on_hover_text("Turn the order of the colors around").clicked() {
                    self.stops.reverse();
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                let mut discrete = self.steps > 0;
                if ui.checkbox(&mut discrete, "Steps").on_hover_text("Flat bands of color instead of a smooth blend").changed() {
                    self.steps = if discrete { 8 } else { 0 };
                }
                if self.steps > 0 {
                    ui.add(egui::DragValue::new(&mut self.steps).range(2..=MAX_STEPS).speed(0.2));
                }
            });
            for (label, tip, color) in [
                ("Below the range", "The color of values under the lowest of the range, instead of the first color", &mut self.below),
                ("Above the range", "The color of values over the highest of the range, instead of the last color", &mut self.above),
            ] {
                ui.horizontal(|ui| {
                    let mut on = color.is_some();
                    if ui.checkbox(&mut on, label).on_hover_text(tip).changed() {
                        *color = on.then_some([0.5; 3]);
                    }
                    if let Some(c) = color {
                        ui.color_edit_button_rgb(c);
                    }
                });
            }
            ui.separator();
            if ui.button("Create…").on_hover_text("Keep the colormap with your settings and use it on the selected data").clicked() {
                wish = Some(Wish::Create);
            }
        });
        self.open = open;
        wish
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_smooth_map_runs_through_its_stops_and_steps_make_flat_bands() {
        let stops = [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]];
        let smooth = colors(&stops, 0, 256);
        assert_eq!((smooth[0], smooth[255]), ([0; 3], [255; 3]));
        assert!(smooth[100][0] > smooth[99][0]);
        // Four bands: four colors, the first and last stops among them.
        let banded = colors(&stops, 4, 256);
        let mut distinct = banded.clone();
        distinct.dedup();
        assert_eq!(distinct.len(), 4);
        assert_eq!((banded[0], banded[255]), ([0; 3], [255; 3]));
        assert_eq!(banded[0], banded[63]);
        assert_ne!(banded[63], banded[64]);
    }

    #[test]
    fn a_name_becomes_a_free_file_in_the_folder() {
        let dir = std::env::temp_dir().join(format!("kf-cmaps-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = free_file(&dir, " Sea/ice ");
        assert_eq!(first.file_name().unwrap(), "Sea_ice.txt");
        std::fs::write(&first, "x").unwrap();
        assert_eq!(free_file(&dir, "Sea/ice").file_name().unwrap(), "Sea_ice 2.txt");
        assert_eq!(free_file(&dir, "///").file_name().unwrap(), "___.txt");
        assert_eq!(free_file(&dir, "  ").file_name().unwrap(), "colormap.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn adapting_starts_from_the_colors_of_a_map_and_a_new_name() {
        let mut m = Maker::default();
        m.adapt("Sea", |t| [(t * 255.0) as u8, 0, 255], Some([0.1, 0.2, 0.3]), None);
        assert!(m.open && m.name == "Sea adapted" && m.steps == 0);
        assert_eq!(m.stops.len(), ADAPT_STOPS);
        assert_eq!((m.stops[0], m.stops[ADAPT_STOPS - 1]), ([0.0, 0.0, 1.0], [1.0, 0.0, 1.0]));
        assert_eq!((m.below, m.above), (Some([0.1, 0.2, 0.3]), None));
    }

    #[test]
    fn an_exported_map_loads_back_unchanged() {
        let colors: Vec<[u8; 3]> = (0..256).map(|i| [i as u8, 255 - i as u8, (i * 7 % 256) as u8]).collect();
        assert_eq!(kf_render::parse_colormap(&text_of(&colors)).unwrap(), colors);
    }

    #[test]
    fn the_file_reads_back_as_the_same_colors() {
        let stops = [[0.0, 0.1, 0.9], [0.9, 0.8, 0.0]];
        let lut = kf_render::parse_colormap(&file_text(&stops, 5, 256)).unwrap();
        assert_eq!(lut, colors(&stops, 5, 256));
    }
}
