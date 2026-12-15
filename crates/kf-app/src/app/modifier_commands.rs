//! Palette commands of the selected iso-surface, streamlines and displace modifier, and what they need.
use super::commands::{Command, ModEdit};
use super::*;

fn on(shown: bool, what: &str) -> String {
    format!("{} {what}", if shown { "Hide" } else { "Show" })
}

impl App {
    fn selected_iso(&self) -> Option<&Isosurface> {
        match &self.selected_modifier()?.kind {
            ModifierKind::Isosurface(x) => Some(x),
            _ => None,
        }
    }

    fn selected_streams(&self) -> Option<&Streamlines> {
        match &self.selected_modifier()?.kind {
            ModifierKind::Streamlines(x) => Some(x),
            _ => None,
        }
    }

    fn selected_glyphs(&self) -> Option<&Glyphs> {
        match &self.selected_modifier()?.kind {
            ModifierKind::Glyphs(x) => Some(x),
            _ => None,
        }
    }

    fn selected_displace(&self) -> Option<&Displace> {
        match &self.selected_modifier()?.kind {
            ModifierKind::Displace(x) => Some(x),
            _ => None,
        }
    }

    fn selected_modifier_kind_mut(&mut self) -> Option<&mut ModifierKind> {
        let (owner, id) = self.selected_mod?;
        self.session.modifiers_of_mut(owner)?.iter_mut().find(|m| m.id == id).map(|m| &mut m.kind)
    }

    /// The attributes an iso-surface could be cut through instead of the one it has, scalars and magnitudes first.
    pub(crate) fn iso_choices(&self) -> Vec<(String, (f32, f32))> {
        let Some((owner, _)) = self.selected_mod else { return vec![] };
        let current = self.selected_iso().and_then(|x| x.attribute.clone());
        session::preferred_attribute_order(&self.session.owner_attributes(owner)).into_iter().filter(|(n, _)| Some(n) != current.as_ref()).collect()
    }

    /// The vectors the selected streamlines or displace could follow instead of the one they have.
    pub(crate) fn vector_choices(&self) -> Vec<String> {
        let Some((owner, _)) = self.selected_mod else { return vec![] };
        let current = self
            .selected_streams()
            .and_then(|x| x.vector.clone())
            .or_else(|| self.selected_displace().and_then(|x| x.vector.clone()))
            .or_else(|| self.selected_glyphs().and_then(|x| x.vector.clone()));
        let names: Vec<String> = self.session.owner_attributes(owner).into_iter().map(|a| a.0).collect();
        kf_core::vector_groups(&names).into_iter().map(|g| g.0).filter(|g| Some(g) != current.as_ref()).collect()
    }

    /// The factor that makes the largest movement a tenth of the size of the data.
    fn exaggerated_factor(&self) -> Option<f32> {
        let (owner, _) = self.selected_mod?;
        let vector = self.selected_displace()?.vector.clone()?;
        let attrs = self.session.owner_attributes(owner);
        let names: Vec<String> = attrs.iter().map(|a| a.0.clone()).collect();
        let range = |n: &str| attrs.iter().find(|a| a.0 == n).map(|a| a.1.0.abs().max(a.1.1.abs()));
        let longest = range(&kf_core::magnitude_name(&vector)).or_else(|| {
            kf_core::vector_groups(&names).iter().find(|g| g.0 == vector).and_then(|g| g.1.iter().filter_map(|&i| range(&names[i])).reduce(f32::max))
        })?;
        let size = self.session.owner_bounds(owner).filter(|b| !b.is_empty()).map(|b| (b.max - b.min).length())?;
        (longest > 0.0 && size > 0.0).then(|| crate::ui::round_factor(0.1 * size / longest))
    }

    /// The attribute the selected iso-surface or threshold looks at, with its range.
    pub(crate) fn selected_attribute_range(&self) -> Option<(f32, f32)> {
        let name = self.selected_iso().and_then(|x| x.attribute.clone()).or_else(|| self.selected_threshold().and_then(|t| t.attribute.clone()))?;
        let (owner, _) = self.selected_mod?;
        self.session.owner_attributes(owner).into_iter().find(|(n, _)| *n == name).map(|a| a.1)
    }
}

impl Command {
    pub(crate) fn modifier_title(self, app: &App) -> Option<String> {
        Some(match self {
            Command::IsoAttribute(i) => format!("Iso-surface by: {}", app.iso_choices().get(i as usize).map_or("", |c| c.0.as_str())),
            Command::IsoAddLevel => "Iso-surface: add a level".into(),
            Command::IsoRemoveLevel => "Iso-surface: remove the last level".into(),
            Command::IsoLevels => "Iso-surface: set the levels".into(),
            Command::IsoSmooth => {
                if app.selected_iso().is_some_and(|x| x.smooth) { "Iso-surface: facet shading" } else { "Iso-surface: smooth shading" }.into()
            }
            Command::IsoHideData => {
                if app.selected_iso().is_some_and(|x| x.hide_data) { "Iso-surface: show the data around it" } else { "Iso-surface: hide the data around it" }
                    .into()
            }
            Command::StreamVector(i) => format!("Streamlines follow: {}", app.vector_choices().get(i as usize).map_or("", |c| c.as_str())),
            Command::StreamJittered => {
                if app.selected_streams().is_some_and(|x| x.jittered) { "Streamline seeds: on a grid" } else { "Streamline seeds: jittered" }.into()
            }
            Command::StreamReshuffle => "Streamline seeds: reshuffle".into(),
            Command::StreamBoth => {
                if app.selected_streams().is_some_and(|x| x.both) { "Streamlines: forward only" } else { "Streamlines: also backwards" }.into()
            }
            Command::StreamShowSeeds => on(app.selected_streams().is_some_and(|x| x.show_seeds), "the streamline seeds"),
            Command::StreamShowData => on(app.selected_streams().is_some_and(|x| x.show_data), "the data around the streamlines"),
            Command::StreamCutoff => {
                if app.selected_streams().is_some_and(|x| x.cutoff.is_some()) { "Streamlines: no cutoff length" } else { "Streamlines: cutoff length" }.into()
            }
            Command::StreamShowBox => on(app.selected_streams().is_some_and(|x| x.region.show_widget), "the seed box in the viewport"),
            Command::StreamSeeds => "Streamlines: number of seeds and cutoff".into(),
            Command::DisplaceVector(i) => format!("Displace by: {}", app.vector_choices().get(i as usize).map_or("", |c| c.as_str())),
            Command::DisplaceTrueSize => "Displace: true size (factor 1)".into(),
            Command::DisplaceExaggerate => "Displace: exaggerate".into(),
            Command::DisplaceReverse => "Displace: reverse the direction".into(),
            Command::DisplaceFactor => "Displace: set the factor".into(),
            Command::GlyphVector(i) => format!("Arrows show: {}", app.vector_choices().get(i as usize).map_or("", |c| c.as_str())),
            Command::GlyphNormalize => {
                if app.selected_glyphs().is_some_and(|g| g.normalize) { "Arrows: length by the vector" } else { "Arrows: all the same length" }.into()
            }
            Command::GlyphShowData => on(app.selected_glyphs().is_some_and(|g| g.show_data), "the data under the arrows"),
            Command::GlyphSize => "Arrows: length and number".into(),
            _ => return None,
        })
    }

    pub(crate) fn modifier_hint(self) -> Option<&'static str> {
        Some(match self {
            Command::IsoAttribute(_) => "The attribute the selected iso-surface cuts through, starting at the middle of its values",
            Command::IsoAddLevel => "Another surface, at another value",
            Command::IsoRemoveLevel => "Take the last of the iso-surface's levels away",
            Command::IsoLevels => "Slide each level of the iso-surface over the values of its attribute, and set its opacity",
            Command::IsoSmooth => "Shade from the normals at the vertices, so the facets do not show, or facet by facet",
            Command::IsoHideData => "Show only the iso-surface, or the mesh it lies in as well",
            Command::StreamVector(_) => "The vector the selected streamlines follow",
            Command::StreamJittered => "Seeds at random places, spread evenly through the box, or in the middle of the cells of a grid",
            Command::StreamReshuffle => "Place the jittered seeds anew",
            Command::StreamBoth => "Follow the flow back to where it came from as well as forward",
            Command::StreamShowSeeds => "Mark the points the streamlines start from",
            Command::StreamShowData => "Draw the mesh the streamlines run through, or only the lines",
            Command::StreamCutoff => "No line runs longer than a cutoff length from its seed, in each direction",
            Command::StreamShowBox => "Draw the box the seeds are spread in, with its handles",
            Command::StreamSeeds => "Type the number of seeds (or the cells of the seed grid) and the cutoff length",
            Command::DisplaceVector(_) => "The vector the selected displace moves the points by",
            Command::DisplaceTrueSize => "Factor 1: the shape as it really is",
            Command::DisplaceExaggerate => "A factor that makes the largest movement about a tenth of the size of the data",
            Command::DisplaceReverse => "Move the points the other way: the factor changes its sign",
            Command::DisplaceFactor => "Type the factor the displacement is multiplied by",
            Command::GlyphVector(_) => "The vector the selected glyphs draw arrows for",
            Command::GlyphNormalize => "Draw all arrows the same length, or scale each by the length of its vector",
            Command::GlyphShowData => "Draw the mesh or the particles the arrows sit on, or only the arrows",
            Command::GlyphSize => "Type the arrow length (a fraction of the size of the data) and the most arrows drawn",
            _ => return None,
        })
    }

    /// The commands of the selected iso-surface, streamlines or displace.
    pub(crate) fn modifier_all(app: &App) -> Vec<Command> {
        let mut list = vec![];
        if let Some(x) = app.selected_iso() {
            list.extend((0..app.iso_choices().len() as u16).map(Command::IsoAttribute));
            if x.levels.len() < MAX_ISO_LEVELS {
                list.push(Command::IsoAddLevel);
            }
            if x.levels.len() > 1 {
                list.push(Command::IsoRemoveLevel);
            }
            list.extend([Command::IsoLevels, Command::IsoSmooth, Command::IsoHideData]);
        }
        if let Some(x) = app.selected_streams() {
            list.extend((0..app.vector_choices().len() as u16).map(Command::StreamVector));
            list.push(Command::StreamJittered);
            if x.jittered {
                list.push(Command::StreamReshuffle);
            }
            list.extend([
                Command::StreamBoth,
                Command::StreamShowSeeds,
                Command::StreamShowData,
                Command::StreamCutoff,
                Command::StreamShowBox,
                Command::StreamSeeds,
            ]);
        }
        if app.selected_glyphs().is_some() {
            list.extend((0..app.vector_choices().len() as u16).map(Command::GlyphVector));
            list.extend([Command::GlyphNormalize, Command::GlyphShowData, Command::GlyphSize]);
        }
        if app.selected_displace().is_some() {
            list.extend((0..app.vector_choices().len() as u16).map(Command::DisplaceVector));
            list.extend([Command::DisplaceTrueSize]);
            if app.exaggerated_factor().is_some() {
                list.push(Command::DisplaceExaggerate);
            }
            list.extend([Command::DisplaceReverse, Command::DisplaceFactor]);
        }
        list
    }

    /// Do it; false if it is not one of these.
    pub(crate) fn modifier_run(self, app: &mut App) -> bool {
        match self {
            Command::IsoAttribute(i) => {
                if let Some((name, (lo, hi))) = app.iso_choices().into_iter().nth(i as usize)
                    && let Some(ModifierKind::Isosurface(x)) = app.selected_modifier_kind_mut()
                {
                    x.attribute = Some(name);
                    // A level typed for one quantity means nothing for another: back to the middle of the values.
                    for l in &mut x.levels {
                        l.value = (lo + hi) * 0.5;
                    }
                }
            }
            Command::IsoAddLevel => {
                let range = app.selected_attribute_range().filter(|(lo, hi)| lo.is_finite() && hi.is_finite() && hi > lo).unwrap_or((0.0, 1.0));
                if let Some(ModifierKind::Isosurface(x)) = app.selected_modifier_kind_mut()
                    && x.levels.len() < MAX_ISO_LEVELS
                {
                    let (lo, hi) = range;
                    let last = x.levels.last().map_or((lo + hi) * 0.5, |l| l.value);
                    // Halfway between the last level and the top, or the bottom when the last is already near the top.
                    let value = if last < (lo + hi) * 0.5 + (hi - lo) * 0.4 { (last + hi) * 0.5 } else { (last + lo) * 0.5 };
                    x.levels.push(IsoLevel { value, opacity: 1.0 });
                }
            }
            Command::IsoRemoveLevel => {
                if let Some(ModifierKind::Isosurface(x)) = app.selected_modifier_kind_mut()
                    && x.levels.len() > 1
                {
                    x.levels.pop();
                }
            }
            Command::IsoSmooth | Command::IsoHideData => {
                if let Some(ModifierKind::Isosurface(x)) = app.selected_modifier_kind_mut() {
                    if self == Command::IsoSmooth {
                        x.smooth = !x.smooth;
                    } else {
                        x.hide_data = !x.hide_data;
                    }
                }
            }
            Command::StreamVector(i) => {
                if let Some(v) = app.vector_choices().into_iter().nth(i as usize)
                    && let Some(ModifierKind::Streamlines(x)) = app.selected_modifier_kind_mut()
                {
                    x.vector = Some(v);
                }
            }
            Command::StreamJittered
            | Command::StreamReshuffle
            | Command::StreamBoth
            | Command::StreamShowSeeds
            | Command::StreamShowData
            | Command::StreamShowBox
            | Command::StreamCutoff => {
                let bounds = app.selected_mod.and_then(|(owner, _)| app.session.owner_bounds(owner));
                if let Some(ModifierKind::Streamlines(x)) = app.selected_modifier_kind_mut() {
                    match self {
                        Command::StreamJittered => x.jittered = !x.jittered,
                        Command::StreamReshuffle => x.jitter_seed = x.jitter_seed.wrapping_add(1),
                        Command::StreamBoth => x.both = !x.both,
                        Command::StreamShowSeeds => x.show_seeds = !x.show_seeds,
                        Command::StreamShowData => x.show_data = !x.show_data,
                        Command::StreamShowBox => x.region.show_widget = !x.region.show_widget,
                        _ => x.cutoff = if x.cutoff.is_some() { None } else { Some(bounds.map_or(1.0, |b| (b.max - b.min).max_element() * 0.25).max(1e-6)) },
                    }
                }
            }
            Command::GlyphVector(i) => {
                if let Some(v) = app.vector_choices().into_iter().nth(i as usize)
                    && let Some(ModifierKind::Glyphs(g)) = app.selected_modifier_kind_mut()
                {
                    g.vector = Some(v);
                }
            }
            Command::GlyphNormalize | Command::GlyphShowData => {
                if let Some(ModifierKind::Glyphs(g)) = app.selected_modifier_kind_mut() {
                    if self == Command::GlyphNormalize {
                        g.normalize = !g.normalize;
                    } else {
                        g.show_data = !g.show_data;
                    }
                }
            }
            Command::StreamSeeds | Command::IsoLevels | Command::DisplaceFactor | Command::GlyphSize => {
                app.mod_edit = match self {
                    Command::StreamSeeds => ModEdit::StreamSeeds,
                    Command::IsoLevels => ModEdit::IsoLevels,
                    Command::GlyphSize => ModEdit::GlyphSize,
                    _ => ModEdit::DisplaceFactor,
                };
                app.mod_edit_open = true;
            }
            Command::DisplaceVector(i) => {
                if let Some(v) = app.vector_choices().into_iter().nth(i as usize)
                    && let Some(ModifierKind::Displace(x)) = app.selected_modifier_kind_mut()
                {
                    x.vector = Some(v);
                }
            }
            Command::DisplaceTrueSize | Command::DisplaceReverse | Command::DisplaceExaggerate => {
                let exaggerated = app.exaggerated_factor();
                if let Some(ModifierKind::Displace(x)) = app.selected_modifier_kind_mut() {
                    match self {
                        Command::DisplaceTrueSize => x.factor = 1.0,
                        Command::DisplaceReverse => x.factor = -x.factor,
                        _ => {
                            if let Some(f) = exaggerated {
                                x.factor = f;
                            }
                        }
                    }
                }
            }
            _ => return false,
        }
        true
    }
}
