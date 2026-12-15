//! Naming the steps of the undo history: what changed between two states.
use super::*;
use serde::Serialize;

impl Session {
    /// A short name for the edit that turned `before` into `after`.
    pub fn describe_step(&self, before: &EditState, after: &EditState) -> String {
        // Making or removing a group also moves what was in it: the group is what one did.
        if let Some(g) = after.groups.iter().find(|g| !before.groups.iter().any(|b| b.id == g.id)) {
            return format!("Added {}", g.name);
        }
        if let Some(g) = before.groups.iter().find(|g| !after.groups.iter().any(|a| a.id == g.id)) {
            return format!("Removed {}", g.name);
        }

        // A dataset taken away or brought back is one step on its own.
        let name_of = |d: &crate::persist::SavedDataset| {
            if !d.name.trim().is_empty() {
                d.name.clone()
            } else {
                self.trash
                    .get(&d.id)
                    .and_then(|f| f.first())
                    .and_then(|p| p.file_stem())
                    .map_or_else(|| "a dataset".to_string(), |s| s.to_string_lossy().into_owned())
            }
        };
        if let Some(d) = before.datasets.iter().find(|d| !after.datasets.iter().any(|a| a.id == d.id)) {
            return format!("Removed {}", name_of(d));
        }
        if let Some(d) = after.datasets.iter().find(|d| !before.datasets.iter().any(|b| b.id == d.id)) {
            return format!("Added back {}", name_of(d));
        }

        // A ruler or protractor made or taken away is a step on its own.
        if let Some((_, r)) = after.rulers.iter().find(|(id, _)| !before.rulers.iter().any(|(b, _)| b == id)) {
            return format!("Added {}", r.name);
        }
        if let Some((_, r)) = before.rulers.iter().find(|(id, _)| !after.rulers.iter().any(|(a, _)| a == id)) {
            return format!("Removed {}", r.name);
        }

        let mut done: Vec<String> = vec![];
        for (id, r) in &after.rulers {
            let Some((_, was)) = before.rulers.iter().find(|(b, _)| b == id) else { continue };
            if was.name != r.name {
                done.push(format!("Renamed {} to {}", was.name, r.name));
            }
            if was.visible != r.visible {
                done.push(format!("{} {}", if r.visible { "Showed" } else { "Hid" }, r.name));
            }
            if was.color != r.color {
                done.push(format!("Colored {}", r.name));
            }
            if (was.a, was.b, was.corner) != (r.a, r.b, r.corner) {
                done.push(format!("Moved the points of {}", r.name));
            }
            if (was.group, was.at_top, was.after) != (r.group, r.at_top, r.after) {
                done.push(format!("Moved {} in the list", r.name));
            }
        }
        if before.rulers.iter().map(|(id, _)| id).ne(after.rulers.iter().map(|(id, _)| id)) && done.is_empty() {
            done.push("Reordered the rulers".into());
        }
        for g in &after.groups {
            let Some(was) = before.groups.iter().find(|b| b.id == g.id) else { continue };
            if was.name != g.name {
                done.push(format!("Renamed {} to {}", was.name, g.name));
            }
            if was.visible != g.visible {
                done.push(format!("{} {}", if g.visible { "Showed" } else { "Hid" }, g.name));
            }
            if was.parent != g.parent {
                done.push(format!("Moved {}", g.name));
            }
            modifier_changes(&g.name, &was.modifiers, &g.modifiers, &mut done);
        }
        for d in &after.datasets {
            let Some(was) = before.datasets.iter().find(|b| b.id == d.id) else { continue };
            if was == d {
                continue;
            }
            let name = if d.name.trim().is_empty() { self.owner_name(ModOwner::Dataset(d.id)) } else { d.name.clone() };
            if was.name != d.name {
                done.push(format!("Renamed to {name}"));
            }
            if was.group != d.group {
                match d.group.and_then(|id| after.groups.iter().find(|g| g.id == id)) {
                    Some(g) => done.push(format!("Moved {name} into {}", g.name)),
                    None => done.push(format!("Moved {name} out of its group")),
                }
            }
            modifier_changes(&name, &was.modifiers, &d.modifiers, &mut done);
            // Everything about the look, as one entry: pasting display settings changes much at once.
            let mut look: Vec<String> = vec![];
            if was.color_by != d.color_by {
                look.push("color by".into());
            }
            if was.manual_range != d.manual_range || was.symmetric != d.symmetric {
                look.push("color range".into());
            }
            if was.lock_range != d.lock_range {
                look.push("range lock".into());
            }
            if was.notation != d.notation {
                look.push("number format".into());
            }
            if let (Some(a), Some(b)) = (&was.style, &d.style) {
                if a.visible != b.visible {
                    done.push(format!("{} {name}", if b.visible { "Showed" } else { "Hid" }));
                }
                look.extend(changed_fields(a, b).into_iter().filter(|f| f != "visible"));
            }
            look.dedup();
            if !look.is_empty() {
                done.push(format!("{name}: {}", short_list(&look)));
            }
        }
        match done.len() {
            0 if before.datasets.iter().map(|d| d.id).ne(after.datasets.iter().map(|d| d.id)) => "Reordered the list".into(),
            0 => "Edit".into(),
            1 => done.remove(0),
            n => format!("{} (+{} more)", done[0], n - 1),
        }
    }
}

fn modifier_changes(owner: &str, before: &[SavedModifier], after: &[SavedModifier], done: &mut Vec<String>) {
    let name = |m: &SavedModifier| m.to_kind().name();
    for m in after {
        let Some(was) = before.iter().find(|b| b.id == m.id) else {
            done.push(format!("Added {} to {owner}", name(m)));
            continue;
        };
        if was.enabled != m.enabled {
            done.push(format!("{owner}: {} {}", name(m), if m.enabled { "on" } else { "off" }));
        }
        if was.parent != m.parent {
            done.push(format!("{owner}: moved {}", name(m)));
        }
        if was.kind != m.kind {
            let fields = changed_fields(&was.kind, &m.kind);
            done.push(format!("{owner}: {} {}", name(m), short_list(&fields)));
        }
    }
    for m in before.iter().filter(|m| !after.iter().any(|a| a.id == m.id)) {
        done.push(format!("Removed {} from {owner}", name(m)));
    }
}

/// The settings that differ between two values of the same kind, in words.
fn changed_fields<T: Serialize>(before: &T, after: &T) -> Vec<String> {
    // A modifier's settings are written as `{"Clip": {..}}`; look inside.
    let fields = |v: &T| {
        let v = serde_json::to_value(v).unwrap_or_default();
        match v.as_object() {
            Some(o) if o.len() == 1 => o.values().next().and_then(|x| x.as_object()).cloned().unwrap_or_default(),
            Some(o) => o.clone(),
            None => Default::default(),
        }
    };
    let (a, b) = (fields(before), fields(after));
    let mut out: Vec<String> = vec![];
    for (key, value) in &b {
        if a.get(key) == Some(value) {
            continue;
        }
        let word = match key.as_str() {
            "lo" | "hi" => "range",
            "log" | "log_scale" => "log scale",
            "origin" | "center" | "pivot" => "position",
            "normal" => "direction",
            "translate" => "translation",
            "invert" => "side",
            "crinkle" => "whole cells",
            "clip_box" | "size" => "box",
            "clip_mesh" => "mesh",
            "file" => "other sequence",
            "average" => "method",
            "uncovered" => "particles without a value",
            "keep_other" => "values of the other",
            "show_widget" => "handles",
            "show_data" | "show_particles" => "data shown",
            "expr" => "expression",
            "max_count" | "count" => "number",
            "reverse_map" => "reversed colormap",
            "below" | "above" => "colors outside the range",
            "flat_shading" => "shading",
            "point_world" | "point_world_size" => "point size",
            other => other,
        }
        .replace('_', " ");
        if !out.contains(&word) {
            out.push(word);
        }
    }
    out
}

fn short_list(words: &[String]) -> String {
    match words.len() {
        0 => "changed".into(),
        1..=3 => words.join(", "),
        n => format!("{} and {} more", words[..2].join(", "), n - 2),
    }
}
