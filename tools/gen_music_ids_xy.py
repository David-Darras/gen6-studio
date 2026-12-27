"""Adds the musics, the jingles and the sound effects of X and Y to module/music/src/ids.rs.

Usage: python gen_music_ids_xy.py <list of the sound ids of X and Y> <sound archive of X or Y> <ids.rs>

The list is a text file with lines like `<label> = <number>,`. A label is matched with the name of a sound of the archive. Only numbers are
written. Run it after `gen_music_ids.py`.
"""
import re
import struct
import sys

list_file, xy_file, ids_file = sys.argv[1:4]


def labels(path):
    """The label and the kind of each sound of an archive, by place."""
    d = open(path, "rb").read()
    u32 = lambda o: struct.unpack_from("<I", d, o)[0]
    s32 = lambda o: struct.unpack_from("<i", d, o)[0]
    u16 = lambda o: struct.unpack_from("<H", d, o)[0]
    blocks = {}
    for i in range(3):
        t, _, off, _size = struct.unpack_from("<HHII", d, 0x14 + i * 12)
        blocks[t] = off
    body = blocks[0x2000] + 8
    table = body + u32(body + 4)
    names = []
    for i in range(u32(table)):
        _, _, off, size = struct.unpack_from("<HHII", d, table + 4 + i * 12)
        names.append(d[table + off:table + off + size].split(b"\0")[0])
    info = blocks[0x2001] + 8
    sound_table = next(info + u32(info + i * 8 + 4) for i in range(8) if u16(info + i * 8) == 0x2100)
    out = []
    for i in range(u32(sound_table)):
        at = sound_table + s32(sound_table + 4 + i * 8 + 4)
        out.append((names[u32(at + 24)].decode("latin1") if u32(at + 20) & 1 else "", u16(at + 12)))
    return out


text = open(ids_file, encoding="utf-8", newline="").read()
nl = "\r\n" if "\r\n" in text else "\n"
text = text.split(nl + "/// The place of each music and jingle of X and Y")[0].rstrip() + nl


known = open(list_file, encoding="cp932", errors="ignore").read()
by_label = {label: int(value) for label, value in re.findall(r"^\s*(\w+)\s*=\s*(\d+),", known, re.M)}
sounds = [(i, by_label[label], kind) for i, (label, kind) in enumerate(labels(xy_file)) if label in by_label]
# The sound effects are the groups of sequences with many sounds (the other groups of sequences are a few musics and the voices).
count = {}
for _, v, kind in sounds:
    if kind == 0x2203:
        count[v >> 16] = count.get(v >> 16, 0) + 1
lines = []
for name, found, what in [
    ("STREAMS_X_Y", [(i, v) for i, v, kind in sounds if kind == 0x2201], "music and jingle"),
    ("EFFECTS_X_Y", [(i, v) for i, v, kind in sounds if kind == 0x2203 and count[v >> 16] > 50], "sound effect"),
]:
    lines += ["", f"/// The place of each {what} of X and Y in its sound archive and its id.", f"pub const {name}: &[(u16, u32)] = &["]
    lines += [f"    ({i}, {v})," for i, v in sorted(found)]
    lines += ["];"]
    print(len(found), what + "s of X and Y")
open(ids_file, "w", encoding="utf-8", newline="").write(text + nl.join(lines) + nl)
