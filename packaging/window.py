#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""window.py <volume>: writes the look of the Finder window of a disk image into its file .DS_Store."""

import ctypes, os, plistlib, struct, sys

BOUNDS = "{{200, 160}, {640, 428}}"
ICONS = {"Applications": (470, 180), "Eigenkreide.app": (170, 180)}

services = ctypes.CDLL("/System/Library/Frameworks/CoreServices.framework/CoreServices")
pointer = ctypes.c_void_p


def function(name, result, *arguments):
    f = getattr(services, name)
    f.restype, f.argtypes = result, arguments
    return f


def alias(path):
    """The alias record of a file, which older versions of the Finder read."""
    new = function("FSNewAliasFromPath", ctypes.c_int32, pointer, ctypes.c_char_p, ctypes.c_uint32, pointer, pointer)
    handle, folder = pointer(), ctypes.c_ubyte()
    error = new(None, path.encode(), 0, ctypes.byref(handle), ctypes.byref(folder))
    if error:
        sys.exit(f"window.py: no alias for {path}: error {error}")
    size = function("GetAliasSize", ctypes.c_long, pointer)(handle)
    return ctypes.string_at(ctypes.cast(handle, ctypes.POINTER(pointer))[0], size)


def bookmark(path):
    name = path.encode()
    url = function("CFURLCreateFromFileSystemRepresentation", pointer, pointer, ctypes.c_char_p, ctypes.c_long, ctypes.c_bool)
    make = function("CFURLCreateBookmarkData", pointer, pointer, pointer, ctypes.c_ulong, pointer, pointer, pointer)
    # Without the access rights of this process.
    data = make(None, url(None, name, len(name), False), 1 << 29, None, None, None)
    if not data:
        sys.exit(f"window.py: no bookmark for {path}")
    size = function("CFDataGetLength", ctypes.c_long, pointer)(data)
    return ctypes.string_at(function("CFDataGetBytePtr", pointer, pointer)(data), size)


def record(name, key, kind, data):
    if kind == b"blob":
        data = struct.pack(">I", len(data)) + data
    return struct.pack(">I", len(name)) + name.encode("utf-16-be") + key + kind + data


def store(records):
    """A file with one leaf of the tree. Addresses are offsets after the first 4 bytes, with the power of 2 of the size."""
    leaf = struct.pack(">II", 0, len(records)) + b"".join(records)
    power = max(12, (len(leaf) - 1).bit_length())
    places = [(2048, 11), (32, 5), (1 << power, power)]  # the root block, the header of the tree, the leaf
    root = struct.pack(">II", len(places), 0)
    root += b"".join(struct.pack(">I", at | size) for at, size in places).ljust(1024, b"\0")
    root += struct.pack(">IB4sI", 1, 4, b"DSDB", 1)
    # The free blocks of each size.
    used = sorted((at, at + (1 << size)) for at, size in places + [(0, 5)])
    free = [[] for _ in range(32)]
    at, end = 0, 1 << 31
    for start, stop in used + [(end, end)]:
        while at < start:
            size = min((at & -at).bit_length() - 1 if at else 31, (start - at).bit_length() - 1)
            free[size].append(at)
            at += 1 << size
        at = max(at, stop)
    root += b"".join(struct.pack(f">I{len(f)}I", len(f), *f) for f in free)
    tree = struct.pack(">IIIII", 2, 0, len(records), 1, 4096)
    out = bytearray((2 << power) + 4)
    header = struct.pack(">I4sIII", 1, b"Bud1", 2048, 2048, 2048)
    for start, data in [(0, header), (2048 + 4, root), (32 + 4, tree), ((1 << power) + 4, leaf)]:
        out[start : start + len(data)] = data
    return bytes(out)


def main(volume):
    picture = os.path.join(volume, ".background", "background.tiff")
    window = {"WindowBounds": BOUNDS, "PreviewPaneVisibility": False, "SidebarWidth": 0}
    for part in ["Sidebar", "StatusBar", "TabView", "Toolbar", "Pathbar"]:
        window["Show" + part] = False
    window["ContainerShowSidebar"] = False
    view = {
        "viewOptionsVersion": 1, "arrangeBy": "none", "iconSize": 128.0, "textSize": 13.0, "labelOnBottom": True,
        "showIconPreview": True, "showItemInfo": False, "gridSpacing": 100.0, "gridOffsetX": 0.0, "gridOffsetY": 0.0,
        "scrollPositionX": 0.0, "scrollPositionY": 0.0, "backgroundType": 2, "backgroundImageAlias": alias(picture),
        "backgroundColorRed": 1.0, "backgroundColorGreen": 1.0, "backgroundColorBlue": 1.0,
    }
    binary = lambda x: plistlib.dumps(x, fmt=plistlib.FMT_BINARY)
    # The order is the name, and then the key.
    records = [
        record(".", b"bwsp", b"blob", binary(window)),
        record(".", b"icvl", b"type", b"icnv"),
        record(".", b"icvp", b"blob", binary(view)),
        record(".", b"pBBk", b"blob", bookmark(picture)),
        record(".", b"vSrn", b"long", struct.pack(">I", 1)),
    ]
    for name, (x, y) in sorted(ICONS.items()):
        records.append(record(name, b"Iloc", b"blob", struct.pack(">IIII", x, y, 0xFFFFFFFF, 0xFFFF0000)))
    with open(os.path.join(volume, ".DS_Store"), "wb") as f:
        f.write(store(records))


main(sys.argv[1])
