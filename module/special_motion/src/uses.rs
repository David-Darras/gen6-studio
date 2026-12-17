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

//! The scripts that start a special motion: the file that they load, where they are, and the characters and motions that they play.
//!
//! Generated from the data of the game by `tools/gen_special_motion_uses.py`. Do not edit by hand.

/// A place where a script loads the special motions of a file.
#[derive(Clone, Copy, Debug)]
pub struct Use {
    /// The file of the special motions.
    pub file: usize,
    /// The map of the script, or `None` for a shared script.
    pub map: Option<usize>,
    /// What the script is (a shared script, or the script that runs when the player enters the map).
    pub place: &'static str,
    /// The numbers of the scripts.
    pub scripts: &'static [u16],
    /// The characters (their number on the map, 255 for the player) and the motion that each one plays.
    pub plays: &'static [(i32, i32)],
}

pub const USES: &[Use] = &[
    Use { file: 0, map: Some(212), place: "", scripts: &[1], plays: &[(2, 0), (2, 1), (3, 0), (3, 1), (3, 2)] },
    Use { file: 1, map: Some(517), place: "", scripts: &[2], plays: &[(253, 0), (254, 0)] },
    Use { file: 6, map: None, place: "Shared script of Mossdeep City", scripts: &[9723], plays: &[(12, 0), (12, 1), (12, 2)] },
    Use { file: 17, map: Some(110), place: "", scripts: &[2], plays: &[(0, 1), (3, 0)] },
    Use { file: 22, map: Some(111), place: "", scripts: &[2], plays: &[(0, 1), (2, 0)] },
    Use { file: 27, map: None, place: "Ladders", scripts: &[10501, 10502, 10503, 10504, 10505, 10506], plays: &[(255, 0)] },
    Use { file: 28, map: None, place: "Ladders", scripts: &[10501, 10502, 10503, 10504, 10505, 10506], plays: &[(255, 0)] },
    Use { file: 29, map: None, place: "Ladders", scripts: &[10501, 10502, 10503, 10504, 10505, 10506], plays: &[(255, 0)] },
    Use { file: 30, map: None, place: "Ladders", scripts: &[10501, 10502, 10503, 10504, 10505, 10506], plays: &[(255, 0)] },
    Use { file: 31, map: Some(23), place: "", scripts: &[1], plays: &[(5, 0)] },
    Use { file: 31, map: Some(23), place: "", scripts: &[11, 12, 13], plays: &[(5, 0)] },
    Use { file: 33, map: Some(57), place: "", scripts: &[2], plays: &[(0, 0), (0, 1)] },
];
