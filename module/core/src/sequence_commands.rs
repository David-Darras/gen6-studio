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

//! The types of steps of the sequences of the game (the cutscenes: the title screen, the introduction, the evolution, the hatching, the
//! trades...): the size of each one, and the name and the values of the ones that the studio knows.

/// The size in bytes of the values of each type of step, by its number.
pub const SIZES: [usize; 154] = [
    0, 28, 24, 16, 16, 16, 12, 12, 12, 12, 12, 12, 4, 12, 12, 4, 20, 0, 20, 0, 20, 28, 28, 24, 12, 12, 4, 12, 12, 0, 8, 12, 32, 12, 20, 12,
    28, 28, 32, 48, 20, 20, 36, 0, 0, 16, 12, 0, 8, 8, 8, 12, 12, 4, 12, 4, 20, 0, 24, 8, 8, 4, 8, 12, 12, 4, 12, 4, 20, 32, 0, 20, 12, 12,
    4, 28, 12, 4, 24, 4, 0, 12, 24, 24, 0, 12, 68, 80, 0, 20, 20, 20, 20, 16, 12, 8, 12, 12, 12, 20, 0, 8, 4, 8, 4, 0, 0, 0, 4, 16, 24, 24,
    16, 20, 8, 8, 8, 24, 8, 8, 8, 8, 4, 8, 24, 24, 4, 12, 12, 20, 20, 16, 12, 16, 0, 8, 16, 24, 4, 48, 24, 4, 16, 8, 16, 0, 28, 0, 8, 0, 0,
    0, 0, 4,
];

/// How a value shows on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Int,
    Bool,
    Float,
    Vec3,
    /// A number of a list: the number and its name.
    Choice(&'static [(i32, &'static str)]),
    /// A value that the page shows and does not change.
    Locked(&'static str),
    /// A name of this number of bytes.
    Text(usize),
}

impl Kind {
    /// The number of bytes of the value.
    pub fn size(self) -> usize {
        match self {
            Kind::Vec3 => 12,
            Kind::Text(size) => size,
            _ => 4,
        }
    }
}

/// One type of step.
pub struct Command {
    pub number: u16,
    pub name: &'static str,
    /// What the step does in the game, in a sentence for the user.
    pub about: &'static str,
    /// The values, one after the other from the first byte.
    pub values: &'static [(&'static str, Kind)],
}

const fn step(number: u16, name: &'static str, about: &'static str, values: &'static [(&'static str, Kind)]) -> Command {
    Command { number, name, about, values }
}

const COLORS: &[(i32, &str)] = &[(0, "White"), (1, "Black")];
const SCREENS: &[(i32, &str)] = &[(0, "Both screens"), (1, "Top screen"), (2, "Bottom screen")];
const MOTION_SETS: &[(i32, &str)] = &[(0, "Battle"), (1, "Pokémon-Amie"), (2, "Menus"), (3, "File of the sequence")];
const MOTIONS: &[(i32, &str)] = &[
    (0, "Waiting"),
    (1, "Contact attack"),
    (2, "Distance attack"),
    (3, "Showing off"),
    (4, "Hit"),
    (5, "Landing"),
    (6, "Fainting"),
    (7, "Waiting in Pokémon-Amie"),
    (8, "Happy"),
];
const GENDERS: &[(i32, &str)] = &[(0, "Male"), (1, "Female"), (2, "No gender")];
const KEYS: &[(i32, &str)] = &[(1, "A button"), (2, "B button"), (3, "A, B or the touch screen")];
const WINDOWS: &[(i32, &str)] = &[(0, "Talking window"), (1, "Black screen")];
const FADES: &[(i32, &str)] = &[(0, "At once"), (10, "10 frames"), (30, "30 frames"), (60, "60 frames"), (90, "90 frames")];
const PLACE: &[(&str, Kind)] = &[("Position", Vec3)];
const OFFSET: &[(&str, Kind)] = &[("Offset", Vec3)];
const GIVEN: &[(&str, Kind)] = &[("Given place", Int)];
const TURN: &[(&str, Kind)] = &[("Degrees", Vec3)];
const SIZE: &[(&str, Kind)] = &[("Size", Vec3)];
const VISIBLE: &[(&str, Kind)] = &[("Visible", Bool)];
const ANIMATION: &[(&str, Kind)] = &[("File", Int), ("Load before", Bool), ("Repeat", Bool)];
const FOLLOW: &[(&str, Kind)] = &[("Followed object", Int), ("Bone", Text(16))];
const CHANGE: &[(&str, Kind)] = &[("Start value", Int), ("End value", Int)];
const COLOR_CHANGE: &[(&str, Kind)] = &[
    ("Start red", Int),
    ("Start green", Int),
    ("Start blue", Int),
    ("Start strength", Int),
    ("End red", Int),
    ("End green", Int),
    ("End blue", Int),
    ("End strength", Int),
];

use Kind::{Bool, Choice, Float, Int, Locked, Text, Vec3};

/// The types of steps that have names. The other ones show their bytes as numbers.
pub const COMMANDS: &[Command] = &[
    step(1, "Model: show", "Shows a 3D model. When its first and last frames are the same, it stays until the end of the cutscene.", &[("File", Int), ("Load before", Bool), ("Draw group", Int), ("Outline", Bool), ("Stays", Bool), ("Map value A", Int), ("Map value B", Int)]),
    step(2, "Model: show a character", "Shows the 3D model of a character of the maps, which the animations of the cutscene move.", &[("Character", Int), ("Load before", Bool), ("Draw group", Int), ("Stays", Bool), ("Map value A", Int), ("Map value B", Int)]),
    step(3, "Poké Ball: show", "Shows the 3D model of a Poké Ball from the archive of the balls.", &[("File", Int), ("Load before", Bool), ("Draw group", Int), ("Stays", Bool)]),
    step(4, "Poké Ball: show of a Pokémon", "Shows the Poké Ball of a Pokémon that the game gives to the cutscene.", &[("Given Pokémon", Int), ("Load before", Bool), ("Draw group", Int), ("Stays", Bool)]),
    step(5, "Model: change texture", "Puts another texture on a material of the model.", &[("File", Int), ("Material", Int), ("Texture unit", Int), ("Load before", Bool)]),
    step(6, "Model: color animation", "Plays an animation of the colors of the materials. The file says what it moves.", ANIMATION),
    step(7, "Model: material animation", "Plays an animation of the materials: textures that slide or change. The file says what it moves.", ANIMATION),
    step(8, "Model: joint animation", "Plays an animation of the bones of the model. The file says what it moves.", ANIMATION),
    step(9, "Model: shader animation", "Plays an animation of the colors of the shader. The file says what it moves.", ANIMATION),
    step(10, "Model: place", "Moves the model in a straight line to a place. It arrives at the last frame.", PLACE),
    step(11, "Model: move", "Moves the model by an offset from its place of now.", OFFSET),
    step(12, "Model: go to a given place", "Moves the model to a place that the game gives to the cutscene.", GIVEN),
    step(13, "Model: turn", "Turns the model by these angles, added to its angles of now.", TURN),
    step(14, "Model: size", "Changes the size of the model, little by little until the last frame.", SIZE),
    step(15, "Model: visible", "Shows or hides the model.", VISIBLE),
    step(16, "Model: follow", "Keeps the model on a bone of the object of another group.", FOLLOW),
    step(17, "Model: character shading", "Gives the model the shading of the characters.", &[]),
    step(18, "Model: visible for a move model", "Shows or hides the parts of the hero of the maps: 1 shows, 0 hides.", &[("Mega Bracelet", Int), ("Shoes", Int), ("Goggles", Int), ("Snorkel", Int), ("Bare feet", Int)]),
    step(20, "Pokémon: show a given one", "Shows a Pokémon that the game gives to the cutscene: the one that evolves, that is traded, that hatches...", &[("Given Pokémon", Int), ("Load before", Bool), ("Motions", Choice(MOTION_SETS)), ("Draw group", Int), ("Shader", Bool)]),
    step(21, "Pokémon: show", "Shows a Pokémon of this species.", &[("Species", Int), ("Form", Int), ("Gender", Choice(GENDERS)), ("Load before", Bool), ("Motions", Choice(MOTION_SETS)), ("Draw group", Int), ("Shader", Bool)]),
    step(22, "Pokémon: show with a motion file", "Shows a Pokémon of this species, with its motions in a file of the cutscene.", &[("Species", Int), ("Form", Int), ("Gender", Choice(GENDERS)), ("Load before", Bool), ("Motion file", Int), ("Draw group", Int), ("Shader", Bool)]),
    step(23, "Pokémon: show (with motion file)", "Shows a Pokémon of this species, with its motions in a file of the cutscene.", &[("Species", Int), ("Form", Int), ("Gender", Choice(GENDERS)), ("Motions", Choice(MOTION_SETS)), ("Motion file", Int), ("Draw group", Int)]),
    step(24, "Pokémon: place", "Moves the Pokémon in a straight line to a place. It arrives at the last frame.", PLACE),
    step(25, "Pokémon: move", "Moves the Pokémon by an offset from its place of now.", OFFSET),
    step(26, "Pokémon: go to a given place", "Moves the Pokémon to a place that the game gives to the cutscene.", GIVEN),
    step(27, "Pokémon: turn", "Turns the Pokémon by these angles, added to its angles of now.", TURN),
    step(28, "Pokémon: size", "Changes the size of the Pokémon, little by little until the last frame.", SIZE),
    step(29, "Pokémon: stand at its height", "Gives the Pokémon the usual size of its model.", &[]),
    step(30, "Pokémon: visible", "Shows or hides the Pokémon.", &[("Visible", Bool), ("Remove from the scene", Bool)]),
    step(31, "Pokémon: color", "Mixes a color in the Pokémon.", &[("Red", Int), ("Green", Int), ("Blue", Int)]),
    step(32, "Pokémon: color change", "Covers the Pokémon with a color, from a start color to an end color. The strength goes from 0 to 255.", COLOR_CHANGE),
    step(33, "Pokémon: motion", "Starts a motion of the Pokémon.", &[("Motion", Choice(MOTIONS)), ("Repeat", Bool), ("Fixed", Bool)]),
    step(34, "Pokémon: motion from files", "Starts a motion of the file that came with the Pokémon, with up to three animation files.", &[("Motion", Int), ("File 1", Int), ("File 2", Int), ("File 3", Int), ("Repeat", Bool)]),
    step(35, "Pokémon: joint animation", "Not used by the game.", &[("Value 1", Int), ("Value 2", Int), ("Value 3", Int)]),
    step(36, "Pokémon: follow", "Keeps the Pokémon on a bone of the object of another group.", &[("Followed object", Int), ("Bone", Text(16)), ("Follow the height", Bool), ("Follow the turn", Bool)]),
    step(37, "Pokémon: frame", "Shows the Pokémon in a rectangle of the top screen, with its own camera: the Pokémon fills the rectangle.", &[("Width", Int), ("Height", Int), ("Center X", Int), ("Center Y", Int), ("3D depth range", Float), ("3D depth level", Float), ("3D distance", Float)]),
    step(38, "Pokémon: frame by size", "Shows the Pokémon in a rectangle that depends on its size class.", &[("Width, small", Int), ("Height, small", Int), ("Width, medium", Int), ("Height, medium", Int), ("Width, large", Int), ("Height, large", Int), ("Center X", Int), ("Center Y", Int)]),
    step(39, "Pokémon: frame and place by size", "Shows the Pokémon in a rectangle and at a place that depend on its size class.", &[("Width, small", Int), ("Height, small", Int), ("Center X, small", Int), ("Center Y, small", Int), ("Width, medium", Int), ("Height, medium", Int), ("Center X, medium", Int), ("Center Y, medium", Int), ("Width, large", Int), ("Height, large", Int), ("Center X, large", Int), ("Center Y, large", Int)]),
    step(40, "Pokémon: frame follows", "Keeps the rectangle of the Pokémon on a bone of a model.", FOLLOW),
    step(41, "Pokémon: frame turns with", "Turns the Pokémon of the rectangle with a bone of a model.", FOLLOW),
    step(42, "Pokémon: follow an animation", "Keeps the Pokémon on a bone of an animation file.", &[("File", Int), ("Bone", Text(16)), ("Repeat", Bool), ("Follow the place", Bool), ("Follow the turn", Bool), ("Follow the size", Bool)]),
    step(43, "Pokémon: stop the motion", "Stops the motion of the Pokémon at its frame of now.", &[]),
    step(44, "Pokémon: attack motion", "Starts the attack motion of the Pokémon.", &[]),
    step(45, "Pokémon: frame size change", "Changes the size of the rectangle of the Pokémon.", &[("Width", Int), ("Height", Int), ("Center X", Int), ("Center Y", Int)]),
    step(46, "Pokémon: light direction", "The direction of the light on the Pokémon.", &[("Direction", Vec3)]),
    step(48, "Character: show the player", "Shows the player with the model of the maps and the clothes of now.", &[("Load before", Bool), ("Draw group", Int)]),
    step(49, "Character: motion", "Starts a motion of the model of the maps.", &[("File", Int), ("Motion", Int)]),
    step(50, "Character: face motion", "Starts a motion of the face of the model of the maps.", &[("File", Int), ("Motion", Int)]),
    step(51, "Character: place", "Moves the character in a straight line to a place. It arrives at the last frame.", PLACE),
    step(52, "Character: move", "Moves the character by an offset from its place of now.", OFFSET),
    step(53, "Character: go to a given place", "Moves the character to a place that the game gives to the cutscene.", GIVEN),
    step(54, "Character: turn", "Turns the character by these angles, added to its angles of now.", TURN),
    step(55, "Character: visible", "Shows or hides the character.", VISIBLE),
    step(56, "Character: follow", "Keeps the character on a bone of the object of another group.", FOLLOW),
    step(58, "Trainer: show", "Shows a Trainer with the model of the battles.", &[("Load before", Bool), ("Trainer model", Int), ("Draw group", Int), ("Mega Ring", Bool), ("Map value A", Int), ("Map value B", Int)]),
    step(59, "Trainer: show the player", "Shows the player with the model of the battles and the clothes of now.", &[("Load before", Bool), ("Draw group", Int)]),
    step(60, "Trainer: show the rival", "Shows the rival with the model of the battles.", &[("Draw group", Int), ("Mega Ring", Bool)]),
    step(61, "Trainer: motion", "Starts a motion of the cutscene motions of the Trainer.", &[("Motion", Int)]),
    step(62, "Trainer: face motion", "Starts a motion of a part of the face of the Trainer: the eyes or the mouth.", &[("Part", Int), ("Motion", Int)]),
    step(63, "Trainer: place", "Moves the Trainer in a straight line to a place. It arrives at the last frame.", PLACE),
    step(64, "Trainer: move", "Moves the Trainer by an offset from the place of now.", OFFSET),
    step(65, "Trainer: go to a given place", "Moves the Trainer to a place that the game gives to the cutscene.", GIVEN),
    step(66, "Trainer: turn", "Turns the Trainer by these angles, added to the angles of now.", TURN),
    step(67, "Trainer: visible", "Shows or hides the Trainer.", VISIBLE),
    step(68, "Trainer: follow", "Keeps the Trainer on a bone of the object of another group.", FOLLOW),
    step(69, "Trainer: light color", "Changes the color of the light around the Trainer.", COLOR_CHANGE),
    step(71, "Particles: start", "Starts a particle effect. On the screen, it is in front of everything, with its own camera.", &[("File", Int), ("On the screen", Bool), ("Load before", Bool), ("Draw group", Int), ("Stays", Bool)]),
    step(72, "Particles: place", "Moves the particles in a straight line to a place. They arrive at the last frame.", PLACE),
    step(73, "Particles: move", "Moves the particles by an offset from their place of now.", OFFSET),
    step(74, "Particles: go to a given place", "Moves the particles to a place that the game gives to the cutscene.", GIVEN),
    step(75, "Particles: turn", "Turns the particles from the start angles to the end angles.", &[("Start degrees", Vec3), ("End degrees", Vec3)]),
    step(76, "Particles: size", "Changes the size of the particles, little by little until the last frame.", SIZE),
    step(77, "Particles: visible", "Shows or hides the particles.", VISIBLE),
    step(78, "Particles: follow", "Keeps the particles on a bone of the object of another group.", &[("Followed object", Int), ("Bone", Text(16)), ("Follow the turn", Bool)]),
    step(79, "Particles: stop", "The effect makes no more new particles.", &[("Speed", Float)]),
    step(81, "Camera: animation", "Takes the camera of a file: it moves, or it stays at its place.", ANIMATION),
    step(82, "Camera: place", "Moves the camera and the point that it looks at.", &[("Position", Vec3), ("Look at", Vec3)]),
    step(83, "Camera: move", "Moves the camera and the point that it looks at by an offset.", &[("Offset", Vec3), ("Look at offset", Vec3)]),
    step(85, "Light: make", "Changes the lights of the scene.", &[("Light file", Int), ("Scene file", Int), ("Load before", Bool)]),
    step(86, "Light: animation", "Plays an animation of a light.", &[("Light", Text(32)), ("Animation", Text(32)), ("Repeat", Bool)]),
    step(87, "Light: color", "Changes the colors of a light.", &[("Light", Text(32)), ("Ambient color", Vec3), ("Diffuse color", Vec3), ("Shine color 1", Vec3), ("Shine color 2", Vec3)]),
    step(89, "Logo and menus: show", "Shows a 2D layout on the top screen.", &[("File", Int), ("Layout", Int), ("Part", Int), ("Animations", Int), ("In front of the 3D", Bool)]),
    step(90, "Logo and menus: place", "Moves a pane of the layout to a place.", &[("Layout", Int), ("Pane", Int), ("Position", Vec3)]),
    step(91, "Logo and menus: move", "Moves a pane of the layout by an offset.", &[("Layout", Int), ("Pane", Int), ("Offset", Vec3)]),
    step(92, "Logo and menus: size", "Changes the size of a pane of the layout.", &[("Layout", Int), ("Pane", Int), ("Size", Vec3)]),
    step(93, "Logo and menus: opacity", "Changes the opacity of a pane, from 0 (nothing) to 255.", &[("Layout", Int), ("Pane", Int), ("Start value", Int), ("End value", Int)]),
    step(94, "Logo and menus: visible", "Shows or hides a pane of the layout.", &[("Layout", Int), ("Pane", Int), ("Visible", Bool)]),
    step(95, "Logo and menus: animation", "Starts an animation of the layout. More than one can play.", &[("Layout", Int), ("Animation", Int)]),
    step(96, "Logo and menus: follow", "Keeps a pane of the layout on an object of the scene.", &[("Layout", Int), ("Pane", Int), ("Followed object", Int)]),
    step(97, "Logo and menus: text", "Writes a line of the texts of the cutscene in a pane.", &[("Layout", Int), ("Pane", Int), ("Line", Int)]),
    step(98, "Logo and menus: given text", "Writes a text that the game gives to the cutscene in a pane.", &[("Layout", Int), ("Pane", Int), ("Given text", Int)]),
    step(99, "Logo and menus: Trainer picture", "Puts the picture of a Trainer on a pane.", &[("Layout", Int), ("Pane", Int), ("Type", Int), ("Trainer", Int), ("Load before", Bool)]),
    step(101, "Screen: fade out", "Covers the screen with a color, little by little.", &[("Color", Choice(COLORS)), ("Screens", Choice(SCREENS))]),
    step(102, "Screen: fade in", "Shows the screen again, little by little, from its color of now.", &[("Screens", Choice(SCREENS))]),
    step(103, "Screen: fade in from a color", "Shows the screen, little by little, from a color.", &[("Color", Choice(COLORS)), ("Screens", Choice(SCREENS))]),
    step(104, "Wait: button", "The cutscene waits until the player presses a button.", &[("Buttons", Choice(KEYS))]),
    step(105, "Wait: pause", "The cutscene waits until the game starts it again.", &[]),
    step(106, "Wait: end of the fade", "The cutscene waits at its start until the fade of the screen is over.", &[]),
    step(108, "Music: play", "Starts a music.", &[("Music", Int)]),
    step(109, "Music: change", "Starts a music in place of the one of now.", &[("Music", Int), ("Keep the old music", Int), ("Fade out", Choice(FADES)), ("Fade in", Choice(FADES))]),
    step(110, "Music: play over", "Starts a music, and the old one comes back at the last frame.", &[("Music", Int), ("Fade out", Int), ("Fade in", Int), ("End", Int), ("End fade out", Int), ("End fade in", Int)]),
    step(111, "Music: play over, loaded before", "Starts a music that was loaded before the cutscene, and the old one comes back at the last frame.", &[("Music", Int), ("Fade out", Int), ("Fade in", Int), ("End", Int), ("End fade out", Int), ("End fade in", Int)]),
    step(112, "Music: start", "Starts a music that was loaded before the cutscene, and stops it at the last frame.", &[("Music", Locked("The game waits for this music before it takes a button. Change the sound of this music on the Music page.")), ("Fade in", Int), ("Fade out", Int), ("Does not stop", Bool)]),
    step(113, "Music: start after another", "Stops the music of now and starts another one, loaded before the cutscene.", &[("Music", Int), ("Old music fade out", Int), ("Fade in", Int), ("Fade out", Int), ("Does not stop", Bool)]),
    step(114, "Music: volume", "Changes the volume of the music.", &[("Start volume", Float), ("End volume", Float)]),
    step(115, "Music: jingle", "Plays a jingle. The cutscene can wait for its end.", &[("Jingle", Int), ("Wait for its end", Bool)]),
    step(116, "Sound effect", "Plays a sound effect.", &[("Sound", Int), ("Stop with the sequence", Bool)]),
    step(117, "Sound effect: with settings", "Plays a sound effect with its volume, its height and its speed.", &[("Sound", Int), ("Sound player", Int), ("Volume", Int), ("Pitch", Int), ("Tempo", Int), ("Stop with the sequence", Bool)]),
    step(118, "Sound effect: volume", "Changes the volume of the sound of the group.", CHANGE),
    step(119, "Sound effect: side", "Moves the sound of the group between the left and the right speaker.", CHANGE),
    step(120, "Sound effect: pitch", "Changes the height of the sound of the group.", CHANGE),
    step(121, "Sound effect: tempo", "Changes the speed of the sound of the group.", CHANGE),
    step(122, "Sound effect: cry of a given Pokémon", "Plays the cry of a Pokémon that the game gives to the cutscene.", &[("Given Pokémon", Int)]),
    step(123, "Sound effect: cry", "Plays the cry of a species.", &[("Species", Int), ("Form", Int)]),
    step(124, "3D sound: settings", "How the 3D sounds get weaker far from the camera.", &[("Priority", Int), ("Full volume distance", Float), ("Weaker each distance", Float), ("Side", Float), ("Value 4", Float), ("Value 5", Float)]),
    step(125, "3D sound: play", "Plays a sound effect at a place of the scene.", &[("Sound", Int), ("Sound player", Int), ("Volume", Int), ("Side", Int), ("Pitch", Int), ("Tempo", Int)]),
    step(126, "3D sound: stop", "Stops the 3D sound of the group.", &[("Fade out", Int)]),
    step(127, "3D sound: place", "Moves the sound to a place.", PLACE),
    step(128, "3D sound: move", "Moves the sound by an offset from its place of now.", OFFSET),
    step(129, "3D sound: place near a Pokémon", "Puts the sound near a Pokémon.", &[("Pokémon", Int), ("Bone", Int), ("Offset", Vec3)]),
    step(130, "3D sound: follow a Pokémon", "Keeps the sound near a Pokémon.", &[("Pokémon", Int), ("Bone", Int), ("Offset", Vec3)]),
    step(131, "3D sound: follow", "Keeps the sound near the object of another group.", &[("Followed object", Int), ("Offset", Vec3)]),
    step(132, "3D sound: cry of a given Pokémon", "Plays the cry of a Pokémon that the game gives to the cutscene, at a place of the scene.", &[("Given Pokémon", Int), ("Volume", Int), ("Pitch", Int)]),
    step(133, "3D sound: cry", "Plays the cry of a species at a place of the scene.", &[("Species", Int), ("Form", Int), ("Volume", Int), ("Pitch", Int)]),
    step(135, "3D: depth", "The strength of the stereo 3D of the console.", &[("Depth level", Float), ("Depth range", Float)]),
    step(136, "3D: depth change", "Changes the strength of the stereo 3D of the console.", &[("Start depth level", Float), ("Start depth range", Float), ("End depth level", Float), ("End depth range", Float)]),
    step(137, "Picture: blur by distance", "Blurs what is far from a distance of the camera.", &[("Start strength", Float), ("Start angle", Float), ("Start distance", Float), ("End strength", Float), ("End angle", Float), ("End distance", Float)]),
    step(138, "Picture: blur by distance from a file", "Blurs what is far from a distance, with the values of a camera file.", &[("Camera file", Int)]),
    step(139, "Picture: glow", "The bright parts of the picture glow.", &[("Start color weights", Vec3), ("Start limit", Float), ("Start spread", Float), ("Start strength", Float), ("End color weights", Vec3), ("End limit", Float), ("End spread", Float), ("End strength", Float)]),
    step(140, "Picture: outline color", "Changes the color of the outlines of the models.", &[("Start color", Vec3), ("End color", Vec3)]),
    step(141, "Picture: distortion", "The model of the group bends the picture behind it.", &[("Texture", Int)]),
    step(142, "Picture: motion blur", "Mixes the picture of now with the ones before.", &[("Mix", Float), ("Animation", Int), ("Shown", Bool), ("Start value", Float)]),
    step(143, "Picture: blur", "Starts or stops the blur of the whole picture.", &[("Type", Int), ("Stop at the end", Bool)]),
    step(144, "Picture: blur color", "The color of the blur of the whole picture.", &[("Type", Int), ("Color", Vec3)]),
    step(146, "Sky: show", "Shows the sky of the maps, with its hour. -1 is the hour of the game.", &[("Time of day", Int), ("Sky", Int), ("Weather", Int), ("Turn", Float), ("Position", Vec3)]),
    step(148, "Text: say", "Shows a line of the texts of the cutscene, and waits for a button.", &[("Line", Int), ("Window", Choice(WINDOWS))]),
    step(149, "Text: exhibit window", "Shows the window of the exhibits.", &[]),
    step(150, "Wait: keep every frame", "The cutscene skips no frame when the console is late.", &[]),
    step(152, "Nothing", "This step does nothing.", &[]),
];

/// The help of a value of a step, by its name, when the name does not say all.
pub fn value_note(name: &str) -> Option<&'static str> {
    Some(match name {
        "File" | "Motion file" | "Light file" | "Scene file" | "Camera file" | "File 1" | "File 2" | "File 3" => "The number of the file in the archive of the files of the cutscenes.",
        "Load before" => "On: the file is read before the cutscene starts. Off: it is read when the step starts, and the cutscene can wait for it.",
        "Draw group" => "When the object is drawn: a group is drawn over the ones before it. -1 is the usual group.",
        "Outline" => "Draws a dark line around the model.",
        "Stays" => "The object stays until the end of the cutscene, even when the step ends.",
        "Map value A" | "Map value B" => "How the model shows on the map of the outlines, for its shader.",
        "Repeat" => "Starts again at the end.",
        "Position" => "A place in the scene: X to the side, Y up, Z to the front.",
        "Offset" => "A move from the place of now: X to the side, Y up, Z to the front.",
        "Look at" | "Look at offset" => "The point that the camera looks at.",
        "Degrees" | "Start degrees" | "End degrees" => "The angles around X, Y and Z.",
        "Size" => "1 is the size of the file.",
        "Given place" => "The number of the place in the list that the game gives.",
        "Given Pokémon" => "The number of the Pokémon in the list that the game gives. For a trade: 0 the one that goes, 1 the one that comes. For an evolution: 0 before, 1 after.",
        "Given text" => "The number of the text in the list that the game gives.",
        "Followed object" => "The number of the object that has the model: the \"Object\" of its steps.",
        "Bone" => "The name of the bone in the followed model.",
        "Trainer model" => "The number of the model in the list of the battle Trainers.",
        "Mega Ring" => "The Trainer wears the Mega Ring.",
        "Fixed" => "The motion keeps the Pokémon at its place.",
        "Shader" => "Loads the full shading of the Pokémon.",
        "Remove from the scene" => "The hidden Pokémon is not computed at all.",
        "Light" => "The name of the light in the light file.",
        "Animation" => "Which animation of the file plays.",
        "Animations" => "The number of animations of the layout that the step prepares.",
        "Layout" => "The number of the layout. The other steps of the layout use the same number.",
        "Pane" => "The number of the pane in the layout.",
        "Part" => "Which layout of the file is shown.",
        "In front of the 3D" => "On: the layout is over the 3D scene. Off: it is behind.",
        "Line" => "The number of the line in the texts of the cutscene.",
        "Sound player" => "The sound player of the game that plays the sound. -1 is the usual one.",
        "Volume" => "127 is the volume of the sound.",
        "Pitch" => "0 is the height of the sound. Up to 127: two times higher. Down to -127: lower.",
        "Tempo" => "127 is the speed of the sound. A lower value is slower: 64 is half the speed.",
        "Stop with the sequence" => "The sound stops when the cutscene ends.",
        "On the screen" => "On: the effect is drawn on the screen, with its own camera. Off: it is in the scene.",
        "Center X" | "Center Y" => "The center of the rectangle, in pixels from the center of the top screen.",
        "3D depth range" | "3D depth level" | "3D distance" | "Depth level" | "Depth range" => "Only for the stereo 3D of the console: a flat picture does not change.",
        "Texture" => "The number of the texture of the model that says how the picture bends.",
        "Sky" => "The number of the settings of the sky. -1 are the ones of the map.",
        "Time of day" => "-1 is the time of the console.",
        "Fade in" | "Fade out" | "End fade in" | "End fade out" | "Old music fade out" => "The length of the fade, in frames.",
        "Does not stop" => "The music goes on after the step.",
        "Wait for its end" => "The cutscene stops until the jingle is over.",
        _ => return None,
    })
}

pub const MODEL_SHOW: u16 = 1;
pub const POKEMON_SHOW: u16 = 21;
pub const POKEMON_SHOW_VIDEO: u16 = 23;
pub const POKEMON_PLACE: u16 = 24;
pub const POKEMON_SIZE: u16 = 28;
pub const POKEMON_MOTION: u16 = 33;
pub const POKEMON_MOTION_FILES: u16 = 34;
pub const LAYOUT_SHOW: u16 = 89;

pub fn command(number: u16) -> Option<&'static Command> {
    COMMANDS.iter().find(|command| command.number == number)
}

/// The languages of the conditions of a step, after "always".
pub const CONDITIONS: [(u16, &str); 8] =
    [(0, "Always"), (4, "Japanese"), (5, "English"), (6, "French"), (7, "Italian"), (8, "German"), (9, "Spanish"), (10, "Korean")];

/// When a step of a cutscene plays. The game gives a meaning to the conditions 1 to 3 for each cutscene.
pub const CUTSCENE_CONDITIONS: &[(i32, &str)] = &[
    (0, "Always"),
    (1, "By day (evolution: it can be stopped)"),
    (2, "In the evening (evolution: after a battle)"),
    (3, "At night (evolution: not after a battle)"),
    (4, "Japanese"),
    (5, "English"),
    (6, "French"),
    (7, "Italian"),
    (8, "German"),
    (9, "Spanish"),
    (10, "Korean"),
    (11, "The player is a boy"),
    (12, "The player is a girl"),
];

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_values_fit_in_their_step() {
        for command in COMMANDS {
            let used: usize = command.values.iter().map(|(_, kind)| kind.size()).sum();
            assert!(used <= SIZES[command.number as usize], "{}: {used} bytes", command.name);
            assert!(!command.about.is_empty());
        }
        // In the order of the numbers, each one once.
        assert!(COMMANDS.windows(2).all(|pair| pair[0].number < pair[1].number));
    }
}
