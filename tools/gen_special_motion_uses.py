"""Writes module/special_motion/src/uses.rs: which scripts of the game start a special motion of the overworld characters.

The scripts are the ones of the archive 13 (the two scripts of each map) and of the archive 29 (the shared scripts). The tool reads the
compiled scripts, finds the calls of the natives that load and play a special motion (their aliases are in
module/script/src/natives.rs) and keeps the numbers that the call has: the file of the special motions, the character and the motion.
A call whose number comes from the caller (a shared script) is followed to the calls of the functions above it.

  SANGO_DUMP=<romfs of the game> python tools/gen_special_motion_uses.py

The tool never reads more than one file at a time.
"""

import collections
import os
import re
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
STUDIO = os.path.dirname(HERE)
OUT = os.path.join(STUDIO, "module", "special_motion", "src", "uses.rs")
SCRIPTS = os.path.join(STUDIO, "module", "script", "src")

ZONES = 13
SHARED = 29


def archive_path(root, number):
    return os.path.join(root, "a", str(number // 100), str(number // 10 % 10), str(number % 10))


def garc_files(path):
    """The first file of each entry of an archive (a GARC): the bytes as they are in the archive."""
    data = open(path, "rb").read()
    header, = struct.unpack_from("<I", data, 4)
    data_offset, = struct.unpack_from("<I", data, 16)
    assert data[header:header + 4] == b"OTAF"
    section, = struct.unpack_from("<I", data, header + 4)
    fato = header + section
    assert data[fato:fato + 4] == b"BTAF"
    size, count = struct.unpack_from("<II", data, fato + 4)
    at = fato + 12
    files = []
    for _ in range(count):
        bits, = struct.unpack_from("<I", data, at)
        at += 4
        first = None
        for k in range(32):
            if bits >> k & 1:
                start, end, _length = struct.unpack_from("<III", data, at)
                at += 12
                if first is None:
                    first = data[data_offset + start:data_offset + end]
        files.append(first or b"")
    return files


def lz11(b):
    if b[:1] != b"\x11":
        return b
    size = b[1] | b[2] << 8 | b[3] << 16
    p = 4
    if size == 0:
        size, = struct.unpack_from("<I", b, 4)
        p = 8
    out = bytearray()
    while len(out) < size:
        flags = b[p]
        p += 1
        for i in range(8):
            if len(out) >= size:
                break
            if flags & 0x80 >> i:
                a = b[p]
                kind = a >> 4
                if kind == 0:
                    count = ((a & 15) << 4 | b[p + 1] >> 4) + 0x11
                    back = ((b[p + 1] & 15) << 8 | b[p + 2]) + 1
                    p += 3
                elif kind == 1:
                    count = ((a & 15) << 12 | b[p + 1] << 4 | b[p + 2] >> 4) + 0x111
                    back = ((b[p + 2] & 15) << 8 | b[p + 3]) + 1
                    p += 4
                else:
                    count = kind + 1
                    back = ((a & 15) << 8 | b[p + 1]) + 1
                    p += 2
                for _ in range(count):
                    out.append(out[-back])
            else:
                out.append(b[p])
                p += 1
    return bytes(out)


def bundle_parts(u):
    count, = struct.unpack_from("<H", u, 2)
    offsets = struct.unpack_from("<%dI" % (count + 1), u, 4)
    return [u[offsets[i]:offsets[i + 1]] for i in range(count)]


def opcodes():
    text = open(os.path.join(SCRIPTS, "opcodes.rs"), encoding="utf-8").read()
    table = {}
    for m in re.finditer(r'\((\d+), "([\w.]+)", Form::(Cells\((\d+)\)|Packed|Jump|CaseTable)\)', text):
        table[int(m.group(1))] = (m.group(2), m.group(3), int(m.group(4) or 0))
    return table


def native_hash(name):
    value = 0
    for c in name.encode():
        value = ((value * 0x83) & 0xFFFFFFFF) ^ c
    return value


def wanted_natives():
    """The hash of the natives that load and play a special motion, with the alias that this tool shows."""
    text = open(os.path.join(SCRIPTS, "natives.rs"), encoding="utf-8").read()
    names = {alias: name for name, alias in re.findall(r'Native \{ name: "(\w+)", alias: "(\w+)"', text)}
    wanted = {"load_special_motion_request": "load", "play_special_motion": "play", "play_special_motion_move": "play_move"}
    return {native_hash(names[alias]): what for alias, what in wanted.items()}


def signed(x):
    return x - (1 << 32) if x >= 1 << 31 else x


def cells(b, at, end):
    out = []
    while at < end:
        value, n, first = 0, 0, b[at]
        while True:
            c = b[at + n]
            n += 1
            value = ((value << 7) | (c & 0x7F)) & 0xFFFFFFFF
            if not c & 0x80:
                break
        if 7 * n < 32 and first & 0x40:
            value |= (0xFFFFFFFF << (7 * n)) & 0xFFFFFFFF
        at += n
        out.append(value)
    return out


def decode(code, ops):
    out, i = [], 0
    while i < len(code):
        word = code[i]
        name, form, k = ops[word & 0xFFFF]
        if form.startswith("Cells"):
            count = k
        elif form == "Packed":
            count = 0
        elif form == "Jump":
            count = 1
        else:
            count = 2 + 2 * code[i + 1]
        args = [word >> 16] if form == "Packed" else code[i + 1:i + 1 + count]
        out.append((i * 4, name, args))
        i += 1 + count
    return out


def analyse(b, ops, wanted):
    """The calls of the wanted natives in a script: the kind, the numbers of the scripts above the call and the arguments."""
    if len(b) < 64:
        return []
    size, magic = struct.unpack_from("<IH", b, 0)
    if magic != 0xF1E0 or not struct.unpack_from("<H", b, 8)[0] & 4:
        return []
    cod, dat, _hea, _stp, entry, _pub, nat, lib = struct.unpack_from("<8i", b, 12)
    natives = [struct.unpack_from("<II", b, o) for o in range(nat, lib, 8)]
    index = {i: wanted[h] for i, (_a, h) in enumerate(natives) if h in wanted}
    if not index:
        return []
    ins = decode(cells(b, cod, size)[:(dat - cod) // 4], ops)
    pos = {x[0]: k for k, x in enumerate(ins)}
    procs = sorted(x[0] for x in ins if x[1] == "proc")

    def function_of(address):
        before = [p for p in procs if p <= address]
        return before[-1] if before else 0

    start = next((k for k, x in enumerate(ins) if x[0] >= entry), None)
    table = None
    for k in range(start or 0, len(ins)):
        if k > start and ins[k][1] == "proc":
            break
        if ins[k][1] == "casetbl":
            table = ins[k]
            break
    script_of = collections.defaultdict(list)
    if table:
        a = table[2]
        for j in range(a[0]):
            block = table[0] + 16 + 8 * j - 4 + signed(a[3 + 2 * j])
            function, k = block, pos.get(block)
            if k is not None:
                for x in ins[k:]:
                    if x[1] == "jump":
                        break
                    if x[1] == "call":
                        function = x[0] + signed(x[2][0])
                        break
            script_of[function].append(a[2 + 2 * j])
    callers = collections.defaultdict(list)
    for k, x in enumerate(ins):
        if x[1] == "call":
            callers[x[0] + signed(x[2][0])].append(k)

    def reach(function, seen):
        if function in seen:
            return set()
        seen.add(function)
        found = set(script_of.get(function, []))
        for k in callers.get(function, []):
            found |= reach(function_of(ins[k][0]), seen)
        return found

    def call_arguments(k):
        count = ins[k - 1][2][0] // 4 if k > 0 and ins[k - 1][1] == "push.p.c" else 0
        return [signed(ins[k - 2 - i][2][0]) if ins[k - 2 - i][1] == "push.p.c" else None for i in range(count)]

    found = []
    for k, x in enumerate(ins):
        if x[1] != "sysreq.n" or x[2][0] not in index:
            continue
        arguments = []
        for i in range(x[2][1] // 4):
            p = ins[k - 1 - i]
            if p[1] == "push.p.c":
                arguments.append([signed(p[2][0])])
            elif p[1] == "push.p.s":
                function = function_of(x[0])
                number = (signed(p[2][0]) - 12) // 4
                values = set()
                for call in callers.get(function, []):
                    given = call_arguments(call)
                    if 0 <= number < len(given) and given[number] is not None:
                        values.add(given[number])
                arguments.append(sorted(values))
            else:
                arguments.append([])
        found.append((index[x[2][0]], sorted(reach(function_of(x[0]), set())), arguments))
    return found


def main():
    root = os.environ.get("SANGO_DUMP")
    if not root:
        sys.exit(__doc__)
    ops, wanted = opcodes(), wanted_natives()
    shared_names = {}
    text = open(os.path.join(SCRIPTS, "files.rs"), encoding="utf-8").read()
    for index, help_text in re.findall(r'index: (\d+), first: \d+, last: \d+, help: "([^"]+)"', text):
        shared_names.setdefault(int(index), help_text)
    # (file, map or None, place, scripts) -> set of (character, motion)
    uses = collections.defaultdict(set)

    def keep(calls, map_number, place):
        loads = [c for c in calls if c[0] == "load"]
        plays = [c for c in calls if c[0] in ("play", "play_move")]
        for _kind, scripts, arguments in loads:
            for file in arguments[0] if arguments else []:
                if 0 <= file < 35:
                    key = (file, map_number, place, tuple(scripts))
                    uses[key]
                    for _p, play_scripts, a in plays:
                        if set(play_scripts) & set(scripts) and len(a) >= 2 and a[0] and a[1]:
                            for character in a[0]:
                                for motion in a[1]:
                                    uses[key].add((character, motion))

    for number, raw in enumerate(garc_files(archive_path(root, SHARED))):
        keep(analyse(lz11(raw), ops, wanted), None, shared_names.get(number, "Shared script"))
    for number, raw in enumerate(garc_files(archive_path(root, ZONES))):
        try:
            parts = bundle_parts(lz11(raw))
        except Exception:
            continue
        if len(parts) > 2:
            keep(analyse(parts[2], ops, wanted), number, "")
        if len(parts) > 1 and len(parts[1]) >= 4:
            start = struct.unpack_from("<I", parts[1], 0)[0] + 4
            keep(analyse(parts[1][start:], ops, wanted), number, "entry")
    lines = [
        "// Copyright (C) 2026  David Darras",
        "//",
        "// This program is free software: you can redistribute it and/or modify",
        "// it under the terms of the GNU General Public License as published by",
        "// the Free Software Foundation, either version 3 of the License, or",
        "// (at your option) any later version.",
        "//",
        "// This program is distributed in the hope that it will be useful,",
        "// but WITHOUT ANY WARRANTY; without even the implied warranty of",
        "// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the",
        "// GNU General Public License for more details.",
        "//",
        "// You should have received a copy of the GNU General Public License",
        "// along with this program.  If not, see <https://www.gnu.org/licenses/>.",
        "",
        "//! The scripts that start a special motion: the file that they load, where they are, and the characters and motions that they play.",
        "//!",
        "//! Generated from the data of the game by `tools/gen_special_motion_uses.py`. Do not edit by hand.",
        "",
        "/// A place where a script loads the special motions of a file.",
        "#[derive(Clone, Copy, Debug)]",
        "pub struct Use {",
        "    /// The file of the special motions.",
        "    pub file: usize,",
        "    /// The map of the script, or `None` for a shared script.",
        "    pub map: Option<usize>,",
        "    /// What the script is (a shared script, or the script that runs when the player enters the map).",
        "    pub place: &'static str,",
        "    /// The numbers of the scripts.",
        "    pub scripts: &'static [u16],",
        "    /// The characters (their number on the map, 255 for the player) and the motion that each one plays.",
        "    pub plays: &'static [(i32, i32)],",
        "}",
        "",
        "pub const USES: &[Use] = &[",
    ]
    for (file, map_number, place, scripts), plays in sorted(uses.items(), key=lambda kv: (kv[0][0], kv[0][1] if kv[0][1] is not None else -1, kv[0][2], kv[0][3])):
        map_text = "None" if map_number is None else "Some(%d)" % map_number
        lines.append('    Use { file: %d, map: %s, place: "%s", scripts: &[%s], plays: &[%s] },' % (file, map_text, place, ", ".join(str(s) for s in scripts), ", ".join("(%d, %d)" % p for p in sorted(plays))))
    lines.append("];")
    with open(OUT, "w", encoding="utf-8", newline="\n") as handle:
        handle.write("\n".join(lines) + "\n")
    print(len(uses), "uses written in", OUT)


if __name__ == "__main__":
    main()
