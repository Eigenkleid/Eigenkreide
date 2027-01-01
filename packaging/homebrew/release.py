#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""release.py --check          compares the pinned sources in the formula with those of vendor/Eigenkleid
release.py --pins           writes them into the formula again
release.py <tag> <tag of Eigenkleid>
                            writes the version into the formula, does the checks of Homebrew and installs it;
                            both repositories must have their tags"""

import hashlib, os, pathlib, re, shutil, subprocess, sys, urllib.request

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
FORMULA = ROOT / "Formula/eigenkreide.rb"
TAP = "eigenkleid/eigenkreide"
LIBRARY = "vendor/Eigenkleid"
GITHUB = "https://github.com/Eigenkleid"
# The others are formulas of Homebrew, or not in the build.
NAMES = ["eigen", "stb", "isocline"]


def sha256(url):
    print("Download:", url)
    with urllib.request.urlopen(url) as answer:
        return hashlib.sha256(answer.read()).hexdigest()


def pinned():
    """The address and the checksum, or None, of each source in the CMake file of Eigenkleid."""
    text = (ROOT / LIBRARY / "CMakeLists.txt").read_text()
    values = dict(re.findall(r'set\((EIGENKLEID_\w+) "?([\w.]+)"?', text))
    found = {}
    for name, body in re.findall(r"FetchContent_Declare\((\w+)\s(.*?)\)\n", text, re.S):
        url = re.sub(r"\$\{(\w+)\}", lambda m: values[m[1]], re.search(r"URL (\S+)", body)[1])
        total = re.search(r"URL_HASH SHA256=(\w+)", body)
        found[name] = (url, total and total[1])
    return {n: found[n] for n in NAMES}


def in_formula():
    return {n: (u, h) for n, u, h in re.findall(r'resource "(\w+)" do\s+url "(.*?)"\s+sha256 "(\w+)"', FORMULA.read_text())}


def resource(name, url, total, space="  "):
    return f'{space}resource "{name}" do\n{space}  url "{url}"\n{space}  sha256 "{total}"\n{space}end\n'


def replace(start, end, new):
    text = FORMULA.read_text()
    a, b = text.index(start) + len(start), text.index(end)
    FORMULA.write_text(text[:a] + new + text[b:])


def check():
    have = in_formula()
    bad = [n for n, (url, total) in pinned().items() if have.get(n, ("", ""))[0] != url or total not in (None, have[n][1])]
    if bad:
        sys.exit(f"The formula has old sources of {', '.join(bad)}; run: python3 packaging/homebrew/release.py --pins")


def pins():
    have = in_formula()
    parts = []
    for name, (url, total) in pinned().items():
        old = have.get(name)
        parts.append(resource(name, url, total or (old[1] if old and old[0] == url else sha256(url))))
    replace("  # pins\n", "  # end of pins\n", "\n".join(parts))


def output(*command):
    return subprocess.run(command, cwd=ROOT, check=True, capture_output=True, text=True).stdout.strip()


def commit(address, tag):
    lines = output("git", "ls-remote", "--tags", address, f"refs/tags/{tag}", f"refs/tags/{tag}^{{}}").splitlines()
    if not lines:
        sys.exit(f"{address} has no tag {tag}")
    return lines[-1].split()[0]


def reason(point):
    """Why a point of the audit is left, where this script knows it."""
    for part, why in {
        "notable enough": "homebrew-core wants 225 stars, 90 forks or 90 watchers when an author submits, or 75, 30 or 30",
        "too new": "homebrew-core wants a repository that is 30 days old",
        "is not reachable": "Homebrew cannot open the address without a login",
        "not a valid Git URL": "Homebrew cannot open the address without a login",
    }.items():
        if part in point:
            return why
    return "correct this"


def brew(*command):
    print("brew", *command, flush=True)
    answer = subprocess.run(["brew", *command], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    print(answer.stdout, flush=True)
    return answer


def release(tag, library):
    check()
    own, other = commit(f"{GITHUB}/Eigenkreide.git", tag), commit(f"{GITHUB}/Eigenkleid.git", library)
    if own != output("git", "rev-parse", "HEAD") or output("git", "status", "--porcelain"):
        sys.exit(f"Check out the tag {tag} first, without other changes: git checkout {tag}")
    if output("git", "rev-parse", f"HEAD:{LIBRARY}") != other:
        sys.exit(f"The tag {library} of Eigenkleid is not the commit that {tag} of Eigenkreide uses")
    tap = pathlib.Path(output("brew", "--repository", TAP))
    if not tap.is_dir():
        sys.exit(f"First: brew tap {TAP} {GITHUB}/Eigenkreide.git")
    address = lambda name, t: f"{GITHUB}/{name}/archive/refs/tags/{t}.tar.gz"
    url, source = address("Eigenkreide", tag), address("Eigenkleid", library)
    new = f'\n  stable do\n    url "{url}"\n    sha256 "{sha256(url)}"\n\n{resource("eigenkleid", source, sha256(source), "    ")}  end\n'
    text = re.sub(r"\n  stable do\n.*?\n  end\n", "", FORMULA.read_text(), flags=re.S)
    FORMULA.write_text(re.sub(r'  head ".*\n', lambda m: m[0] + new, text, count=1))

    name, copy, failed = f"{TAP}/eigenkreide", tap / "Formula/eigenkreide.rb", []
    before = copy.read_bytes()
    shutil.copy(FORMULA, copy)
    try:
        brew("trust", "--formula", name)
        if brew("style", name).returncode:
            failed.append("style")
        audit = brew("audit", "--new", "--strict", "--online", "--formula", name)
        points = re.findall(r"^  \* (.*)", audit.stdout, re.M)
        if audit.returncode and not points:
            failed.append("audit")
        # A version does not replace one from --HEAD.
        if subprocess.run(["brew", "list", "--formula", name], capture_output=True).returncode == 0:
            os.environ["HOMEBREW_NO_AUTOREMOVE"] = "1"
            brew("uninstall", name)
        if brew("install", "--build-from-source", name).returncode:
            failed.append("install")
        elif brew("test", name).returncode:
            failed.append("test")
    finally:
        copy.write_bytes(before)
    print("Points of the audit that are left:" if points else "The audit has no points left.")
    for p in points:
        print(f"  {p}\n    -> {reason(p)}")
    if failed:
        sys.exit("Failed: " + ", ".join(failed))
    print(f"Commit {FORMULA.relative_to(ROOT)} on main. For homebrew-core, the same file goes to Formula/e/eigenkreide.rb there.")


if sys.argv[1:] == ["--check"]:
    check()
elif sys.argv[1:] == ["--pins"]:
    pins()
elif len(sys.argv) == 3 and not sys.argv[1].startswith("-"):
    release(*sys.argv[1:])
else:
    sys.exit(__doc__)
