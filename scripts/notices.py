#!/usr/bin/env python3
"""scripts/notices.py <triple> <out>    the NOTICE of a release for one target
scripts/notices.py --check            the same for every target, writing nothing

A release's NOTICE is the repository's NOTICE as it stands, then a line for
each package built into the program of that target (cargo tree: the normal
dependencies and no proc macros), then each different licence text once, with
the packages it is for. Standard library only, run with `python3 -I`; it reads
what `cargo tree`, `cargo metadata` and the package sources cargo has say. The
same commit gives the same bytes: the order is sorted, and lines end in LF on
every system.

A package's texts are the files of its folder whose names start as TEXT_NAMES
have it. One with no licence file of its own at its root takes the Apache-2.0
text where its licence offers it, else its project's text from assets/licenses
(FROM_PROJECT), and with neither the script stops and names it.
"""
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEXTS = ROOT / "assets" / "licenses"
APACHE = "Apache-2.0.txt"
# The programs a release holds.
TARGETS = (
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "aarch64-unknown-linux-gnu",
    "x86_64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
)
# A licence or a notice, at a package's root or in a folder below it, but not in
# a folder of its tests. A file may only share a name, for what it does:
# objc2-foundation's src/copying.rs, gpui-kit-assets' copyright.svg.
TEXT_NAMES = ("license", "licence", "copying", "notice", "copyright", "unlicense")
NOT_TEXTS = (".rs", ".svg", ".png")
SKIPPED_FOLDERS = ("tests", "examples", "benches")
# What a package's own licence file is named: a notice or a copyright line is
# not a licence, and a licence below the root is of something the package
# carries (rquickjs-sys holds QuickJS's and not its own).
LICENCE_NAMES = ("license", "licence", "copying", "unlicense")
# A file another points to, which its name does not find.
ALSO = {"freetype-sys": ("freetype2/docs/FTL.TXT",)}
# The packages that ship no licence file and whose licence does not offer
# Apache-2.0, and their projects' own texts, copied unchanged into
# assets/licenses. The first lines of a row name the addresses they came from
# (assets/licenses/SOURCES.md says why those commits).
FROM_PROJECT = (
    # https://raw.githubusercontent.com/madsmtm/objc2/ee9a7ada2131f5944b8750428e265c15632f2a19/LICENSE-MIT.txt
    # https://raw.githubusercontent.com/madsmtm/objc2/e282618be4c3a3b9542957e0c8540e9588472ce8/LICENSE.txt
    (("objc2.txt", "objc2-older.txt"),
     ("block2", "objc-sys", "objc2", "objc2-app-kit", "objc2-encode", "objc2-foundation")),
    # https://raw.githubusercontent.com/harfbuzz/harfrust/efdae3142ab76a2f1524d72cff9e3dfdc5afd7ca/LICENSE
    (("harfrust.txt",), ("harfrust",)),
    # https://raw.githubusercontent.com/sarah-quinones/pulp/5eb07fd7b68edf0a5e19f71737d315f72a510295/LICENSE
    (("pulp.txt",), ("pulp-wasm-simd-flag",)),
    # https://raw.githubusercontent.com/longbridge/rust-i18n/5f3ea5ba03395f2f2908e3587e01788cfdfd3555/LICENSE
    (("rust-i18n.txt",), ("rust-i18n-support",)),
    # https://gitlab.redox-os.org/redox-os/seahash/-/raw/3088c5c912b70b586d27bf553fbe964e025a2c89/LICENSE
    (("seahash.txt",), ("seahash",)),
    # https://raw.githubusercontent.com/DioxusLabs/taffy/0064bd54cbe38bf1d8bcd6ec6ab0704d45fb048a/LICENSE
    (("taffy.txt",), ("taffy",)),
    # https://raw.githubusercontent.com/wravery/webview2-rs/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE
    (("webview2-rs.txt",), ("webview2-com", "webview2-com-sys")),
    # https://raw.githubusercontent.com/Riey/xim-rs/65f77e44524ba487285a63aac4080faf2c05b4ed/LICENSE
    (("xim-rs.txt",), ("xim-ctext", "xim-parser")),
    # https://raw.githubusercontent.com/DelSkayn/rquickjs/65683b3eb73a1818287357ddf2c3fddd23d281d4/LICENSE
    (("rquickjs.txt",), ("rquickjs-core", "rquickjs-sys")),
)
# The standard library is in every program and in no Cargo.lock.
STD = ("Rust standard library", "MIT OR Apache-2.0", "https://github.com/rust-lang/rust")


def stop(said):
    sys.exit("notices.py: " + said)


def read(path):
    """A file's text; CR LF is read as LF, on every system."""
    try:
        with open(path, encoding="utf-8-sig") as f:
            return f.read()
    except UnicodeDecodeError:
        stop(f"{path} is not UTF-8")


def cargo(*args):
    """What cargo says, run in the checkout, whose rust-toolchain.toml picks it."""
    run = subprocess.run(("cargo",) + args, cwd=ROOT, stdout=subprocess.PIPE, encoding="utf-8")
    if run.returncode:
        stop(f"cargo {args[0]} failed")
    return run.stdout


def built(triple):
    """(name, version, licence, folder) of each package built into the program
    for triple, sorted, but footplate, whose words NOTICE is."""
    tree = cargo("tree", "--locked", "--target", triple, "-e", "normal,no-proc-macro",
                 "--prefix", "none", "--format", "{p}")
    wanted = {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    said = cargo("metadata", "--locked", "--format-version", "1", "--filter-platform", triple)
    known = {(p["name"], "v" + p["version"]): p for p in json.loads(said)["packages"]}
    return sorted(
        (p["name"], p["version"], stated(p), os.path.dirname(p["manifest_path"]))
        for p in (known[key] for key in wanted)
        if p["name"] != "footplate"
    )


def stated(package):
    """The licence as the package states it. crates.io asks for one of the two
    fields; a package from elsewhere may state neither."""
    if package["license"]:
        return package["license"]
    named = package["license_file"]
    return f"in its file {named}" if named else "no licence stated"


def texts_of(folder):
    """The licence texts and notices of a package, as paths from its folder, sorted."""
    found = []
    for here, folders, files in os.walk(folder):
        folders[:] = [name for name in folders if name not in SKIPPED_FOLDERS]
        for name in files:
            lower = name.lower()
            if lower.startswith(TEXT_NAMES) and not lower.endswith(NOT_TEXTS):
                found.append(Path(here, name).relative_to(folder).as_posix())
    return sorted(found)


def own_licence(files):
    """Whether one of a package's files is its own licence, at its root."""
    return any("/" not in name and name.lower().startswith(LICENCE_NAMES) for name in files)


def offers_apache(licence):
    """Whether the licence lets the package be taken under Apache-2.0 alone."""
    choices = re.split(r"\s+OR\s+|/", licence)
    return " AND " not in licence and "Apache-2.0" in [c.strip(" ()") for c in choices]


def entries(triple):
    """(name, version, licence, address, note, texts) of the standard library
    and then each package of the program for triple. Stops, naming all of
    them, where packages have no text."""
    projects = {name: files for files, names in FROM_PROJECT for name in names}
    apache = read(TEXTS / APACHE)
    channel = re.search(r'^channel = "([^"]+)"', read(ROOT / "rust-toolchain.toml"), re.M)
    name, licence, address = STD
    found = [(name, channel.group(1), licence, address, "", [apache])]
    missing = []
    for name, version, licence, folder in built(triple):
        files = texts_of(folder)
        texts = [read(Path(folder, f)) for f in files + list(ALSO.get(name, ()))]
        note = ""
        if not own_licence(files):
            if offers_apache(licence):
                texts.append(apache)
                note = " (ships no licence file: the Apache-2.0 text below)"
            elif name in projects:
                texts += [read(TEXTS / f) for f in projects[name]]
            else:
                missing.append(f"  {name} {version} ({licence})")
                continue
        address = f"https://crates.io/crates/{name}/{version}"
        found.append((name, version, licence, address, note, texts))
    if missing:
        stop(f"no licence text for these packages of {triple} (docs/building.md says what to do):\n"
             + "\n".join(missing))
    return found


def notice(triple):
    """(the NOTICE for triple, how many packages it lists, how many texts)."""
    found = entries(triple)
    # A text with its white space made even: the text, and whom it is for.
    shared = {}
    for name, version, _, _, _, texts in found:
        for text in texts:
            _, packages = shared.setdefault(" ".join(text.split()), (text.strip("\n"), []))
            if f"{name} {version}" not in packages:
                packages.append(f"{name} {version}")
    double, single = "=" * 72, "-" * 72
    lines = ["", double, f"What is built into this program ({triple})", double, ""]
    lines += [f"{name} {version}, {licence}, {address}{note}"
              for name, version, licence, address, note, _ in found]
    lines += ["", double, "Licence texts", double]
    for text, packages in shared.values():
        lines += ["", single, "For:"] + [f"  {p}" for p in packages] + [single, "", text]
    # The standard library is listed, but is no package.
    return read(ROOT / "NOTICE") + "\n".join(lines) + "\n", len(found) - 1, len(shared)


def main(args):
    if args == ["--check"]:
        for triple in TARGETS:
            text, packages, texts = notice(triple)
            size = len(text.encode("utf-8"))
            print(f"notices.py: {triple}: {packages} packages, {texts} texts, {size} bytes")
    elif len(args) == 2:
        text = notice(args[0])[0]
        with open(args[1], "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
    else:
        print("usage: scripts/notices.py <triple> <out> | --check", file=sys.stderr)
        sys.exit(2)


if __name__ == "__main__":
    main(sys.argv[1:])
