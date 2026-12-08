//! Streaklines: the paths of the particles that passed through a box, from the moment they were in it.
//! The state is advanced one frame at a time; a streak lives for a number of frames after its particle
//! was first seen in the box, and new particles take the place of the ones that expire (so the box keeps releasing).
use glam::Vec3;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};

static VERSIONS: AtomicU64 = AtomicU64::new(1);

/// What decides the streaks.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    /// The box as half-spaces in the data's own coordinates: kept where `a x + b y + c z + d >= 0` for all of them.
    pub planes: Vec<[f32; 4]>,
    /// At most this many streaks at a time.
    pub count: usize,
    /// How many frames a streak stays, counted from the frame its particle was first seen in the box.
    pub length: usize,
}

impl Params {
    fn inside(&self, p: Vec3) -> bool {
        self.planes.iter().all(|e| e[0] * p.x + e[1] * p.y + e[2] * p.z + e[3] >= 0.0)
    }
}

/// One streak: a particle and where it was (and what its value was) from the frame it entered the box on.
#[derive(Clone, Debug)]
pub struct Member {
    pub index: u32,
    pub entered: usize,
    /// Position and attribute value (NaN: unknown) in the frames `entered`, `entered + 1`, ...
    pub points: Vec<(Vec3, f32)>,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub members: Vec<Member>,
    /// The frame the state is for.
    pub last: Option<usize>,
    points: usize,
    /// A number nobody else has, new with every change, so what was made from the state knows when to be made again.
    pub version: u64,
}

fn hash(i: usize) -> u64 {
    (i as u64).wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
}

impl State {
    /// Take in the next frame. A frame that does not follow the last one (or has another number of points)
    /// starts the streaks again.
    pub fn advance(&mut self, frame: usize, positions: &[Vec3], values: Option<&[f32]>, p: &Params) {
        if self.points != positions.len() || self.last.is_some_and(|l| l + 1 != frame) {
            self.members.clear();
            self.points = positions.len();
        }
        for m in &mut self.members {
            let i = m.index as usize;
            m.points.push((positions[i], values.map_or(f32::NAN, |v| v[i])));
        }
        self.members.retain(|m| frame - m.entered <= p.length);
        // Particles in the box that have no streak yet; as many as there is room for, and no more than a fair
        // share per frame, picked by a fixed scramble of their index so they are spread through the box.
        let room = p.count.saturating_sub(self.members.len());
        let quota = room.min(p.count.div_ceil(p.length + 1));
        if quota > 0 {
            let have: HashSet<u32> = self.members.iter().map(|m| m.index).collect();
            let mut candidates: Vec<(u64, u32)> =
                positions.iter().enumerate().filter(|(i, pos)| p.inside(**pos) && !have.contains(&(*i as u32))).map(|(i, _)| (hash(i), i as u32)).collect();
            if candidates.len() > quota {
                candidates.select_nth_unstable(quota);
                candidates.truncate(quota);
            }
            candidates.sort_unstable();
            for (_, index) in candidates {
                let i = index as usize;
                self.members.push(Member { index, entered: frame, points: vec![(positions[i], values.map_or(f32::NAN, |v| v[i]))] });
            }
        }
        self.last = Some(frame);
        self.version = VERSIONS.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 100 particles along x, particle i at x = i + frame (everything drifts one unit per frame).
    fn frame(f: usize) -> Vec<Vec3> {
        (0..100).map(|i| Vec3::new(i as f32 + f as f32, 0.0, 0.0)).collect()
    }

    /// A box around x = 50 .. 53 (any y, z).
    fn params(count: usize, length: usize) -> Params {
        Params {
            planes: vec![
                [1.0, 0.0, 0.0, -50.0],
                [-1.0, 0.0, 0.0, 53.0],
                [0.0, 1.0, 0.0, 1.0],
                [0.0, -1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0, 1.0],
                [0.0, 0.0, -1.0, 1.0],
            ],
            count,
            length,
        }
    }

    #[test]
    fn particles_that_pass_through_the_box_get_streaks_from_the_moment_they_are_in_it() {
        let (p, mut s) = (params(100, 5), State::default());
        for f in 0..4 {
            s.advance(f, &frame(f), None, &p);
        }
        // Each frame one more particle reaches x = 50 (the box's near face): at frame 3 that is i = 47.
        let entered_at = |f: usize| -> Vec<u32> {
            let mut v: Vec<u32> = s.members.iter().filter(|m| m.entered == f).map(|m| m.index).collect();
            v.sort();
            v
        };
        assert_eq!(entered_at(3), vec![47]);
        assert_eq!(entered_at(2), vec![48]);
        // Frame 0: everything that was in the box then (x = 50..=53).
        assert_eq!(entered_at(0), vec![50, 51, 52, 53]);
        // A particle that was there at frame 0 has been followed since.
        let m = s.members.iter().find(|m| m.index == 50).unwrap();
        assert_eq!((m.entered, m.points.len()), (0, 4));
        assert_eq!(m.points[3].0.x, 53.0, "it is where it is now");
        assert!(s.members.iter().all(|m| m.points.iter().all(|(p, _)| p.is_finite())));
    }

    #[test]
    fn streaks_expire_after_their_length_and_the_box_keeps_releasing() {
        let (p, mut s) = (params(100, 2), State::default());
        for f in 0..10 {
            s.advance(f, &frame(f), None, &p);
        }
        // Nothing is older than 2 frames, and every streak has at most 3 points.
        assert!(s.members.iter().all(|m| 9 - m.entered <= 2 && m.points.len() <= 3));
        assert!(s.members.iter().any(|m| m.entered == 9), "new particles entered the box");
    }

    #[test]
    fn at_most_the_asked_number_of_streaks_and_a_fair_share_per_frame() {
        let (p, mut s) = (params(4, 3), State::default());
        for f in 0..6 {
            s.advance(f, &frame(f), None, &p);
        }
        assert!(s.members.len() <= 4);
        // 4 streaks over 4 frames of life: one new one per frame.
        let mut entered: Vec<usize> = s.members.iter().map(|m| m.entered).collect();
        entered.sort();
        entered.dedup();
        assert_eq!(entered.len(), s.members.len(), "{entered:?}");
    }

    #[test]
    fn a_jump_in_time_or_another_number_of_points_starts_over() {
        let (p, mut s) = (params(100, 5), State::default());
        for f in 0..3 {
            s.advance(f, &frame(f), None, &p);
        }
        s.advance(10, &frame(10), None, &p);
        assert!(s.members.iter().all(|m| m.entered == 10));
        s.advance(11, &frame(11)[..60], None, &p);
        assert!(s.members.iter().all(|m| m.entered == 11));
    }

    #[test]
    fn values_are_kept_along_the_streak() {
        let (p, mut s) = (params(100, 5), State::default());
        for f in 0..3 {
            let values: Vec<f32> = (0..100).map(|i| (i * 10 + f) as f32).collect();
            s.advance(f, &frame(f), Some(&values), &p);
        }
        let m = s.members.iter().find(|m| m.index == 50).unwrap();
        assert_eq!(m.points.iter().map(|p| p.1).collect::<Vec<_>>(), vec![500.0, 501.0, 502.0]);
    }
}
