#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""linux.py <folder> <version> <machine> <out>: makes a .deb and an .rpm from the folder of the .tar.gz package.

The cargo subcommands cargo-deb and cargo-generate-rpm write the packages; a missing one is only reported."""

import json, os, pathlib, shutil, struct, subprocess, sys

SUMMARY = "Program with graphics and command-line program of Eigenkleid"
LICENSE = "MPL-2.0"
# The name of the package before 0.2.0.
OLD = "eigenrab"
# The program opens these by name, so its header does not have them.
OPENED = ["libvulkan.so.1", "libxkbcommon.so.0", "libxkbcommon-x11.so.0", "libwayland-client.so.0", "libX11.so.6",
          "libX11-xcb.so.1", "libXcursor.so.1", "libXi.so.6"]
# The names of the Debian packages with the libraries.
DEBIAN = {
    "libc.so.6": "libc6", "libm.so.6": "libc6", "libgcc_s.so.1": "libgcc-s1", "libstdc++.so.6": "libstdc++6",
    "libz.so.1": "zlib1g", "libsz.so.2": "libsz2", "libgomp.so.1": "libgomp1", "libfontconfig.so.1": "libfontconfig1",
    "libvulkan.so.1": "libvulkan1", "libxkbcommon.so.0": "libxkbcommon0", "libxkbcommon-x11.so.0": "libxkbcommon-x11-0",
    "libwayland-client.so.0": "libwayland-client0", "libX11.so.6": "libx11-6", "libX11-xcb.so.1": "libx11-xcb1",
    "libXcursor.so.1": "libxcursor1", "libXi.so.6": "libxi6",
}  # fmt: skip
# The version of GCC that added a version of its C++ library.
GCC = {"GLIBCXX_3.4.29": 11, "GLIBCXX_3.4.30": 12, "GLIBCXX_3.4.31": 13, "GLIBCXX_3.4.32": 13, "GLIBCXX_3.4.33": 14,
       "GLIBCXX_3.4.34": 15, "CXXABI_1.3.13": 12, "CXXABI_1.3.14": 13, "CXXABI_1.3.15": 14, "CXXABI_1.3.16": 15}
TOOLS = {"deb": "cargo-deb", "rpm": "cargo-generate-rpm"}


def libraries(data):
    """The libraries in the header of a program with 64 bits, and the versions of their symbols."""
    if data[:6] != b"\x7fELF\x02\x01":
        sys.exit("linux.py: the program is not a 64-bit ELF file")
    start, count = struct.unpack_from("<Q", data, 40)[0], struct.unpack_from("<H", data, 60)[0]
    sections = [struct.unpack_from("<IIQQQQIIQQ", data, start + 64 * k) for k in range(count)]
    found = {}
    for _, kind, _, _, at, size, link, entries, _, _ in sections:
        text = lambda k: data[sections[link][4] + k : data.index(b"\0", sections[link][4] + k)].decode()
        if kind == 6:  # the dynamic section
            for k in range(at, at + size, 16):
                tag, value = struct.unpack_from("<qQ", data, k)
                if tag == 1:
                    found.setdefault(text(value), [])
        if kind == 0x6FFFFFFE:  # the needed versions
            for _ in range(entries):
                _, number, name, first, following = struct.unpack_from("<HHIII", data, at)
                k = at + first
                for _ in range(number):
                    _, _, _, version, step = struct.unpack_from("<IHHII", data, k)
                    found.setdefault(text(name), []).append(text(version))
                    k += step
                at += following
    return {name: v for name, v in found.items() if not name.startswith("ld-linux")}


def newest(versions, prefix):
    numbers = [v[len(prefix) :] for v in versions if v.startswith(prefix)]
    return max((n for n in numbers if n[0].isdigit()), key=lambda n: [int(k) for k in n.split(".")], default=None)


def debian(needed):
    """The dependencies of a .deb; the versions are at least those of the build computer that the program uses."""
    c = newest(needed.get("libc.so.6", []) + needed.get("libm.so.6", []), "GLIBC_")
    known = [n for v in needed.get("libstdc++.so.6", []) if (n := GCC.get(v))]
    least = {"libc6": c, "libstdc++6": max(known, default=None)}
    names = []
    for library in [*needed, *OPENED]:
        if library not in DEBIAN:
            sys.exit(f"linux.py: the Debian package with {library} is not known; add it to DEBIAN")
        if DEBIAN[library] not in names:
            names.append(DEBIAN[library])
    return ", ".join([n + (f" (>= {least[n]})" if least.get(n) else "") for n in names] + ["hicolor-icon-theme"])


def rpm(needed):
    names = [f"{name}({v})(64bit)" for name, versions in needed.items() for v in sorted(versions)]
    names += [f"{name}()(64bit)" for name in [*needed, *OPENED]]
    return {**dict.fromkeys(names, "*"), "hicolor-icon-theme": "*"}


def toml(value):
    if isinstance(value, dict):
        return "{ " + ", ".join(f"{json.dumps(k)} = {toml(v)}" for k, v in value.items()) + " }"
    if isinstance(value, list):
        return "[" + ", ".join(map(toml, value)) + "]"
    return json.dumps(value, ensure_ascii=False)


def main(source, version, machine, out):
    source, out = pathlib.Path(source).resolve(), pathlib.Path(out).resolve()
    work = out / f"eigenkreide-{version}-linux"
    shutil.rmtree(work, ignore_errors=True)
    shutil.copytree(source, work / "usr", symlinks=True, ignore=shutil.ignore_patterns("README.md", "LICENSE"))
    links = {f.name: os.readlink(f) for f in sorted((work / "usr/bin").iterdir()) if f.is_symlink()}
    needed = {}
    for program in (f for f in (work / "usr/bin").iterdir() if f.name not in links):
        if sys.platform == "linux":
            subprocess.run(["strip", program], check=True)
        for name, versions in libraries(program.read_bytes()).items():
            needed[name] = sorted({*needed.get(name, []), *versions})
    # The tool for the .rpm cannot make links, so there the short names are scripts.
    (work / "short").mkdir()
    for name, target in links.items():
        (work / "short" / name).write_text(f'#!/bin/sh\nexec /usr/bin/{target} "$@"\n')
    maintainer = os.environ.get("MAINTAINER") or "Eigenkreide <unknown@localhost>"
    (work / "copyright.txt").write_text(
        f"Eigenkreide\n\nLicense: {LICENSE}\n\nThe text and the license notices of the parts from other authors are in\n"
        "/usr/share/doc/eigenkreide/THIRD-PARTY-NOTICES.txt.\n"
    )
    files = sorted(f.relative_to(work) for f in (work / "usr").rglob("*") if f.is_file() and not f.is_symlink())
    # The tool cannot name folders in an .rpm, so a script removes those of this package, the deepest first.
    own = [f"/{f.relative_to(work)}" for f in sorted((work / "usr/share").glob("**/eigenkreide/**/"), reverse=True)]
    own += ["/usr/lib/eigenkleid", "/usr/include/Eigenkleid/mex", "/usr/include/Eigenkleid"]
    text = lambda f: f.parts[1:3] in (("share", "doc"), ("share", "man"))
    mode = lambda f: "755" if f.parts[1] == "bin" else "644"
    parts = {
        "package": {"name": "eigenkreide", "version": version, "edition": "2021", "description": SUMMARY, "publish": False},
        "workspace": {},
        "package.metadata.deb": {
            "maintainer": maintainer,
            "copyright": "the authors of Eigenkreide",
            "license-file": ["copyright.txt", "0"],
            "extended-description": "A window for programs in the language of Eigenkleid (eigenkreide or ekg): prompt, "
            "editor, variables and figures. The program eigenkleid or ek runs them in a terminal.",
            "section": "math",
            "priority": "optional",
            "depends": debian(needed),
            "replaces": f"{OLD} (<< 0.2.0)",
            "conflicts": f"{OLD} (<< 0.2.0)",
            "provides": OLD,
            "recommends": "mesa-vulkan-drivers | vulkan-icd, xdg-desktop-portal | zenity",
            "assets": [[str(f), str(f), mode(f)] for f in files]
            + [{"dest": f"usr/bin/{name}", "link_name": target} for name, target in links.items()],
        },
        "package.metadata.generate-rpm": {
            "license": LICENSE,
            "summary": SUMMARY,
            "require-sh": True,
            "requires": rpm(needed),
            "obsoletes": {OLD: "< 0.2.0"},
            "provides": {OLD: f"= {version}"},
            "recommends": {"mesa-vulkan-drivers": "*", "xdg-desktop-portal": "*"},
            "assets": [
                {"source": str(f), "dest": f"/{f}", "mode": mode(f), "doc": text(f)} for f in files
            ]
            + [{"source": f"short/{name}", "dest": f"/usr/bin/{name}", "mode": "755"} for name in links],
            "post_uninstall_script": f'if [ "$1" = 0 ]; then\n  rmdir {" ".join(own)} 2>/dev/null || :\nfi\n',
        },
    }
    lines = []
    for name, table in parts.items():
        lines += [f"[{name}]", *(f"{json.dumps(k)} = {toml(v)}" for k, v in table.items()), ""]
    (work / "Cargo.toml").write_text("\n".join(lines))
    (work / "src").mkdir()
    (work / "src/main.rs").write_text("fn main() {}\n")
    target = f"{machine}-unknown-linux-gnu"
    commands = {
        "deb": ["deb", "--no-build", "--no-strip", "--target", target, "-o", str(out)],
        "rpm": ["generate-rpm", "--auto-req", "disabled", "--arch", machine, "-o", str(out)],
    }
    path = os.pathsep.join([os.environ.get("PATH", ""), str(pathlib.Path.home() / ".cargo/bin")])
    environment = {k: v for k, v in os.environ.items() if k != "CARGO_BUILD_TARGET"}
    environment |= {"PATH": path, "CARGO_TARGET_DIR": str(work / "target")}
    made, missing, failed = [], [], []
    for kind, tool in TOOLS.items():
        if not shutil.which(tool, path=path):
            missing.append(f"  .{kind}: to make it, run: cargo install --locked {tool}")
            continue
        before = {p: p.stat().st_mtime_ns for p in out.glob(f"*.{kind}")}
        if subprocess.run(["cargo", *commands[kind]], cwd=work, env=environment).returncode:
            failed.append(f"  .{kind}: {tool} failed")
        made += [f"  {p}" for p in out.glob(f"*.{kind}") if before.get(p) != p.stat().st_mtime_ns]
    print("Packages for Linux:", *made, sep="\n") if made else None
    print("Not made:", *missing, *failed, sep="\n") if missing or failed else None
    if failed:
        sys.exit(1)
    shutil.rmtree(work)


main(*sys.argv[1:])
