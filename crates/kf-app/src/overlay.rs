//! Text written into pictures and videos: frame number, time and labels of one's own. The same layout is drawn over the view as a preview.
use ab_glyph::{Font, FontRef, ScaleFont, point};
use serde::{Deserialize, Serialize};

/// Where a text stands in the picture.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Place {
    TopLeft,
    Top,
    TopRight,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Place {
    pub const ALL: [Place; 6] = [Place::TopLeft, Place::Top, Place::TopRight, Place::BottomLeft, Place::Bottom, Place::BottomRight];

    pub fn name(self) -> &'static str {
        match self {
            Place::TopLeft => "top left",
            Place::Top => "top",
            Place::TopRight => "top right",
            Place::BottomLeft => "bottom left",
            Place::Bottom => "bottom",
            Place::BottomRight => "bottom right",
        }
    }

    /// Across: 0 left, 0.5 middle, 1 right.
    pub fn across(self) -> f32 {
        match self {
            Place::TopLeft | Place::BottomLeft => 0.0,
            Place::Top | Place::Bottom => 0.5,
            Place::TopRight | Place::BottomRight => 1.0,
        }
    }

    pub fn at_top(self) -> bool {
        matches!(self, Place::TopLeft | Place::Top | Place::TopRight)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    pub place: Place,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Overlay {
    pub frame: bool,
    pub frame_place: Place,
    pub time: bool,
    pub time_place: Place,
    /// The time is `time_start + time_step * frame number`: the files themselves carry none.
    pub time_start: f64,
    pub time_step: f64,
    pub time_unit: String,
    pub labels: Vec<Label>,
    /// The color bar of the selected dataset, where it stands in the view.
    pub colorbar: bool,
    /// Height of the letters in percent of the picture's height.
    pub size: f32,
    pub color: [u8; 3],
}

impl Default for Overlay {
    fn default() -> Self {
        Self {
            frame: false,
            frame_place: Place::TopLeft,
            time: false,
            time_place: Place::TopLeft,
            time_start: 0.0,
            time_step: 0.01,
            time_unit: "s".into(),
            labels: vec![],
            colorbar: false,
            size: 3.5,
            color: [255; 3],
        }
    }
}

/// How many decimals it takes to write `x` (at most 9).
fn decimals(x: f64) -> usize {
    (0..9)
        .find(|&d| {
            let s = x * 10f64.powi(d as i32);
            (s - s.round()).abs() <= s.abs().max(1.0) * 1e-9
        })
        .unwrap_or(9)
}

impl Overlay {
    /// The time of a frame, with as many decimals in every frame, so that a video's text does not jump about.
    pub fn time_text(&self, frame: i64) -> String {
        let t = self.time_start + self.time_step * frame as f64;
        let d = decimals(self.time_start).max(decimals(self.time_step));
        let unit = if self.time_unit.is_empty() { String::new() } else { format!(" {}", self.time_unit) };
        format!("t = {t:.d$}{unit}")
    }

    /// What to write and where. `frame`: the frame number shown, if there is a sequence.
    pub fn lines(&self, frame: Option<i64>) -> Vec<(Place, String)> {
        let mut out = vec![];
        if self.frame
            && let Some(f) = frame
        {
            out.push((self.frame_place, format!("Frame {f}")));
        }
        if self.time
            && let Some(f) = frame
        {
            out.push((self.time_place, self.time_text(f)));
        }
        out.extend(self.labels.iter().filter(|l| !l.text.trim().is_empty()).map(|l| (l.place, l.text.clone())));
        out
    }

    /// Letter height in pixels (or points) for a picture `height` high.
    pub fn letters(&self, height: f32) -> f32 {
        (height * self.size.clamp(0.5, 25.0) / 100.0).max(6.0)
    }

    /// How large the color bar's text is (1: 12 points), so that its title is as high as the other text.
    pub fn bar_scale(&self, height: f32) -> f32 {
        self.letters(height) / 12.0
    }
}

/// Where each line goes in a `size` picture, given each one's width: the top left corner of its line box.
/// Lines of the same place follow each other downwards, in the order given.
pub fn positions(lines: &[(Place, String)], widths: &[f32], size: [f32; 2], letters: f32) -> Vec<[f32; 2]> {
    let (margin, step) = (letters * 0.6, letters * 1.2);
    lines
        .iter()
        .zip(widths)
        .enumerate()
        .map(|(i, ((place, _), width))| {
            let before = lines[..i].iter().filter(|l| l.0 == *place).count();
            let of_it = lines.iter().filter(|l| l.0 == *place).count();
            let x = margin + (size[0] - 2.0 * margin - width) * place.across();
            let y = if place.at_top() { margin + before as f32 * step } else { size[1] - margin - (of_it - before) as f32 * step };
            [x, y]
        })
        .collect()
}

/// An RGBA picture (straight alpha) being written on.
struct Picture<'a> {
    rgba: &'a mut [u8],
    w: i64,
    h: i64,
    font: FontRef<'static>,
}

impl<'a> Picture<'a> {
    fn new(rgba: &'a mut [u8], size: [u32; 2]) -> Option<Self> {
        let font = FontRef::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).ok()?;
        let (w, h) = (size[0] as i64, size[1] as i64);
        (rgba.len() == (w * h * 4) as usize).then_some(Self { rgba, w, h, font })
    }

    /// The glyphs of a line of text with letters this high, and how wide it is.
    fn lay(&self, text: &str, letters: f32) -> (Vec<ab_glyph::Glyph>, f32) {
        let scaled = self.font.as_scaled(letters);
        let (mut x, mut last, mut out) = (0.0, None, vec![]);
        for c in text.chars() {
            let id = scaled.glyph_id(c);
            if let Some(l) = last {
                x += scaled.kern(l, id);
            }
            out.push(id.with_scale_and_position(letters, point(x, scaled.ascent())));
            x += scaled.h_advance(id);
            last = Some(id);
        }
        (out, x)
    }

    /// Write a line with the top left corner of its box at `at`, with a dark edge around the letters so that
    /// they read on any background.
    fn text(&mut self, (glyphs, width): &(Vec<ab_glyph::Glyph>, f32), letters: f32, color: [u8; 3], at: [f32; 2]) {
        let edge = (letters / 14.0).round().max(1.0) as i64;
        // How much of each pixel the letters cover.
        let pad = edge + 2;
        let (bw, bh) = (width.ceil() as i64 + 2 * pad, (letters * 1.4).ceil() as i64 + 2 * pad);
        let mut cover = vec![0f32; (bw * bh) as usize];
        for g in glyphs {
            let Some(outline) = self.font.outline_glyph(g.clone()) else { continue };
            let b = outline.px_bounds();
            outline.draw(|x, y, c| {
                let (x, y) = (b.min.x as i64 + x as i64 + pad, b.min.y as i64 + y as i64 + pad);
                if (0..bw).contains(&x) && (0..bh).contains(&y) {
                    let p = &mut cover[(y * bw + x) as usize];
                    *p = (*p + c).min(1.0);
                }
            });
        }
        let (x0, y0) = (at[0].round() as i64 - pad, at[1].round() as i64 - pad);
        for y in 0..bh {
            for x in 0..bw {
                let mut around = 0f32;
                for dy in -edge..=edge {
                    for dx in -edge..=edge {
                        let (nx, ny) = (x + dx, y + dy);
                        if dx * dx + dy * dy <= edge * edge && (0..bw).contains(&nx) && (0..bh).contains(&ny) {
                            around = around.max(cover[(ny * bw + nx) as usize]);
                        }
                    }
                }
                if around <= 0.0 {
                    continue;
                }
                self.pixel(x0 + x, y0 + y, [0, 0, 0], around * 0.8);
                self.pixel(x0 + x, y0 + y, color, cover[(y * bw + x) as usize]);
            }
        }
    }

    fn pixel(&mut self, x: i64, y: i64, color: [u8; 3], a: f32) {
        if (0..self.w).contains(&x) && (0..self.h).contains(&y) {
            blend(&mut self.rgba[((y * self.w + x) * 4) as usize..][..4], color, a);
        }
    }

    /// A line with soft edges.
    fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: [u8; 3]) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = (dx * dx + dy * dy).max(1e-12);
        let half = width * 0.5;
        // (Only what can be seen is walked over: an end may lie far outside the picture.)
        let span = |lo: f32, hi: f32, max: i64| ((lo - half - 1.0).floor().max(0.0) as i64)..((hi + half + 1.0).ceil().min(max as f32) as i64).max(0);
        for y in span(a[1].min(b[1]), a[1].max(b[1]), self.h) {
            for x in span(a[0].min(b[0]), a[0].max(b[0]), self.w) {
                let (px, py) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
                let t = ((px * dx + py * dy) / long).clamp(0.0, 1.0);
                let away = ((px - t * dx).powi(2) + (py - t * dy).powi(2)).sqrt();
                self.pixel(x, y, color, (half + 0.5 - away).clamp(0.0, 1.0));
            }
        }
    }

    /// Fill the pixels from `min` up to `max`.
    fn fill(&mut self, min: [f32; 2], max: [f32; 2], color: impl Fn(f32) -> [u8; 3]) {
        let (x0, x1) = (min[0].round() as i64, max[0].round() as i64);
        for x in x0..x1 {
            let c = color((x - x0) as f32 / (x1 - x0 - 1).max(1) as f32);
            for y in min[1].round() as i64..max[1].round() as i64 {
                self.pixel(x, y, c, 1.0);
            }
        }
    }
}

/// Write the lines into an RGBA picture (straight alpha).
pub fn burn(rgba: &mut [u8], size: [u32; 2], overlay: &Overlay, lines: &[(Place, String)]) {
    let Some(mut picture) = Picture::new(rgba, size) else { return };
    let letters = overlay.letters(size[1] as f32);
    let laid: Vec<_> = lines.iter().map(|l| picture.lay(&l.1, letters)).collect();
    let widths: Vec<f32> = laid.iter().map(|l| l.1).collect();
    for (line, at) in laid.iter().zip(positions(lines, &widths, [size[0] as f32, size[1] as f32], letters)) {
        picture.text(line, letters, overlay.color, at);
    }
}

/// Draw lines and texts (the axes and scale bar) into the picture.
pub fn burn_drawing(rgba: &mut [u8], size: [u32; 2], drawing: &crate::axes::Drawing) {
    let Some(mut picture) = Picture::new(rgba, size) else { return };
    for l in &drawing.lines {
        picture.line(l.a.into(), l.b.into(), l.width, l.color);
    }
    for t in &drawing.texts {
        let laid = picture.lay(&t.text, t.size);
        picture.text(&laid, t.size, t.color, [t.at.x - laid.1 * 0.5, t.at.y - t.size * 0.5]);
    }
}

/// Draw a color bar into the picture: its title, the colors from low to high, and values below them. `block`
/// is where it all goes and `bar` where the colors do (left, top, width, height); `scale` says how large the text
/// is (1: 12 pixels). `colors` gives the color at a fraction of the way along, `values` the five numbers below.
#[allow(clippy::too_many_arguments)]
pub fn burn_colorbar(
    rgba: &mut [u8],
    size: [u32; 2],
    block: [f32; 4],
    bar: [f32; 4],
    scale: f32,
    title: &str,
    colors: impl Fn(f32) -> [u8; 3],
    values: &[String; 5],
) {
    let Some(mut picture) = Picture::new(rgba, size) else { return };
    let [left, top, width, _] = block;
    let s = scale;
    let (x0, x1, y0, y1) = (bar[0], bar[0] + bar[2], bar[1], bar[1] + bar[3]);
    let heading = picture.lay(title, 12.0 * s);
    picture.text(&heading, 12.0 * s, [255; 3], [left + (width - heading.1) * 0.5, top]);
    // A thin light frame, then the colors inside it. (Its lines grow with the picture, not with the text.)
    let line = (size[1] as f32 / 800.0).round().max(1.0);
    let frame = |_: f32| [200; 3];
    picture.fill([x0 - line, y0 - line], [x1 + line, y0], frame);
    picture.fill([x0 - line, y1], [x1 + line, y1 + line], frame);
    picture.fill([x0 - line, y0], [x0, y1], frame);
    picture.fill([x1, y0], [x1 + line, y1], frame);
    picture.fill([x0, y0], [x1, y1], colors);
    for (k, value) in values.iter().enumerate() {
        let x = x0 + (x1 - x0) * k as f32 / 4.0;
        picture.fill([x - line * 0.5, y1], [x + line * 0.5, y1 + 4.0 * s], frame);
        let text = picture.lay(value, 11.0 * s);
        // The outermost numbers stay under the bar's ends.
        let at = match k {
            0 => x - 6.0 * s,
            4 => x + 6.0 * s - text.1,
            _ => x - text.1 * 0.5,
        };
        picture.text(&text, 11.0 * s, [255; 3], [at, y1 + 6.5 * s]);
    }
}

/// `color` with opacity `a` over a pixel with straight alpha.
fn blend(p: &mut [u8], color: [u8; 3], a: f32) {
    if a <= 0.0 {
        return;
    }
    let under = p[3] as f32 / 255.0 * (1.0 - a);
    let out = a + under;
    for k in 0..3 {
        p[k] = ((color[k] as f32 * a + p[k] as f32 * under) / out).round() as u8;
    }
    p[3] = (out * 255.0).round() as u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_are_what_was_asked_for_and_the_time_keeps_its_decimals() {
        let mut o = Overlay::default();
        assert!(o.lines(Some(3)).is_empty(), "nothing unless asked for");
        (o.frame, o.time, o.time_step) = (true, true, 0.0025);
        o.labels = vec![Label { text: "Dam break".into(), place: Place::Top }, Label { text: "  ".into(), place: Place::Top }];
        let lines = o.lines(Some(4));
        assert_eq!(lines, vec![(Place::TopLeft, "Frame 4".into()), (Place::TopLeft, "t = 0.0100 s".into()), (Place::Top, "Dam break".into())]);
        assert_eq!(o.lines(None), vec![(Place::Top, "Dam break".into())], "a still picture has no frame or time");
        (o.time_start, o.time_step, o.time_unit) = (1.5, 2.0, String::new());
        assert_eq!(o.time_text(3), "t = 7.5");
    }

    #[test]
    fn lines_of_one_place_stack_and_the_places_keep_to_their_sides() {
        let lines: Vec<(Place, String)> =
            [Place::TopLeft, Place::TopLeft, Place::BottomRight, Place::BottomRight, Place::Bottom].map(|p| (p, String::new())).to_vec();
        let at = positions(&lines, &[100.0; 5], [1000.0, 500.0], 10.0);
        assert_eq!(at, vec![[6.0, 6.0], [6.0, 18.0], [894.0, 470.0], [894.0, 482.0], [450.0, 482.0]]);
    }

    #[test]
    fn text_is_written_into_the_picture_where_it_belongs_also_on_a_see_through_one() {
        let o = Overlay { size: 10.0, color: [255, 0, 0], ..Overlay::default() };
        let size = [200u32, 120];
        let mut picture = vec![0u8; 200 * 120 * 4];
        burn(&mut picture, size, &o, &[(Place::BottomRight, "Hello".into())]);
        let drawn: Vec<(usize, usize)> = (0..200 * 120).filter(|i| picture[i * 4 + 3] > 0).map(|i| (i % 200, i / 200)).collect();
        assert!(drawn.len() > 50, "{} pixels", drawn.len());
        assert!(drawn.iter().all(|&(x, y)| x > 100 && y > 80), "all in the lower right");
        assert!(picture.chunks(4).any(|p| p[0] > 200 && p[1] < 40 && p[3] > 200), "letters in their color");
        assert!(picture.chunks(4).any(|p| p[0] < 40 && p[3] > 100), "with a dark edge");
        // Nothing to write leaves the picture alone, and long texts stay inside it.
        let before = picture.clone();
        burn(&mut picture, size, &o, &[]);
        assert_eq!(picture, before);
        burn(&mut picture, size, &o, &[(Place::TopRight, "a very long label ".repeat(20))]);
    }

    #[test]
    fn a_color_bar_is_drawn_from_low_to_high_inside_its_block() {
        let size = [400u32, 200];
        let mut picture = vec![0u8; 400 * 200 * 4];
        let values = ["0", "1", "2", "3", "4"].map(String::from);
        burn_colorbar(
            &mut picture,
            size,
            [100.0, 50.0, 200.0, 56.0],
            [112.0, 66.0, 176.0, 14.0],
            1.0,
            "pressure",
            |t| [(t * 255.0) as u8, 0, 255 - (t * 255.0) as u8],
            &values,
        );
        let at = |x: usize, y: usize| picture[(y * 400 + x) * 4..][..4].to_vec();
        assert_eq!(at(112, 73), vec![0, 0, 255, 255], "the low end");
        assert_eq!(at(287, 73), vec![255, 0, 0, 255], "the high end");
        let drawn = |rows: std::ops::Range<usize>| rows.flat_map(|y| (0..400).map(move |x| (x, y))).filter(|&(x, y)| at(x, y)[3] > 0).count();
        assert!(drawn(50..64) > 20 && drawn(86..100) > 20, "a title above and numbers below");
        assert_eq!(drawn(0..45) + drawn(110..200), 0);
    }
}
