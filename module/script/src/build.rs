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

//! Adds a function to a compiled script and gives it a script number: the number then runs the new function (in place of the
//! one that it had). The new function is a list of calls of the game, with waits.

use crate::amx::{Amx, Entry};
use crate::assembly::{decode, opcode, target_of, Instruction};
use crate::natives;

/// One thing that the new function does.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// A call of a function of the game, by its name in the words of the plugin.
    Call(&'static str, Vec<i32>),
    /// A call that is asked again at each frame until its result is not zero.
    Until(&'static str, Vec<i32>),
    /// A wait of a number of frames.
    Wait(u32),
    /// The answer of the last question chooses what is done.
    Answers(Vec<(i32, Vec<Op>)>),
    /// The game handles the defeat when the last battle was lost.
    IfLost,
}

/// The value of a `halt` that only waits.
const SLEEP: i32 = 12;

/// The numbers of the instructions that the new function uses.
mod code {
    pub const LOAD_S_PRI: i32 = 3;
    pub const STACK: i32 = 44;
    pub const JZER: i32 = 53;
    pub const EQ_C_PRI: i32 = 105;
    pub const PUSH_ADR: i32 = 133;
    pub const PUSH_C: i32 = 39;
    pub const PROC: i32 = 46;
    pub const CALL: i32 = 49;
    pub const CASETBL: i32 = 130;
    pub const RETN: i32 = 48;
    pub const JUMP: i32 = 51;
    pub const JNZ: i32 = 54;
    pub const ZERO_PRI: i32 = 89;
    pub const ZERO_ALT: i32 = 90;
    pub const HALT: i32 = 120;
    pub const SYSREQ_N: i32 = 135;
}

fn native(amx: &mut Amx, name: &str) -> Result<i32, String> {
    let hash = natives::hash(natives::find(name).ok_or_else(|| format!("The game has no function {name}."))?.name);
    let place = amx.natives.iter().position(|n| n.name == hash).unwrap_or_else(|| {
        amx.natives.push(Entry { address: 0, name: hash });
        amx.natives.len() - 1
    });
    Ok(place as i32)
}

/// The values go on the stack from the last to the first.
fn call(amx: &mut Amx, name: &str, values: &[i32]) -> Result<(), String> {
    let place = native(amx, name)?;
    for &value in values.iter().rev() {
        amx.code.extend([code::PUSH_C, value]);
    }
    amx.code.extend([code::SYSREQ_N, place, 4 * values.len() as i32]);
    Ok(())
}

fn sleep(amx: &mut Amx, frames: u32) -> Result<(), String> {
    call(amx, "suspend", &[frames.max(1) as i32])?;
    amx.code.extend([code::ZERO_PRI, code::ZERO_ALT, code::HALT, SLEEP]);
    Ok(())
}

/// The variable that receives the answer to a question.
const ANSWER: i32 = 0x8010;

/// The place in the code of the table of the script numbers: the one that the first function chooses from.
pub(crate) fn case_table(list: &[Instruction], entry: usize) -> Option<(usize, usize)> {
    let name = |number: u32| opcode(number).map_or("", |(name, _)| name);
    let start = list.iter().position(|at| at.at >= entry)?;
    let switch = list[start..].iter().enumerate().take_while(|(k, at)| *k == 0 || name(at.number) != "proc").map(|(_, at)| at).find(|at| name(at.number) == "switch")?;
    let table = target_of(switch.at + 4, *switch.cells.first()?) as usize;
    Some((switch.at, list.iter().position(|at| at.at == table)?))
}

/// The numbers of the table, each with the address of the code of its case.
fn cases(table: &Instruction) -> Vec<(i32, usize)> {
    let count = table.cells.first().map_or(0, |&n| n as usize);
    (0..count).map(|k| (table.cells[2 + 2 * k], target_of(table.at + 16 + 8 * k, table.cells[3 + 2 * k]) as usize)).collect()
}

/// The place in the code (in cells) of the value of the call that the case of a script number makes.
fn case_call(amx: &Amx, number: u16) -> Result<usize, String> {
    let list = decode(&amx.code)?;
    let name = |number: u32| opcode(number).map_or("", |(name, _)| name);
    let (_, table) = case_table(&list, amx.entry.max(0) as usize).ok_or("The script of this map has no list of numbers.")?;
    let block = cases(&list[table]).into_iter().find(|c| c.0 == i32::from(number)).ok_or_else(|| format!("The map has no script {number}."))?.1;
    let from = list.iter().position(|at| at.at == block).ok_or("A case of the script is not found.")?;
    let found = list[from..].iter().take_while(|at| name(at.number) != "jump").find(|at| name(at.number) == "call");
    found.map(|at| at.at / 4 + 1).ok_or_else(|| format!("The script {number} cannot be replaced."))
}

/// Gives the file a new script number. Its function does nothing until [`replace_script`] gives it one. The table of the numbers
/// is written again at the end of the code.
pub fn add_script(amx: &mut Amx, number: u16) -> Result<(), String> {
    let list = decode(&amx.code)?;
    let name = |number: u32| opcode(number).map_or("", |(name, _)| name);
    let (switch, table) = case_table(&list, amx.entry.max(0) as usize).ok_or("The script of this map has no list of numbers.")?;
    let table = &list[table];
    let mut records = cases(table);
    if records.iter().any(|c| c.0 == i32::from(number)) {
        return Ok(());
    }
    // The new case ends as the others do.
    let end = records
        .iter()
        .find_map(|c| {
            let from = list.iter().position(|at| at.at == c.1)?;
            let jump = list[from..].iter().find(|at| name(at.number) == "jump")?;
            Some(target_of(jump.at + 4, *jump.cells.first()?) as usize)
        })
        .ok_or("The script of this map has no script to start from.")?;
    let default = target_of(table.at + 8, table.cells[1]) as usize;
    let address = |amx: &Amx| (amx.code.len() * 4) as i32;
    let empty = address(amx);
    amx.code.extend([code::PROC, code::ZERO_PRI, code::RETN]);
    let block = address(amx);
    amx.code.extend([code::CALL, empty - block]);
    amx.code.extend([code::JUMP, end as i32 - (block + 8)]);
    records.push((i32::from(number), block as usize));
    records.sort_unstable();
    let new = address(amx);
    amx.code.extend([code::CASETBL, records.len() as i32, default as i32 - (new + 4)]);
    for (k, (value, target)) in records.iter().enumerate() {
        amx.code.extend([*value, *target as i32 - (new + 12 + 8 * k as i32)]);
    }
    amx.code[switch / 4 + 1] = new - switch as i32;
    Ok(())
}

/// Gives the script `number` of the file a new function that does `ops`.
pub fn replace_script(amx: &mut Amx, number: u16, ops: &[Op]) -> Result<(), String> {
    let cell = case_call(amx, number)?;
    let start = amx.code.len() * 4;
    // As the case is read from a `call` instruction: its value is the way to the function, from the instruction.
    amx.code[cell] = start as i32 - (cell as i32 - 1) * 4;
    amx.code.push(code::PROC);
    body(amx, ops)?;
    amx.code.extend([code::ZERO_PRI, code::RETN]);
    Ok(())
}

/// A jump that is written now and aimed later. Gives its place.
fn jump(amx: &mut Amx, kind: i32) -> usize {
    amx.code.extend([kind, 0]);
    amx.code.len() - 2
}

/// Aims the jump at `place` to the end of the code.
fn lands_here(amx: &mut Amx, place: usize) {
    amx.code[place + 1] = (amx.code.len() as i32 - place as i32) * 4;
}

fn body(amx: &mut Amx, ops: &[Op]) -> Result<(), String> {
    for op in ops {
        match op {
            Op::Call(name, values) => call(amx, name, values)?,
            Op::Wait(frames) => sleep(amx, *frames)?,
            Op::Until(name, values) => {
                let top = amx.code.len();
                call(amx, name, values)?;
                let leave = jump(amx, code::JNZ);
                sleep(amx, 1)?;
                let back = amx.code.len();
                amx.code.extend([code::JUMP, (top as i32 - back as i32) * 4]);
                lands_here(amx, leave);
            }
            Op::Answers(answers) => {
                let mut ends = Vec::new();
                for (value, ops) in answers {
                    call(amx, "get_variable", &[ANSWER])?;
                    amx.code.extend([code::EQ_C_PRI, *value]);
                    let next = jump(amx, code::JZER);
                    body(amx, ops)?;
                    ends.push(jump(amx, code::JUMP));
                    lands_here(amx, next);
                }
                for end in ends {
                    lands_here(amx, end);
                }
            }
            Op::IfLost => {
                // The result comes into a value of the function itself.
                let place = native(amx, "get_battle_result")?;
                amx.code.extend([code::STACK, -4, code::PUSH_ADR, -4, code::SYSREQ_N, place, 4, code::LOAD_S_PRI, -4]);
                let won = jump(amx, code::JNZ);
                call(amx, "call_trainer_lose", &[])?;
                lands_here(amx, won);
                amx.code.extend([code::STACK, 4]);
            }
        }
    }
    Ok(())
}
