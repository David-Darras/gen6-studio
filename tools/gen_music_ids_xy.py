"""Adds the musics, the jingles and the sound effects of X and Y to module/music/src/ids.rs.

Usage: python gen_music_ids_xy.py <sound archive of Omega Ruby or Alpha Sapphire> <sound archive of X or Y> <ids.rs>

The ids of the sounds are the same in the four games, the places in the sound archive are not: a sound of X and Y is the one of
Omega Ruby and Alpha Sapphire with the same label. A music that only X and Y have gets no id. Only numbers are written. Run it after `gen_music_ids.py`.
"""
import re
import struct
import sys

oras_file, xy_file, ids_file = sys.argv[1:4]


def labels(path):
    """The label of each sound of an archive, by place."""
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
        out.append(names[u32(at + 24)] if u32(at + 20) & 1 else b"")
    return out


text = open(ids_file, encoding="utf-8", newline="").read()
nl = "\r\n" if "\r\n" in text else "\n"
text = text.split(nl + "/// The place of each sound of X and Y")[0].rstrip() + nl


def table(name):
    body = text.split(f"pub const {name}:")[1].split("];")[0]
    return [(int(i), int(v)) for i, v in re.findall(r"\((\d+), (\d+)\)", body)]


oras = labels(oras_file)
places = {label: i for i, label in enumerate(labels(xy_file)) if label}
lines = []
for name, source, what in [("STREAMS_X_Y", "STREAMS", "music and jingle"), ("EFFECTS_X_Y", "EFFECTS", "sound effect")]:
    found = [(places[oras[i]], v) for i, v in table(source) if oras[i] in places]
    lines += ["", f"/// The place of each sound of X and Y in its sound archive and its id: the {what}s that have one.", f"pub const {name}: &[(u16, u32)] = &["]
    lines += [f"    ({i}, {v})," for i, v in sorted(found)]
    lines += ["];"]
    print(len(found), what + "s of X and Y")
open(ids_file, "w", encoding="utf-8", newline="").write(text + nl.join(lines) + nl)
