//! wgpu renderer: draws a scene into an offscreen texture shown by egui.
mod camera;
mod colormap;
mod renderer;
mod viewport;
pub use camera::{Camera, CameraAnimation, FOCUS_SECONDS, TURN_SECONDS, ViewTurn};
pub use colormap::{Colormap, LUT_WIDTH, MAX_CUSTOM, parse_colormap, sample_stops as sample_ramp};
pub use renderer::{
    Axis, CLIP_VOLUME_RES, CLIP_VOLUME_SLOTS, Cavity, ClipVolume, ColorMode, DEFAULT_BACKGROUND, DEFAULT_PART_COLOR, GlyphInstance, GridSettings,
    MAX_CLIP_PLANES, ObjectColors, ObjectStyle, PointLook, Renderer, Representation, SceneObject, TRANSLUCENT_OPACITY, ViewMode, clip_plane_equation,
    random_color, typical_point_spacing,
};
pub use viewport::Viewport;
