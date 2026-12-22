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

//! Runs a compiled script, one instruction after the other. Each time the script calls a function of the game, the run stops
//! and gives the name of the function and its values: the caller does what the function does and gives back its result.

use crate::amx::Amx;
use crate::assembly::{decode, opcode, target_of, Instruction};
use std::collections::HashMap;

/// Where a script stops.
#[derive(Debug, PartialEq)]
pub enum Stop {
    /// A call of a function of the game: its name in the words of the plugin, and its values.
    Call { name: String, values: Vec<i32> },
    /// The script is at its end.
    End,
}

/// The value of a `halt` that only waits.
const SLEEP: i32 = 12;

/// The address that a function returns to when the run started inside the script.
const NOWHERE: i32 = -4;

/// Where a number that a function receives is written in the code, when the script writes it there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin {
    /// The place in the code, in cells.
    pub cell: usize,
    /// True when the number is in the upper half of the cell of its instruction.
    pub packed: bool,
}

/// A script that runs.
pub struct Vm {
    code: Vec<(Instruction, &'static str)>,
    /// The place in `code` of the instruction at an address.
    at: HashMap<i64, usize>,
    natives: Vec<String>,
    /// The data, the heap and the stack.
    memory: Vec<i32>,
    pri: i32,
    alt: i32,
    frame: i32,
    stack: i32,
    heap: i32,
    next: usize,
    /// The bytes that the last call has on the stack and that its return takes away.
    drop: i32,
    over: bool,
    /// Where the value of each cell of the memory comes from.
    from: HashMap<i32, Origin>,
    /// The origin of `pri`, and the instruction that can use it: the next one.
    pri_from: Option<(usize, Origin)>,
    /// The origins of the values of the last call.
    origins: Vec<Option<Origin>>,
}

/// The name of an instruction without the mark of the packed form.
fn plain(name: &'static str) -> &'static str {
    match name {
        "load.p.pri" => "load.pri",
        "load.p.alt" => "load.alt",
        "load.p.s.pri" => "load.s.pri",
        "load.p.s.alt" => "load.s.alt",
        "lref.p.pri" => "lref.pri",
        "lref.p.alt" => "lref.alt",
        "lref.p.s.pri" => "lref.s.pri",
        "lref.p.s.alt" => "lref.s.alt",
        "lodb.p.i" => "lodb.i",
        "const.p.pri" => "const.pri",
        "const.p.alt" => "const.alt",
        "addr.p.pri" => "addr.pri",
        "addr.p.alt" => "addr.alt",
        "stor.p.pri" => "stor.pri",
        "stor.p.alt" => "stor.alt",
        "stor.p.s.pri" => "stor.s.pri",
        "stor.p.s.alt" => "stor.s.alt",
        "sref.p.pri" => "sref.pri",
        "sref.p.alt" => "sref.alt",
        "sref.p.s.pri" => "sref.s.pri",
        "sref.p.s.alt" => "sref.s.alt",
        "strb.p.i" => "strb.i",
        "lidx.p.b" => "lidx.b",
        "idxaddr.p.b" => "idxaddr.b",
        "align.p.pri" => "align.pri",
        "align.p.alt" => "align.alt",
        "halt.p" => "halt",
        "push.p.c" => "push.c",
        "push.p" => "push",
        "push.p.s" => "push.s",
        "push.p.adr" => "push.adr",
        "stack.p" => "stack",
        "heap.p" => "heap",
        "shl.p.c.pri" => "shl.c.pri",
        "shl.p.c.alt" => "shl.c.alt",
        "shr.p.c.pri" => "shr.c.pri",
        "shr.p.c.alt" => "shr.c.alt",
        "add.p.c" => "add.c",
        "smul.p.c" => "smul.c",
        "zero.p" => "zero",
        "zero.p.s" => "zero.s",
        "eq.p.c.pri" => "eq.c.pri",
        "eq.p.c.alt" => "eq.c.alt",
        "inc.p" => "inc",
        "inc.p.s" => "inc.s",
        "dec.p" => "dec",
        "dec.p.s" => "dec.s",
        other => other,
    }
}

/// The quotient, rounded down, and the rest that goes with it.
fn divide(value: i32, by: i32) -> Result<(i32, i32), String> {
    if by == 0 {
        return Err("The script divides by zero.".into());
    }
    let (mut quotient, mut rest) = (value.wrapping_div(by), value.wrapping_rem(by));
    if rest != 0 && (rest < 0) != (by < 0) {
        quotient -= 1;
        rest += by;
    }
    Ok((quotient, rest))
}

impl Vm {
    /// A run of a script that starts at an address of its code. `names` gives the name of a function from its number.
    pub fn new(amx: &Amx, start: usize, names: &HashMap<u32, String>) -> Result<Vm, String> {
        let code: Vec<(Instruction, &'static str)> = decode(&amx.code)?
            .into_iter()
            .map(|instruction| {
                let name = opcode(instruction.number).map_or("", |(name, _)| plain(name));
                (instruction, name)
            })
            .collect();
        let at: HashMap<i64, usize> = code.iter().enumerate().map(|(k, (i, _))| (i.at as i64, k)).collect();
        let next = *at.get(&(start as i64)).ok_or("The script does not start at an instruction.")?;
        let cells = (amx.stack_top.max(0) as usize / 4).max(amx.data.len() + 4096);
        let mut memory = amx.data.clone();
        memory.resize(cells, 0);
        let natives = amx.natives.iter().map(|n| names.get(&n.name).cloned().unwrap_or_else(|| format!("0x{:08X}", n.name))).collect();
        let top = (cells * 4) as i32;
        let mut vm = Vm { code, at, natives, memory, pri: 0, alt: 0, frame: top, stack: top, heap: (amx.data.len() * 4) as i32, next, drop: 0, over: false, from: HashMap::new(), pri_from: None, origins: Vec::new() };
        // As after a call with no value: the number of bytes of the values, then the place to return to.
        vm.push(0)?;
        vm.push(NOWHERE)?;
        Ok(vm)
    }

    /// The result of the function of the last [`Stop::Call`].
    pub fn answer(&mut self, value: i32) {
        self.pri = value;
    }

    /// The origins of the values of the last [`Stop::Call`].
    pub fn origins(&self) -> &[Option<Origin>] {
        &self.origins
    }

    /// Keeps the origin of the value that was written at an address.
    fn came_from(&mut self, address: i32, origin: Option<Origin>) {
        if let Some(origin) = origin {
            self.from.insert(address, origin);
        }
    }

    /// The cell at an address of the data. Public for the values that a function takes by their address.
    pub fn read(&self, address: i32) -> Result<i32, String> {
        let address = address as usize;
        let (cell, shift) = (address / 4, (address % 4) * 8);
        let low = *self.memory.get(cell).ok_or("The script reads out of its memory.")? as u32;
        if shift == 0 {
            return Ok(low as i32);
        }
        let high = self.memory.get(cell + 1).copied().unwrap_or(0) as u32;
        Ok((low >> shift | high << (32 - shift)) as i32)
    }

    /// Writes a cell, for the results that a function gives by their address.
    pub fn write(&mut self, address: i32, value: i32) -> Result<(), String> {
        let cell = self.memory.get_mut(address as usize / 4).ok_or("The script writes out of its memory.")?;
        *cell = value;
        self.from.remove(&address);
        Ok(())
    }

    fn push(&mut self, value: i32) -> Result<(), String> {
        self.stack -= 4;
        if self.stack < self.heap {
            return Err("The stack of the script is full.".into());
        }
        self.write(self.stack, value)
    }

    fn pop(&mut self) -> Result<i32, String> {
        let value = self.read(self.stack)?;
        self.stack += 4;
        Ok(value)
    }

    fn jump(&mut self, address: i64) -> Result<(), String> {
        self.next = *self.at.get(&address).ok_or("The script jumps out of its code.")?;
        Ok(())
    }

    /// Runs to the next call of a function of the game, or to the end. `left` is the number of instructions that can still run.
    pub fn run(&mut self, left: &mut usize) -> Result<Stop, String> {
        self.stack += std::mem::take(&mut self.drop);
        while !self.over {
            *left = left.checked_sub(1).ok_or("The script does not end: it waits for something that the preview does not do.")?;
            let index = self.next;
            let Some((instruction, name)) = self.code.get(index) else { break };
            let (name, at) = (*name, instruction.at);
            let mut cells = [0i32; 5];
            for (k, cell) in instruction.cells.iter().take(5).enumerate() {
                // A value packed in the instruction has 16 bits and a sign.
                cells[k] = if instruction.cells.len() == 1 && opcode(instruction.number).is_some_and(|o| o.0.contains(".p")) { i32::from(*cell as u16 as i16) } else { *cell };
            }
            let c = cells[0];
            // The place of the value `k` of this instruction.
            let packed = instruction.cells.len() == 1 && opcode(instruction.number).is_some_and(|o| o.0.contains(".p"));
            let written = |k: usize| Origin { cell: if packed { at / 4 } else { at / 4 + 1 + k }, packed };
            let held = self.pri_from.take().filter(|p| p.0 == index).map(|p| p.1);
            self.next = index + 1;
            let frame = self.frame;
            let target = || target_of(at + 4, c);
            match name {
                "load.pri" => self.pri = self.read(c)?,
                "load.alt" => self.alt = self.read(c)?,
                "load.s.pri" => {
                    self.pri = self.read(frame + c)?;
                    self.pri_from = self.from.get(&(frame + c)).map(|&o| (index + 1, o));
                }
                "load.s.alt" => self.alt = self.read(frame + c)?,
                "lref.pri" => self.pri = self.read(self.read(c)?)?,
                "lref.alt" => self.alt = self.read(self.read(c)?)?,
                "lref.s.pri" => self.pri = self.read(self.read(frame + c)?)?,
                "lref.s.alt" => self.alt = self.read(self.read(frame + c)?)?,
                "load.i" => self.pri = self.read(self.pri)?,
                "lodb.i" => {
                    let value = self.read(self.pri)?;
                    self.pri = match c {
                        1 => value & 0xFF,
                        2 => value & 0xFFFF,
                        _ => value,
                    };
                }
                "const.pri" => {
                    self.pri = c;
                    self.pri_from = Some((index + 1, written(0)));
                }
                "const.alt" => self.alt = c,
                "addr.pri" => self.pri = frame + c,
                "addr.alt" => self.alt = frame + c,
                "stor.pri" => self.write(c, self.pri)?,
                "stor.alt" => self.write(c, self.alt)?,
                "stor.s.pri" => {
                    self.write(frame + c, self.pri)?;
                    self.came_from(frame + c, held);
                }
                "stor.s.alt" => self.write(frame + c, self.alt)?,
                "sref.pri" => self.write(self.read(c)?, self.pri)?,
                "sref.alt" => self.write(self.read(c)?, self.alt)?,
                "sref.s.pri" => self.write(self.read(frame + c)?, self.pri)?,
                "sref.s.alt" => self.write(self.read(frame + c)?, self.alt)?,
                "stor.i" => self.write(self.alt, self.pri)?,
                "strb.i" => {
                    let mask: u32 = match c {
                        1 => 0xFF,
                        2 => 0xFFFF,
                        _ => u32::MAX,
                    };
                    let shift = (self.alt % 4) * 8;
                    let word = self.read(self.alt - self.alt % 4)? as u32;
                    self.write(self.alt - self.alt % 4, (word & !(mask << shift) | (self.pri as u32 & mask) << shift) as i32)?;
                }
                "lidx" => self.pri = self.read(self.alt.wrapping_add(self.pri.wrapping_mul(4)))?,
                "lidx.b" => self.pri = self.read(self.alt.wrapping_add(self.pri << c))?,
                "idxaddr" => self.pri = self.alt.wrapping_add(self.pri.wrapping_mul(4)),
                "idxaddr.b" => self.pri = self.alt.wrapping_add(self.pri << c),
                "align.pri" => self.pri ^= (4 - c).max(0),
                "align.alt" => self.alt ^= (4 - c).max(0),
                "lctrl" => {
                    self.pri = match c {
                        2 => self.heap,
                        3 => (self.memory.len() * 4) as i32,
                        4 => self.stack,
                        5 => self.frame,
                        6 => self.code.get(self.next).map_or(0, |i| i.0.at as i32),
                        _ => 0,
                    }
                }
                "sctrl" => match c {
                    2 => self.heap = self.pri,
                    4 => self.stack = self.pri,
                    5 => self.frame = self.pri,
                    6 => self.jump(i64::from(self.pri))?,
                    _ => {}
                },
                "move.pri" => self.pri = self.alt,
                "move.alt" => self.alt = self.pri,
                "xchg" => std::mem::swap(&mut self.pri, &mut self.alt),
                "push.pri" | "pushr.pri" => {
                    self.push(self.pri)?;
                    self.came_from(self.stack, held);
                }
                "push.alt" => self.push(self.alt)?,
                "pick" => self.pri = self.read(self.stack + c)?,
                "push.c" | "push2.c" | "push3.c" | "push4.c" | "push5.c" | "pushr.c" => {
                    for k in 0..instruction_count(name) {
                        self.push(cells[k])?;
                        self.came_from(self.stack, Some(written(k)));
                    }
                }
                "push" | "push2" | "push3" | "push4" | "push5" => {
                    for k in 0..instruction_count(name) {
                        self.push(self.read(cells[k])?)?;
                    }
                }
                "push.s" | "push2.s" | "push3.s" | "push4.s" | "push5.s" | "pushr.s" => {
                    for k in 0..instruction_count(name) {
                        let origin = self.from.get(&(frame + cells[k])).copied();
                        self.push(self.read(frame + cells[k])?)?;
                        self.came_from(self.stack, origin);
                    }
                }
                "push.adr" | "push2.adr" | "push3.adr" | "push4.adr" | "push5.adr" | "pushr.adr" => {
                    for k in 0..instruction_count(name) {
                        self.push(frame + cells[k])?;
                    }
                }
                "pop.pri" => self.pri = self.pop()?,
                "pop.alt" => self.alt = self.pop()?,
                "swap.pri" => {
                    let top = self.read(self.stack)?;
                    self.write(self.stack, self.pri)?;
                    self.pri = top;
                }
                "swap.alt" => {
                    let top = self.read(self.stack)?;
                    self.write(self.stack, self.alt)?;
                    self.alt = top;
                }
                "stack" => {
                    self.stack += c;
                    self.alt = self.stack;
                }
                "heap" => {
                    self.alt = self.heap;
                    self.heap += c;
                }
                "proc" => {
                    self.push(self.frame)?;
                    self.frame = self.stack;
                }
                "ret" | "retn" => {
                    self.frame = self.pop()?;
                    let back = self.pop()?;
                    if name == "retn" {
                        let values = self.read(self.stack)?;
                        self.stack += values + 4;
                    }
                    if back == NOWHERE {
                        self.over = true;
                    } else {
                        self.jump(i64::from(back))?;
                    }
                }
                "call" => {
                    let back = self.code.get(self.next).map_or(NOWHERE, |i| i.0.at as i32);
                    self.push(back)?;
                    self.jump(target())?;
                }
                "jump" => self.jump(target())?,
                "jzer" | "jnz" | "jeq" | "jneq" | "jless" | "jleq" | "jgrtr" | "jgeq" | "jsless" | "jsleq" | "jsgrtr" | "jsgeq" => {
                    let (a, b) = (self.pri, self.alt);
                    let taken = match name {
                        "jzer" => a == 0,
                        "jnz" => a != 0,
                        "jeq" => a == b,
                        "jneq" => a != b,
                        "jless" => (a as u32) < b as u32,
                        "jleq" => a as u32 <= b as u32,
                        "jgrtr" => a as u32 > b as u32,
                        "jgeq" => a as u32 >= b as u32,
                        "jsless" => a < b,
                        "jsleq" => a <= b,
                        "jsgrtr" => a > b,
                        _ => a >= b,
                    };
                    if taken {
                        self.jump(target())?;
                    }
                }
                "switch" => {
                    let table = *self.at.get(&target()).ok_or("A table of cases is not found.")?;
                    let (list, at) = (&self.code[table].0.cells, self.code[table].0.at);
                    let count = list[0] as usize;
                    // The default, then a value and an address for each case.
                    let mut to = target_of(at + 8, list[1]);
                    for record in 0..count {
                        if list[2 + 2 * record] == self.pri {
                            to = target_of(at + 4 * (4 + 2 * record), list[3 + 2 * record]);
                            break;
                        }
                    }
                    self.jump(to)?;
                }
                "shl" => self.pri = self.pri.wrapping_shl(self.alt as u32),
                "shr" => self.pri = (self.pri as u32).wrapping_shr(self.alt as u32) as i32,
                "sshr" => self.pri = self.pri.wrapping_shr(self.alt as u32),
                "shl.c.pri" => self.pri = self.pri.wrapping_shl(c as u32),
                "shl.c.alt" => self.alt = self.alt.wrapping_shl(c as u32),
                "shr.c.pri" => self.pri = (self.pri as u32).wrapping_shr(c as u32) as i32,
                "shr.c.alt" => self.alt = (self.alt as u32).wrapping_shr(c as u32) as i32,
                "smul" | "umul" => self.pri = self.pri.wrapping_mul(self.alt),
                "sdiv" | "udiv" => (self.pri, self.alt) = divide(self.pri, self.alt)?,
                "sdiv.alt" | "udiv.alt" => (self.pri, self.alt) = divide(self.alt, self.pri)?,
                "add" => self.pri = self.pri.wrapping_add(self.alt),
                "sub" => self.pri = self.pri.wrapping_sub(self.alt),
                "sub.alt" => self.pri = self.alt.wrapping_sub(self.pri),
                "and" => self.pri &= self.alt,
                "or" => self.pri |= self.alt,
                "xor" => self.pri ^= self.alt,
                "not" => self.pri = i32::from(self.pri == 0),
                "neg" => self.pri = self.pri.wrapping_neg(),
                "invert" => self.pri = !self.pri,
                "add.c" => self.pri = self.pri.wrapping_add(c),
                "smul.c" => self.pri = self.pri.wrapping_mul(c),
                "zero.pri" => self.pri = 0,
                "zero.alt" => self.alt = 0,
                "zero" => self.write(c, 0)?,
                "zero.s" => self.write(frame + c, 0)?,
                "sign.pri" => self.pri = i32::from(self.pri as i8),
                "sign.alt" => self.alt = i32::from(self.alt as i8),
                "eq" => self.pri = i32::from(self.pri == self.alt),
                "neq" => self.pri = i32::from(self.pri != self.alt),
                "less" => self.pri = i32::from((self.pri as u32) < self.alt as u32),
                "leq" => self.pri = i32::from(self.pri as u32 <= self.alt as u32),
                "grtr" => self.pri = i32::from(self.pri as u32 > self.alt as u32),
                "geq" => self.pri = i32::from(self.pri as u32 >= self.alt as u32),
                "sless" => self.pri = i32::from(self.pri < self.alt),
                "sleq" => self.pri = i32::from(self.pri <= self.alt),
                "sgrtr" => self.pri = i32::from(self.pri > self.alt),
                "sgeq" => self.pri = i32::from(self.pri >= self.alt),
                "eq.c.pri" => self.pri = i32::from(self.pri == c),
                "eq.c.alt" => self.pri = i32::from(self.alt == c),
                "inc.pri" => self.pri = self.pri.wrapping_add(1),
                "inc.alt" => self.alt = self.alt.wrapping_add(1),
                "dec.pri" => self.pri = self.pri.wrapping_sub(1),
                "dec.alt" => self.alt = self.alt.wrapping_sub(1),
                "inc" | "dec" | "inc.s" | "dec.s" | "inc.i" | "dec.i" => {
                    let address = match name {
                        "inc" | "dec" => c,
                        "inc.s" | "dec.s" => frame + c,
                        _ => self.pri,
                    };
                    let step = if name.starts_with("inc") { 1 } else { -1 };
                    let value = self.read(address)?.wrapping_add(step);
                    self.write(address, value)?;
                }
                "movs" => {
                    for offset in (0..c).step_by(4) {
                        let value = self.read(self.pri + offset)?;
                        self.write(self.alt + offset, value)?;
                    }
                }
                "cmps" => {
                    let mut equal = true;
                    for offset in (0..c).step_by(4) {
                        equal &= self.read(self.alt + offset)? == self.read(self.pri + offset)?;
                    }
                    self.pri = i32::from(!equal);
                }
                "fill" => {
                    for offset in (0..c).step_by(4) {
                        self.write(self.alt + offset, self.pri)?;
                    }
                }
                // A sleep is a halt that the game comes back from, after the function that asked for it.
                "halt" if c == SLEEP => {}
                "halt" => self.over = true,
                "load.both" => (self.pri, self.alt) = (self.read(cells[0])?, self.read(cells[1])?),
                "load.s.both" => (self.pri, self.alt) = (self.read(frame + cells[0])?, self.read(frame + cells[1])?),
                "const" => self.write(cells[0], cells[1])?,
                "const.s" => self.write(frame + cells[0], cells[1])?,
                "bounds" | "nop" | "break" => {}
                "sysreq.n" | "sysreq.c" => {
                    // `sysreq.n` gives the size in the instruction and takes the values away. `sysreq.c` has the size on the stack
                    // and leaves the values there.
                    let (size, first) = if name == "sysreq.n" { (cells[1], self.stack) } else { (self.read(self.stack)?, self.stack + 4) };
                    let values = (0..size / 4).map(|k| self.read(first + 4 * k)).collect::<Result<Vec<_>, _>>()?;
                    if name == "sysreq.n" {
                        self.drop = size;
                    }
                    self.origins = (0..size / 4).map(|k| self.from.get(&(first + 4 * k)).copied()).collect();
                    let name = self.natives.get(c as usize).cloned().ok_or("The script calls a function that it does not name.")?;
                    self.pri = 0;
                    return Ok(Stop::Call { name, values });
                }
                other => return Err(format!("The preview does not know the instruction {other}.")),
            }
        }
        self.over = true;
        Ok(Stop::End)
    }
}

/// The number of values that an instruction of the `push` family pushes.
fn instruction_count(name: &str) -> usize {
    name.strip_prefix("push").and_then(|rest| rest.chars().next()).and_then(|c| c.to_digit(10)).unwrap_or(1) as usize
}
