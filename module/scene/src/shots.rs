// Copyright (C) 2026  David Darras
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! The camera of a scene: the movements that the script asks for, blended with the camera of the game as the game does.
//!
//! The view of a frame needs the place of the player (a camera can follow them) and the camera of the game: the caller gives both.

use glam::{Mat3, Quat, Vec3};

/// The values of a script that take a number of the start or of the end that is already set.
const OF_THE_START: f32 = 100_000_000.0 - 8.0;
const OF_THE_END: f32 = 200_000_000.0 - 16.0;
/// The kind of a camera that turns around the point that it looks at, and the one whose places are the ones of the player.
const AROUND: i32 = 1;
const NEAR_PLAYER: i32 = 2;
/// The width of the screen for a height of 1.
const WIDE: f32 = 400.0 / 240.0;
/// The unit of the world: 1 meter.
const METER: f32 = 18.0;

/// Where the player is: the place in units, and the angle in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stand {
    pub place: [f32; 3],
    pub turn: f32,
}

impl Stand {
    fn turn(&self) -> Quat {
        Quat::from_rotation_y(self.turn.to_radians())
    }

    fn out(&self, point: Vec3) -> Vec3 {
        self.turn() * point + Vec3::from(self.place)
    }

    fn into(self, point: Vec3) -> Vec3 {
        self.turn().inverse() * (point - Vec3::from(self.place))
    }
}

/// What the camera sees at a frame. Its look goes along the third axis of `turn`, its top is the second one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub eye: Vec3,
    pub turn: Quat,
    /// The angle from the top to the bottom of the screen, in degrees.
    pub field: f32,
    /// How far the point of the look is.
    pub distance: f32,
}

impl View {
    pub fn looking(eye: [f32; 3], target: [f32; 3], field: f32, bank: f32) -> View {
        let way = Vec3::from(target) - Vec3::from(eye);
        let distance = way.length();
        let front = way.try_normalize().unwrap_or(Vec3::Z);
        let side = Vec3::Y.cross(front).try_normalize().unwrap_or(Vec3::X);
        let turn = Quat::from_mat3(&Mat3::from_cols(side, front.cross(side), front)) * Quat::from_rotation_z(bank.to_radians());
        View { eye: eye.into(), turn, field, distance: if distance > 0.0 { distance } else { 1.0 } }
    }

    pub fn target(&self) -> Vec3 {
        self.eye + self.turn * Vec3::Z * self.distance
    }

    pub fn up(&self) -> Vec3 {
        self.turn * Vec3::Y
    }

    /// The view between this one and another one.
    fn toward(&self, other: &View, part: f32) -> View {
        let mix = |a: f32, b: f32| a + (b - a) * part;
        View { eye: self.eye.lerp(other.eye, part), turn: self.turn.slerp(other.turn, part), field: mix(self.field, other.field), distance: mix(self.distance, other.distance) }
    }
}

/// A value of a camera of the script.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part<T> {
    Is(T),
    /// The place counts from the player as they stand at a frame.
    Near(T, u32),
    /// The one of the camera when the script took it: its place in the list of these times.
    Was(usize),
    /// The one of the camera of the game.
    Game,
}

/// The start or the end of a movement.
#[derive(Clone, Copy, Debug, PartialEq)]
struct End {
    kind: i32,
    eye: Part<[f32; 3]>,
    look: Part<[f32; 3]>,
    field: Part<f32>,
    bank: Part<f32>,
    /// The camera of a shop: moved to the side so that the player and the clerk leave room for the lists. The two places.
    shop: Option<[[f32; 3]; 2]>,
}

impl End {
    const GAME: End = End { kind: 0, eye: Part::Game, look: Part::Game, field: Part::Game, bank: Part::Game, shop: None };

    fn was(taken: usize) -> End {
        End { kind: 0, eye: Part::Was(taken), look: Part::Was(taken), field: Part::Was(taken), bank: Part::Was(taken), shop: None }
    }
}

/// The curve of a movement.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Curve {
    Even,
    Smooth,
    Power(f32),
}

fn smooth(part: f32) -> f32 {
    0.5 - 0.5 * (std::f32::consts::PI * part.clamp(0.0, 1.0)).cos()
}

#[derive(Clone, Debug, PartialEq)]
enum Cut {
    Move {
        start: u32,
        from: End,
        to: End,
        frames: u32,
        /// The frames where the camera leaves the view that it had.
        blend: u32,
        curve: Curve,
        /// The end stays where it is for the player, from this frame.
        follows: Option<u32>,
    },
    /// The camera of the game comes back.
    Back { start: u32, frames: u32 },
}

impl Cut {
    fn start(&self) -> u32 {
        match self {
            Cut::Move { start, .. } | Cut::Back { start, .. } => *start,
        }
    }

    fn end(&self) -> u32 {
        match self {
            Cut::Move { start, frames, blend, .. } => start + frames.max(blend),
            Cut::Back { start, frames } => start + frames,
        }
    }
}

/// A shake of the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shake {
    pub start: u32,
    /// The frame where the shake stops.
    pub end: Option<u32>,
    /// The number of the shake: 0 to 5.
    pub kind: usize,
    pub scale: f32,
    /// The frames of the shake in one frame of the game.
    pub rate: f32,
    /// True when the shake plays one time.
    pub once: bool,
}

/// The camera of a scene through the time, with what the script has set for the next movement.
#[derive(Clone, Debug)]
pub struct Camera {
    cuts: Vec<Cut>,
    /// The frames where the script took the camera of the moment, with the number of movements asked for before.
    taken: Vec<(u32, usize)>,
    pub shakes: Vec<Shake>,
    from: End,
    to: End,
    frames: u32,
    blend: u32,
    curve: Curve,
}

impl Default for Camera {
    fn default() -> Self {
        Camera { cuts: Vec::new(), taken: Vec::new(), shakes: Vec::new(), from: End::GAME, to: End::GAME, frames: 0, blend: 0, curve: Curve::Smooth }
    }
}

/// The places and the cameras that a view needs, by the frame.
pub struct Around<'a> {
    pub player: &'a dyn Fn(f32) -> Stand,
    pub game: &'a dyn Fn(f32) -> View,
}

/// The views that the movements start from.
#[derive(Default)]
struct Known {
    /// The one before each movement.
    before: Vec<View>,
    /// The ones that the script took.
    taken: Vec<View>,
}

impl Camera {
    /// True when the script moves the camera.
    pub fn moves(&self) -> bool {
        !self.cuts.is_empty()
    }

    /// The camera of now is the start and the end of the next movement.
    pub fn reset(&mut self, clock: u32) {
        self.from = End::was(self.taken.len());
        self.taken.push((clock, self.cuts.len()));
        self.to = self.from;
        (self.frames, self.blend, self.curve) = (0, 0, Curve::Smooth);
    }

    pub fn set_frames(&mut self, blend: u32, frames: u32, curve: i32, power: f32) {
        (self.blend, self.frames) = (blend, frames);
        self.curve = match curve {
            0 => Curve::Even,
            // A power that is not given is a very large number.
            2 if power < 1.0e6 => Curve::Power(power),
            2 => Curve::Even,
            _ => Curve::Smooth,
        };
    }

    /// A camera from the values of a script: the kind, the eye, the point of the look, the angle and the turn around the look.
    fn read(&self, clock: u32, values: &[i32]) -> End {
        let at = |k: usize| values.get(k).map_or(0.0, |&v| f32::from_bits(v as u32));
        let kind = values.first().copied().unwrap_or(0);
        let taken = |first: f32| -> Option<&End> {
            if first < OF_THE_START {
                None
            } else if first < OF_THE_END {
                Some(&self.from)
            } else {
                Some(&self.to)
            }
        };
        let place = |k: usize| if kind == NEAR_PLAYER { Part::Near([at(k), at(k + 1), at(k + 2)], clock) } else { Part::Is([at(k), at(k + 1), at(k + 2)]) };
        End {
            kind: if kind == NEAR_PLAYER { 0 } else { kind },
            eye: taken(at(1)).map_or_else(|| place(1), |end| end.eye),
            look: taken(at(4)).map_or_else(|| place(4), |end| end.look),
            field: taken(at(7)).map_or(Part::Is(at(7)), |end| end.field),
            bank: taken(at(8)).map_or(Part::Is(at(8)), |end| end.bank),
            shop: None,
        }
    }

    pub fn set_start(&mut self, clock: u32, values: &[i32]) {
        self.from = self.read(clock, values);
    }

    pub fn set_end(&mut self, clock: u32, values: &[i32]) {
        self.to = self.read(clock, values);
    }

    /// The end becomes the start, and a new end is set: the camera of the game without values.
    pub fn slide(&mut self, clock: u32, values: Option<&[i32]>) {
        let to = values.map_or(End::GAME, |values| self.read(clock, values));
        self.from = self.to;
        self.to = to;
    }

    pub fn set_shop(&mut self, player: [f32; 3], clerk: [f32; 3]) {
        self.to = End { shop: Some([player, clerk]), ..self.from };
    }

    /// Starts the movement. Gives the frames that it takes.
    pub fn begin(&mut self, clock: u32) -> u32 {
        self.cuts.push(Cut::Move { start: clock, from: self.from, to: self.to, frames: self.frames, blend: self.blend, curve: self.curve, follows: None });
        self.frames
    }

    /// The camera keeps its place for the player, and follows them.
    pub fn follow_player(&mut self, clock: u32) {
        self.from = self.to;
        self.cuts.push(Cut::Move { start: clock, from: self.from, to: self.to, frames: 0, blend: 0, curve: Curve::Smooth, follows: Some(clock) });
    }

    pub fn back(&mut self, clock: u32, frames: u32) {
        self.cuts.push(Cut::Back { start: clock, frames });
    }

    /// The frame where the last movement is over.
    pub fn end(&self) -> u32 {
        self.cuts.last().map_or(0, Cut::end)
    }

    /// The frame where the movement that the script waits for is over.
    pub fn movement_end(&self) -> u32 {
        match self.cuts.last() {
            Some(Cut::Move { start, frames, .. }) => start + frames,
            _ => 0,
        }
    }

    pub fn stop_shakes(&mut self, clock: u32) {
        for shake in &mut self.shakes {
            shake.end = Some(shake.end.map_or(clock, |end| end.min(clock)));
        }
    }

    /// The camera at a frame, without the shakes. `None` when it is the one of the game.
    pub fn at(&self, frame: f32, around: &Around) -> Option<View> {
        let count = self.cuts.iter().take_while(|cut| cut.start() as f32 <= frame).count();
        match self.cuts[..count].last()? {
            Cut::Back { start, frames } if frame >= (start + frames) as f32 => return None,
            _ => {}
        }
        // The view before each movement: it can start from there.
        let mut known = Known::default();
        for k in 0..count {
            while let Some(&(clock, _)) = self.taken.get(known.taken.len()).filter(|taken| taken.1 <= k) {
                let view = self.seen(k, clock as f32, &known, around);
                known.taken.push(view);
            }
            let view = self.seen(k, self.cuts[k].start() as f32, &known, around);
            known.before.push(view);
        }
        Some(self.seen(count, frame, &known, around))
    }

    /// The view at a frame when only the first movements were asked for.
    fn seen(&self, count: usize, frame: f32, known: &Known, around: &Around) -> View {
        let Some(last) = count.checked_sub(1) else { return (around.game)(frame) };
        match &self.cuts[last] {
            Cut::Back { start, frames } => {
                let part = if *frames == 0 { 1.0 } else { (frame - *start as f32) / *frames as f32 };
                known.before[last].toward(&(around.game)(frame), smooth(part))
            }
            Cut::Move { start, from, to, frames, blend, curve, follows } => {
                let passed = frame - *start as f32;
                let part = if passed >= *frames as f32 { 1.0 } else { passed / *frames as f32 };
                let part = match curve {
                    Curve::Even => part,
                    Curve::Smooth => smooth(part),
                    Curve::Power(power) => part.max(0.0).powf(*power),
                };
                let first = self.view_of(from, frame, known, around);
                let mut second = self.view_of(to, frame, known, around);
                if let Some(clock) = follows {
                    let (then, now) = ((around.player)(*clock as f32), (around.player)(frame));
                    let (eye, look) = (now.out(then.into(second.eye)), now.out(then.into(second.target())));
                    second = View::looking(eye.into(), look.into(), second.field, 0.0);
                }
                let mut view = first.toward(&second, part);
                if from.kind == AROUND && to.kind == AROUND {
                    view.eye = first.target().lerp(second.target(), part) - view.turn * Vec3::Z * view.distance;
                }
                if passed < *blend as f32 {
                    view = known.before[last].toward(&view, smooth(passed / *blend as f32));
                }
                view
            }
        }
    }

    fn view_of(&self, end: &End, frame: f32, known: &Known, around: &Around) -> View {
        let was = |taken: usize| known.taken.get(taken).copied().unwrap_or_else(|| (around.game)(frame));
        let place = |part: &Part<[f32; 3]>, of: &dyn Fn(View) -> Vec3| match part {
            Part::Is(place) => Vec3::from(*place),
            Part::Near(place, clock) => (around.player)(*clock as f32).out(Vec3::from(*place)),
            Part::Was(taken) => of(was(*taken)),
            Part::Game => of((around.game)(frame)),
        };
        let number = |part: &Part<f32>, of: &dyn Fn(View) -> f32| match part {
            Part::Is(value) | Part::Near(value, _) => *value,
            Part::Was(taken) => of(was(*taken)),
            Part::Game => of((around.game)(frame)),
        };
        let (eye, look) = (place(&end.eye, &|view| view.eye), place(&end.look, &|view| view.target()));
        let view = View::looking(eye.into(), look.into(), number(&end.field, &|view| view.field), number(&end.bank, &bank_of));
        end.shop.map_or(view, |[player, clerk]| shop_view(view, player, clerk))
    }
}

/// The turn of a view around its look, in degrees.
fn bank_of(view: View) -> f32 {
    let level = View::looking(view.eye.into(), view.target().into(), view.field, 0.0);
    let up = level.turn.inverse() * view.up();
    (-up.x).atan2(up.y).to_degrees()
}

/// The camera of a shop: nearer, and moved to the side.
fn shop_view(view: View, player: [f32; 3], clerk: [f32; 3]) -> View {
    let raised = |place: [f32; 3]| Vec3::from(place) + Vec3::Y * (1.2 * METER);
    let (player, clerk) = (raised(player), raised(clerk));
    let level = |way: Vec3| way.x.atan2(way.z);
    let talk = clerk - player;
    let across = if talk.length() > 1e-3 { ((level(talk) - level(view.turn * Vec3::Z)).to_degrees() + 540.0).rem_euclid(360.0) - 180.0 } else { 0.0 }.abs();
    let seen = |point: Vec3| view.turn.inverse() * (point - view.eye);
    let (player, clerk) = (seen(player), seen(clerk));
    let (main, side) = if across > 20.0 && across < 160.0 {
        if player.x >= clerk.x { (player, 0.7) } else { (clerk, 0.74) }
    } else {
        (if player.z <= clerk.z { player } else { clerk }, 0.7)
    };
    let near = player.z.min(clerk.z) * 0.485;
    let half = (main.z - near) * (view.field / 2.0).to_radians().tan() * WIDE;
    View { eye: view.eye + view.turn * Vec3::new(main.x - half * side, 0.0, near), ..view }
}

#[cfg(test)]
mod test {
    use super::*;

    fn bits(values: [f32; 8]) -> Vec<i32> {
        std::iter::once(0).chain(values.iter().map(|v| v.to_bits() as i32)).collect()
    }

    fn near(a: Vec3, b: [f32; 3]) -> bool {
        (a - Vec3::from(b)).length() < 0.05
    }

    fn game(_: f32) -> View {
        View::looking([0.0, 100.0, 100.0], [0.0, 0.0, 0.0], 30.0, 0.0)
    }

    #[test]
    fn a_movement_starts_where_the_script_says() {
        let mut camera = Camera::default();
        camera.reset(0);
        camera.set_start(0, &bits([10.0, 0.0, 0.0, 10.0, 0.0, 50.0, 40.0, 0.0]));
        camera.set_end(0, &bits([30.0, 0.0, 0.0, 30.0, 0.0, 50.0, 20.0, 0.0]));
        camera.set_frames(0, 20, 0, 0.0);
        camera.begin(5);
        let around = Around { player: &|_| Stand::default(), game: &game };
        assert_eq!(camera.at(4.0, &around), None);
        assert!(near(camera.at(5.0, &around).unwrap().eye, [10.0, 0.0, 0.0]));
        let half = camera.at(15.0, &around).unwrap();
        assert!(near(half.eye, [20.0, 0.0, 0.0]) && (half.field - 30.0).abs() < 0.01);
        assert!(near(camera.at(90.0, &around).unwrap().eye, [30.0, 0.0, 0.0]));
        // The next movement starts from the end of this one, and goes to the camera of the game.
        camera.slide(100, None);
        camera.begin(100);
        assert!(near(camera.at(120.0, &around).unwrap().eye, [0.0, 100.0, 100.0]));
        camera.back(130, 10);
        assert!(camera.at(135.0, &around).is_some() && camera.at(140.0, &around).is_none());
    }

    #[test]
    fn a_camera_without_a_start_leaves_the_one_of_the_game() {
        let mut camera = Camera::default();
        camera.reset(0);
        camera.set_end(0, &bits([30.0, 0.0, 0.0, 30.0, 0.0, 50.0, 20.0, 15.0]));
        camera.set_frames(0, 10, 1, 0.0);
        camera.begin(0);
        let around = Around { player: &|_| Stand::default(), game: &game };
        assert!(near(camera.at(0.0, &around).unwrap().eye, [0.0, 100.0, 100.0]));
        assert!((bank_of(camera.at(10.0, &around).unwrap()) - 15.0).abs() < 0.1);
    }

    #[test]
    fn a_camera_follows_the_player() {
        let mut camera = Camera::default();
        camera.set_end(0, &bits([0.0, 10.0, 50.0, 0.0, 10.0, 0.0, 30.0, 0.0]));
        camera.begin(0);
        camera.follow_player(10);
        let player = |frame: f32| Stand { place: [frame, 0.0, 0.0], turn: 0.0 };
        let around = Around { player: &player, game: &game };
        assert!(near(camera.at(30.0, &around).unwrap().eye, [20.0, 10.0, 50.0]));
    }
}
