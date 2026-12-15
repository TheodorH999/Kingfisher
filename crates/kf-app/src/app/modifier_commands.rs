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

    fn selected_pathlines(&self) -> Option<&Pathlines> {
        match &self.selected_modifier()?.kind {
            ModifierKind::Pathlines(x) => Some(x),
            _ => None,
        }
    }

    fn selected_streaks(&self) -> Option<&Streaklines> {
        match &self.selected_modifier()?.kind {
            ModifierKind::Streaklines(x) => Some(x),
            _ => None,
        }
    }

    fn selected_outliers(&self) -> Option<&Outliers> {
        match &self.selected_modifier()?.kind {
            ModifierKind::Outliers(x) => Some(x),
            _ => None,
        }
    }

    /// What outliers can look at, other than what they do: vectors (by length) and scalars, not the parts of a
    /// vector nor the lengths made of them.
    pub(crate) fn outlier_choices(&self) -> Vec<String> {
        let Some((owner, _)) = self.selected_mod else { return vec![] };
        let current = self.selected_outliers().and_then(|o| o.attribute.clone());
        let names: Vec<String> = self.session.owner_attributes(owner).into_iter().map(|a| a.0).collect();
        let groups = kf_core::vector_groups(&names);
        let vectors: Vec<String> = groups.iter().map(|g| g.0.clone()).collect();
        let scalars = names
            .iter()
            .enumerate()
            .filter(|(i, n)| !groups.iter().any(|g| g.1.contains(i)) && !vectors.iter().any(|v| **n == kf_core::magnitude_name(v)))
            .map(|(_, n)| n.clone());
        vectors.iter().cloned().chain(scalars).filter(|n| Some(n) != current.as_ref()).collect()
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

    fn selected_axes(&self) -> Option<&session::Axes> {
        match &self.selected_modifier()?.kind {
            ModifierKind::Axes(x) => Some(x),
            _ => None,
        }
    }

    fn selected_transform(&self) -> Option<&Transform> {
        match &self.selected_modifier()?.kind {
            ModifierKind::Transform(x) => Some(x),
            _ => None,
        }
    }

    fn selected_gradient(&self) -> Option<&session::Gradient> {
        match &self.selected_modifier()?.kind {
            ModifierKind::Gradient(x) => Some(x),
            _ => None,
        }
    }

    /// The fields the selected gradient could work on instead of its own, vectors first.
    pub(crate) fn gradient_choices(&self) -> Vec<String> {
        let Some((owner, _)) = self.selected_mod else { return vec![] };
        let current = self.selected_gradient().and_then(|g| g.attribute.clone());
        let made: Vec<String> = match owner {
            ModOwner::Dataset(d) => self.session.datasets.iter().filter(|x| x.id == d).flat_map(|x| x.size_attr_names()).collect(),
            ModOwner::Group(_) => vec![],
        };
        crate::ui::gradient_fields(&self.session.owner_attributes(owner), &made).into_iter().map(|f| f.0).filter(|n| Some(n) != current.as_ref()).collect()
    }

    /// Whether the field of the selected gradient is a vector (then it makes the vorticity, Q and so on).
    fn gradient_of_vector(&self) -> bool {
        let (Some((owner, _)), Some(g)) = (self.selected_mod, self.selected_gradient()) else { return false };
        let names: Vec<String> = self.session.owner_attributes(owner).into_iter().map(|a| a.0).collect();
        g.attribute.as_ref().is_some_and(|a| kf_core::vector_groups(&names).iter().any(|v| v.0 == *a))
    }

    fn selected_compare(&self) -> Option<&Compare> {
        match &self.selected_modifier()?.kind {
            ModifierKind::Compare(x) => Some(x),
            _ => None,
        }
    }

    /// The other data a comparison could be made with: sequences for a sequence, any other data for a single file.
    fn compare_others(&self) -> Vec<(u64, String, Option<std::path::PathBuf>)> {
        let Some((owner, _)) = self.selected_mod else { return vec![] };
        let (own, animated) = match owner {
            ModOwner::Dataset(ds) => (Some(ds), self.session.datasets.iter().any(|d| d.id == ds && d.is_animated())),
            ModOwner::Group(_) => (None, true),
        };
        let chosen = self.selected_compare().and_then(|c| c.other);
        self.session
            .datasets
            .iter()
            .filter(|d| Some(d.id) != own && Some(d.id) != chosen && d.object.is_some() && (d.is_animated() || !animated))
            .map(|d| (d.id, crate::ui::shown_name(d).to_string(), d.frames.first().map(|f| f.path.clone())))
            .collect()
    }

    /// The attributes this data and the one it is compared with both have, other than the one compared now.
    pub(crate) fn compare_attribute_choices(&self) -> Vec<String> {
        let (Some((owner, _)), Some(c)) = (self.selected_mod, self.selected_compare()) else { return vec![] };
        let Some(other) = c.other.and_then(|id| self.session.datasets.iter().find(|d| d.id == id)) else { return vec![] };
        self.session.owner_attributes(owner).into_iter().map(|a| a.0).filter(|n| other.attr_names.contains(n) && Some(n) != c.attribute.as_ref()).collect()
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
        let mut choices: Vec<String> = kf_core::vector_groups(&names).into_iter().map(|g| g.0).filter(|g| Some(g) != current.as_ref()).collect();
        // (Glyphs can also stand on the surface normals of a mesh.)
        if self.selected_glyphs().is_some() && self.session.owner_has_mesh(owner) && current.as_deref() != Some(session::SURFACE_NORMAL) {
            choices.push(session::SURFACE_NORMAL.to_string());
        }
        choices
    }

    fn vector_label(name: &str) -> &str {
        if name == session::SURFACE_NORMAL { "Surface normal" } else { name }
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
            Command::GlyphVector(i) => format!("Arrows show: {}", app.vector_choices().get(i as usize).map_or("", |c| App::vector_label(c))),
            Command::GlyphNormalize => {
                if app.selected_glyphs().is_some_and(|g| g.normalize) { "Arrows: length by the vector" } else { "Arrows: all the same length" }.into()
            }
            Command::GlyphShowData => on(app.selected_glyphs().is_some_and(|g| g.show_data), "the data under the arrows"),
            Command::GlyphSize => "Arrows: length and number".into(),
            Command::PathSettings => "Pathlines: particles, length and color".into(),
            Command::PathShowParticles => on(app.selected_pathlines().is_some_and(|p| p.show_particles), "the particles with the pathlines"),
            Command::StreakSettings => "Streaklines: lines, length and color".into(),
            Command::StreakShowParticles => on(app.selected_streaks().is_some_and(|s| s.show_particles), "the particles with the streaklines"),
            Command::StreakShowBox => on(app.selected_streaks().is_some_and(|s| s.region.show_widget), "the streakline box in the viewport"),
            Command::StreakBoxFit => "Streaklines: box around the data".into(),
            Command::OutlierBroken => {
                if app.selected_outliers().is_some_and(|o| o.broken) { "Outliers: stop looking for NaN" } else { "Outliers: look for NaN" }.into()
            }
            Command::OutlierFar => {
                if app.selected_outliers().is_some_and(|o| o.far) { "Outliers: stop looking for far points" } else { "Outliers: look for far points" }.into()
            }
            Command::OutlierAbove => {
                if app.selected_outliers().is_some_and(|o| o.above) { "Outliers: stop looking for too high" } else { "Outliers: look for too high" }.into()
            }
            Command::OutlierBelow => {
                if app.selected_outliers().is_some_and(|o| o.below) { "Outliers: stop looking for too low" } else { "Outliers: look for too low" }.into()
            }
            Command::OutlierOutside => {
                if app.selected_outliers().is_some_and(|o| o.outside) { "Outliers: stop looking outside a box" } else { "Outliers: look outside a box" }.into()
            }
            Command::OutlierAttribute(i) => format!("Outliers by: {}", app.outlier_choices().get(i as usize).map_or("", |c| c.as_str())),
            Command::OutlierLimits => "Outliers: how far, how high, how low".into(),
            Command::OutlierShowBox => on(app.selected_outliers().is_some_and(|o| o.region.show_widget), "the outlier box in the viewport"),
            Command::OutlierBoxFit => "Outliers: box around the data".into(),
            Command::OutlierFindFirst => "Outliers: go to the first frame with some".into(),
            Command::AxesBox => on(app.selected_axes().is_some_and(|a| a.box_lines), "the axes box"),
            Command::AxesTicks => on(app.selected_axes().is_some_and(|a| a.ticks), "the axes ticks and numbers"),
            Command::AxesSettings => "Axes: unit, size and color".into(),
            Command::TransformHandles => on(app.selected_transform().is_some_and(|t| t.show_widget), "the transform handles in the viewport"),
            Command::TransformUniform => {
                if app.selected_transform().is_some_and(|t| t.uniform) { "Transform: scale each axis apart" } else { "Transform: same scale on all axes" }
                    .into()
            }
            Command::TransformReset => "Transform: reset (no move, turn or scale)".into(),
            Command::TransformPivot => "Transform: pivot at the middle of the data".into(),
            Command::TransformSettings => "Transform: move, turn and scale".into(),
            Command::CalcEdit => "Calculator: name and expression".into(),
            Command::CompareWith(i) => format!("Compare with: {}", app.compare_others().get(i as usize).map_or("", |o| o.1.as_str())),
            Command::CompareAttribute(i) => format!("Compare: attribute {}", app.compare_attribute_choices().get(i as usize).map_or("", |c| c.as_str())),
            Command::CompareValuesFrom => if app.selected_compare().is_some_and(|c| c.method == CompareMethod::Nearest) {
                "Compare: values from an average of the points around"
            } else {
                "Compare: values from the nearest point"
            }
            .into(),
            Command::CompareKeepOther => if app.selected_compare().is_some_and(|c| c.keep_other) {
                "Compare: do not keep the other's values"
            } else {
                "Compare: keep the other's values"
            }
            .into(),
            Command::CompareUncovered(k) => match k {
                0 => "Compare: hide the places with no match",
                1 => "Compare: color the places with no match",
                _ => "Compare: difference 0 where there is no match",
            }
            .into(),
            Command::CompareSettings => "Compare: reach and name".into(),
            Command::GradientField(i) => format!("Gradient of: {}", app.gradient_choices().get(i as usize).map_or("", |c| c.as_str())),
            Command::GradientMethod => if app.selected_gradient().is_some_and(|g| g.method == kf_core::gradient::Method::LeastSquares) {
                "Gradient: by Green–Gauss"
            } else {
                "Gradient: by least squares"
            }
            .into(),
            Command::GradientQ => {
                on(app.selected_gradient().is_some_and(|g| g.outputs.q), "the Q criterion").replace("Hide", "Stop making").replace("Show", "Make")
            }
            Command::GradientVorticity => {
                on(app.selected_gradient().is_some_and(|g| g.outputs.vorticity), "the vorticity").replace("Hide", "Stop making").replace("Show", "Make")
            }
            Command::GradientLambda2 => {
                on(app.selected_gradient().is_some_and(|g| g.outputs.lambda2), "lambda2").replace("Hide", "Stop making").replace("Show", "Make")
            }
            Command::GradientDivergence => {
                on(app.selected_gradient().is_some_and(|g| g.outputs.divergence), "the divergence").replace("Hide", "Stop making").replace("Show", "Make")
            }
            Command::GradientTensor => {
                on(app.selected_gradient().is_some_and(|g| g.outputs.tensor), "the gradient tensor").replace("Hide", "Stop making").replace("Show", "Make")
            }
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
            Command::PathSettings => "Type how many particles get a path, how many frames it stays, and pick its color",
            Command::PathShowParticles => "Draw the particles too, or only the lines",
            Command::StreakSettings => "Type how many lines there are, how many frames each stays, and pick their color",
            Command::StreakShowParticles => "Draw the particles too, or only the lines",
            Command::StreakShowBox => "Draw the box the streaklines are released in, with its handles",
            Command::StreakBoxFit => "Make the streakline box as big as the data",
            Command::OutlierBroken => "Mark coordinates and values that are NaN or infinite",
            Command::OutlierFar => "Mark points that left the rest",
            Command::OutlierAbove => "Mark points whose value (for a vector: its length) is above a limit",
            Command::OutlierBelow => "Mark points whose value is below a limit",
            Command::OutlierOutside => "Mark points outside a box, for a tank or domain whose size you know",
            Command::OutlierAttribute(_) => "The attribute (a vector by its length, or a scalar) that too high and too low are judged by",
            Command::OutlierLimits => "Type how far a point may be from the rest, and the highest and lowest value",
            Command::OutlierShowBox => "Draw the box of the outside rule, with its handles",
            Command::OutlierBoxFit => "Make the outlier box a good deal larger than the data",
            Command::OutlierFindFirst => "Search the frames for the first one that has outliers, and go there",
            Command::GlyphSize => "Type the arrow length (a fraction of the size of the data) and the most arrows drawn",
            Command::AxesBox => "The edges of the box around the data, those behind it left out",
            Command::AxesTicks => "The numbers along the edges and the names of the axes",
            Command::AxesSettings => "Type the unit written after the numbers, how large the lines and numbers are, and pick their color",
            Command::TransformHandles => "Draw the arrows, rings and circle that move, turn and scale the data in the viewport",
            Command::TransformUniform => "Scale all three axes the same, or each axis of the data on its own",
            Command::TransformReset => "No translation, no rotation, scale 1",
            Command::TransformPivot => "Turn and scale around the middle of the data, and keep it where it is on screen",
            Command::TransformSettings => "Type the translation, the rotation in degrees and the scale",
            Command::CalcEdit => "Type the name of the new attribute and the expression it is computed by",
            Command::CompareWith(_) => "The sequence or file the selected comparison sets this data against",
            Command::CompareAttribute(_) => "The attribute both have that is compared",
            Command::CompareValuesFrom => {
                "How the values of the other are brought to the places of this: an average of the points around, or the nearest point"
            }
            Command::CompareKeepOther => "Also make an attribute with the values of the other at these places",
            Command::CompareUncovered(_) => "What is done with the places that have none of the other within reach",
            Command::GradientField(_) => "The vector (a velocity) or scalar (a pressure) the selected gradient differentiates",
            Command::GradientMethod => "Green–Gauss sums the face values times the face areas; least squares fits the differences to the neighbouring cells",
            Command::GradientQ => "Q criterion as data on the cells: positive where the flow turns more than it is stretched, for iso-surfaces of vortices",
            Command::GradientVorticity => "The curl of the vector as vorticity_x, _y, _z and its magnitude",
            Command::GradientLambda2 => "lambda2 as data on the cells: negative in the core of a vortex",
            Command::GradientDivergence => "How much the vector spreads out, as data on the cells",
            Command::GradientTensor => "All nine derivatives as grad_<name>_xx ... zz, which the calculator's tensor functions read",
            Command::CompareSettings => "Type how far the other's points reach, in times their spacing, and what the difference is called",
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
        if app.selected_pathlines().is_some() {
            list.extend([Command::PathSettings, Command::PathShowParticles]);
        }
        if app.selected_streaks().is_some() {
            list.extend([Command::StreakSettings, Command::StreakShowParticles, Command::StreakShowBox, Command::StreakBoxFit]);
        }
        if let Some(o) = app.selected_outliers() {
            list.extend([Command::OutlierBroken, Command::OutlierFar, Command::OutlierAbove, Command::OutlierBelow, Command::OutlierOutside]);
            list.extend((0..app.outlier_choices().len() as u16).map(Command::OutlierAttribute));
            list.push(Command::OutlierLimits);
            if o.outside {
                list.extend([Command::OutlierShowBox, Command::OutlierBoxFit]);
            }
            if matches!(app.selected_mod, Some((ModOwner::Dataset(d), _)) if app.session.datasets.iter().any(|x| x.id == d && x.is_animated())) {
                list.push(Command::OutlierFindFirst);
            }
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
        if app.selected_axes().is_some() {
            list.extend([Command::AxesBox, Command::AxesTicks, Command::AxesSettings]);
        }
        if let Some(t) = app.selected_transform() {
            list.extend([Command::TransformHandles, Command::TransformUniform]);
            if t.translate != Vec3::ZERO || t.rotation != glam::Quat::IDENTITY || t.scale != Vec3::ONE {
                list.push(Command::TransformReset);
            }
            if app.selected_mod.and_then(|(owner, _)| app.session.owner_bounds(owner)).is_some_and(|b| !b.is_empty()) {
                list.push(Command::TransformPivot);
            }
            list.push(Command::TransformSettings);
        }
        if matches!(app.selected_modifier().map(|m| &m.kind), Some(ModifierKind::Calculator(_))) {
            list.push(Command::CalcEdit);
        }
        if let Some(c) = app.selected_compare() {
            list.extend((0..app.compare_others().len() as u16).map(Command::CompareWith));
            list.extend((0..app.compare_attribute_choices().len() as u16).map(Command::CompareAttribute));
            list.extend([Command::CompareValuesFrom, Command::CompareKeepOther]);
            let now = match c.uncovered {
                Uncovered::Hide => 0,
                Uncovered::Color(_) => 1,
                Uncovered::Zero => 2,
            };
            list.extend((0..3).filter(|k| *k != now).map(Command::CompareUncovered));
            list.push(Command::CompareSettings);
        }
        if app.selected_gradient().is_some() {
            list.extend((0..app.gradient_choices().len() as u16).map(Command::GradientField));
            list.push(Command::GradientMethod);
            if app.gradient_of_vector() {
                list.extend([Command::GradientQ, Command::GradientVorticity, Command::GradientLambda2, Command::GradientDivergence, Command::GradientTensor]);
            }
        }
        list
    }

    /// Do it; false if it is not one of these.
    pub(crate) fn modifier_run(self, app: &mut App, ctx: &egui::Context) -> bool {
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
            Command::PathShowParticles | Command::StreakShowParticles | Command::StreakShowBox => match app.selected_modifier_kind_mut() {
                Some(ModifierKind::Pathlines(p)) => p.show_particles = !p.show_particles,
                Some(ModifierKind::Streaklines(s)) => {
                    if self == Command::StreakShowBox {
                        s.region.show_widget = !s.region.show_widget;
                    } else {
                        s.show_particles = !s.show_particles;
                    }
                }
                _ => {}
            },
            Command::StreakBoxFit | Command::OutlierBoxFit => {
                let bounds = app.selected_mod.and_then(|(owner, _)| app.session.owner_bounds(owner));
                let grow = if self == Command::OutlierBoxFit { 1.5 } else { 1.0 };
                let region = match app.selected_modifier_kind_mut() {
                    Some(ModifierKind::Streaklines(s)) => Some(&mut s.region),
                    Some(ModifierKind::Outliers(o)) => Some(&mut o.region),
                    _ => None,
                };
                if let (Some(b), Some(r)) = (bounds, region) {
                    r.shape = ClipShape::Box { center: b.center(), size: (b.max - b.min) * grow };
                }
            }
            Command::OutlierBroken
            | Command::OutlierFar
            | Command::OutlierAbove
            | Command::OutlierBelow
            | Command::OutlierOutside
            | Command::OutlierShowBox => {
                if let Some(ModifierKind::Outliers(o)) = app.selected_modifier_kind_mut() {
                    match self {
                        Command::OutlierBroken => o.broken = !o.broken,
                        Command::OutlierFar => o.far = !o.far,
                        Command::OutlierAbove => o.above = !o.above,
                        Command::OutlierBelow => o.below = !o.below,
                        Command::OutlierOutside => o.outside = !o.outside,
                        _ => o.region.show_widget = !o.region.show_widget,
                    }
                }
            }
            Command::OutlierAttribute(i) => {
                if let Some(a) = app.outlier_choices().into_iter().nth(i as usize)
                    && let Some(ModifierKind::Outliers(o)) = app.selected_modifier_kind_mut()
                {
                    o.attribute = Some(a);
                }
            }
            Command::OutlierFindFirst => {
                if let Some((ModOwner::Dataset(d), _)) = app.selected_mod {
                    app.session.find_first_outlier(ctx, d);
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
            Command::StreamSeeds
            | Command::IsoLevels
            | Command::DisplaceFactor
            | Command::GlyphSize
            | Command::PathSettings
            | Command::StreakSettings
            | Command::OutlierLimits => {
                app.mod_edit = match self {
                    Command::StreamSeeds => ModEdit::StreamSeeds,
                    Command::IsoLevels => ModEdit::IsoLevels,
                    Command::GlyphSize => ModEdit::GlyphSize,
                    Command::PathSettings => ModEdit::PathSettings,
                    Command::StreakSettings => ModEdit::StreakSettings,
                    Command::OutlierLimits => ModEdit::OutlierLimits,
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
            Command::AxesBox
            | Command::AxesTicks
            | Command::TransformHandles
            | Command::TransformUniform
            | Command::TransformReset
            | Command::TransformPivot => {
                let bounds = app.selected_mod.and_then(|(owner, _)| app.session.owner_bounds(owner));
                match app.selected_modifier_kind_mut() {
                    Some(ModifierKind::Axes(a)) => {
                        if self == Command::AxesBox {
                            a.box_lines = !a.box_lines;
                        } else {
                            a.ticks = !a.ticks;
                        }
                    }
                    Some(ModifierKind::Transform(t)) => match self {
                        Command::TransformHandles => t.show_widget = !t.show_widget,
                        Command::TransformUniform => {
                            t.uniform = !t.uniform;
                            if t.uniform {
                                t.scale = Vec3::splat(t.scale.x);
                            }
                        }
                        Command::TransformReset => (t.translate, t.rotation, t.scale) = (Vec3::ZERO, glam::Quat::IDENTITY, Vec3::ONE),
                        _ => {
                            if let Some(b) = bounds {
                                // Everything stays where it is on screen: the point that was at the pivot stays at the handles.
                                let (c, m) = (b.center(), t.matrix());
                                t.pivot = c;
                                t.translate = m.transform_point3(c) - c;
                            }
                        }
                    },
                    _ => {}
                }
            }
            Command::AxesSettings | Command::TransformSettings | Command::CalcEdit | Command::CompareSettings => {
                app.mod_edit = match self {
                    Command::AxesSettings => ModEdit::AxesSettings,
                    Command::TransformSettings => ModEdit::TransformSettings,
                    Command::CalcEdit => ModEdit::CalcEdit,
                    _ => ModEdit::CompareSettings,
                };
                app.mod_edit_open = true;
            }
            Command::CompareWith(i) => {
                if let Some((id, _, file)) = app.compare_others().into_iter().nth(i as usize) {
                    let other: Vec<String> = app.session.datasets.iter().find(|d| d.id == id).map(|d| d.attr_names.clone()).unwrap_or_default();
                    let ours: Vec<String> =
                        app.selected_mod.map(|(o, _)| app.session.owner_attributes(o).into_iter().map(|a| a.0).collect()).unwrap_or_default();
                    // (The attribute compared has to be one both have.)
                    let common: Vec<&String> = ours.iter().filter(|n| other.contains(n)).collect();
                    if let Some(ModifierKind::Compare(c)) = app.selected_modifier_kind_mut() {
                        (c.other, c.file) = (Some(id), file);
                        if c.attribute.as_ref().is_none_or(|a| !common.contains(&a)) {
                            c.attribute = common.iter().find(|n| n.as_str() != "id").or(common.first()).map(|n| (*n).clone());
                        }
                    }
                }
            }
            Command::GradientField(i) => {
                if let Some(a) = app.gradient_choices().into_iter().nth(i as usize)
                    && let Some(ModifierKind::Gradient(g)) = app.selected_modifier_kind_mut()
                {
                    g.attribute = Some(a);
                }
            }
            Command::GradientMethod
            | Command::GradientQ
            | Command::GradientVorticity
            | Command::GradientLambda2
            | Command::GradientDivergence
            | Command::GradientTensor => {
                if let Some(ModifierKind::Gradient(g)) = app.selected_modifier_kind_mut() {
                    match self {
                        Command::GradientMethod => {
                            g.method = if g.method == kf_core::gradient::Method::LeastSquares {
                                kf_core::gradient::Method::GreenGauss
                            } else {
                                kf_core::gradient::Method::LeastSquares
                            }
                        }
                        Command::GradientQ => g.outputs.q = !g.outputs.q,
                        Command::GradientVorticity => g.outputs.vorticity = !g.outputs.vorticity,
                        Command::GradientLambda2 => g.outputs.lambda2 = !g.outputs.lambda2,
                        Command::GradientDivergence => g.outputs.divergence = !g.outputs.divergence,
                        _ => g.outputs.tensor = !g.outputs.tensor,
                    }
                }
            }
            Command::CompareAttribute(i) => {
                if let Some(a) = app.compare_attribute_choices().into_iter().nth(i as usize)
                    && let Some(ModifierKind::Compare(c)) = app.selected_modifier_kind_mut()
                {
                    c.attribute = Some(a);
                }
            }
            Command::CompareValuesFrom | Command::CompareKeepOther | Command::CompareUncovered(_) => {
                if let Some(ModifierKind::Compare(c)) = app.selected_modifier_kind_mut() {
                    match self {
                        Command::CompareValuesFrom => {
                            c.method = if c.method == CompareMethod::Nearest { CompareMethod::Average } else { CompareMethod::Nearest }
                        }
                        Command::CompareKeepOther => c.keep_other = !c.keep_other,
                        Command::CompareUncovered(0) => c.uncovered = Uncovered::Hide,
                        Command::CompareUncovered(1) => c.uncovered = Uncovered::Color(Uncovered::GREY),
                        _ => c.uncovered = Uncovered::Zero,
                    }
                }
            }
            _ => return false,
        }
        true
    }
}
