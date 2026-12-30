#!/bin/sh
# scripts/notices.py's own rules, over a made-up set of packages in a checkout
# of its own: a stand-in cargo says which are built and where their files are,
# so nothing here needs a package of footplate's, cargo or the network. Which
# files are texts, which text a package without one takes, equal texts given
# once, and a package with none at all stopping the script with nothing
# written. The real packages are held by `notices.py --check`, which the gate
# runs (.yardr/test).
set -eu

script_dir=$(CDPATH='' cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
cleanup() {
    rm -rf "${tmp:?}"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

fail() {
    echo "test-notices.sh: $1" >&2
    exit 1
}

command -v python3 >/dev/null 2>&1 || {
    echo "test-notices.sh: requires python3" >&2
    exit 77
}

tree=$tmp/checkout
packages=$tmp/packages
mkdir -p "$tree/scripts" "$tree/assets/licenses" "$tmp/bin" "$packages"
cp "$script_dir/notices.py" "$tree/scripts/"
# A checkout on Windows ends its lines with CR LF.
printf 'footplate\r\nCopyright 2026 A Person\r\n' >"$tree/NOTICE"
printf '[toolchain]\nchannel = "1.2.3"\n' >"$tree/rust-toolchain.toml"
printf '\nTHE APACHE TEXT\n' >"$tree/assets/licenses/Apache-2.0.txt"
printf 'THE SEAHASH TEXT, FROM ITS PROJECT\n' >"$tree/assets/licenses/seahash.txt"

# package <name> <version> <licence> [<licence file>]: a package that is built,
# in a folder of its own, to which text <file> <line> adds a file of one line.
package() {
    mkdir -p "$packages/$1-$2"
    echo "$1|$2|$3|${4:-}" >>"$packages/list"
    here=$packages/$1-$2
}
text() {
    mkdir -p "$(dirname "$here/$1")"
    printf '%s\r\n' "$2" >"$here/$1"
}

package footplate 0.1.0 FSL-1.1-ALv2
text LICENSE "FOOTPLATE'S OWN LICENCE"
# A file at the root, one in a folder below, and neither code nor a picture that
# only shares a name, nor what stands in a folder of tests, examples or benches.
package root 1.0.0 MIT
text LICENSE "MIT TEXT ROOT"
text third/NOTICE "A NESTED NOTICE"
text tests/LICENSE "A TEST'S LICENCE"
text examples/COPYING "AN EXAMPLE'S LICENCE"
text benches/NOTICE "A BENCH'S NOTICE"
text src/copying.rs "RUST CODE"
text icons/copyright.svg "A PICTURE"
# The same text but for its white space.
package zed 2.0.0 MIT
text LICENSE-MIT "  MIT   TEXT ROOT  "
# No text of its own, and a licence that offers Apache-2.0.
package apache 0.1.0 "MIT OR Apache-2.0"
# No text of its own: the project's, from assets/licenses.
package seahash 4.1.0 MIT
# A notice is no licence, so the Apache text goes with it.
package noticed 1.0.0 Apache-2.0
text NOTICE "THE NOTICED PROJECT"
# A licence below the root is of something carried, and not the package's own,
# also in a folder named for licences.
package nestedonly 1.0.0 MIT/Apache-2.0
text licenses/vendored/LICENSE "OF WHAT IS VENDORED"
# The file the FreeType licence points to.
package freetype-sys 0.1.0 MIT
text LICENSE "A FREETYPE WRAPPER"
text freetype2/LICENSE.TXT "SEE DOCS"
text freetype2/docs/FTL.TXT "THE FREETYPE LICENSE"
# A package may name a file and no licence, or, from elsewhere than crates.io,
# state nothing.
package filed 1.0.0 "" LICENSE-ITS-OWN
text LICENSE-ITS-OWN "ITS OWN TERMS"
package unstated 1.0.0 ""
text LICENSE "UNSTATED TERMS"

cat >"$tmp/bin/cargo" <<'EOF'
#!/usr/bin/env python3
import json, os, sys

folder = os.environ["PACKAGES"]
with open(os.path.join(folder, "list"), encoding="utf-8") as f:
    rows = [line.split("|") for line in f.read().splitlines()]
if sys.argv[1] == "tree":
    for name, version, *_ in rows:
        print(f"{name} v{version}")
    print(f"{rows[0][0]} v{rows[0][1]} (*)")
else:
    print(json.dumps({"packages": [
        {"name": name, "version": version, "license": licence or None, "license_file": named or None,
         "manifest_path": os.path.join(folder, f"{name}-{version}", "Cargo.toml")}
        for name, version, licence, named in rows]}))
EOF
chmod +x "$tmp/bin/cargo"

# notices <args>: the script of the made-up checkout, over its packages.
notices() {
    env PATH="$tmp/bin:$PATH" PACKAGES="$packages" python3 -I "$tree/scripts/notices.py" "$@"
}
notices x86_64-unknown-linux-gnu "$tmp/out" || fail "the script failed over the made-up packages"
out=$tmp/out

printf 'footplate\nCopyright 2026 A Person\n' >"$tmp/head"
head -n 2 "$out" | cmp -s - "$tmp/head" || fail "it does not begin with NOTICE: $(head -n 2 "$out")"
! grep -q "$(printf '\r')" "$out" || fail "a line ends in CR LF"

listed() {
    grep -q -x -F -- "$1" "$out" || fail "no line [$1] in: $(cat "$out")"
}
listed "Rust standard library 1.2.3, MIT OR Apache-2.0, https://github.com/rust-lang/rust"
listed "root 1.0.0, MIT, https://crates.io/crates/root/1.0.0"
listed "seahash 4.1.0, MIT, https://crates.io/crates/seahash/4.1.0"
listed "filed 1.0.0, in its file LICENSE-ITS-OWN, https://crates.io/crates/filed/1.0.0"
listed "unstated 1.0.0, no licence stated, https://crates.io/crates/unstated/1.0.0"
listed "apache 0.1.0, MIT OR Apache-2.0, https://crates.io/crates/apache/0.1.0 (ships no licence file: the Apache-2.0 text below)"
listed "nestedonly 1.0.0, MIT/Apache-2.0, https://crates.io/crates/nestedonly/1.0.0 (ships no licence file: the Apache-2.0 text below)"
listed "noticed 1.0.0, Apache-2.0, https://crates.io/crates/noticed/1.0.0 (ships no licence file: the Apache-2.0 text below)"
! grep -q '^footplate 0\.1\.0' "$out" || fail "footplate is listed among what is built into it"

for absent in "FOOTPLATE'S OWN" "A TEST'S" "AN EXAMPLE'S" "A BENCH'S" "RUST CODE" "A PICTURE"; do
    ! grep -q -F -- "$absent" "$out" || fail "the NOTICE holds [$absent]"
done

# for_of <text>: the packages of the block that holds the line.
for_of() {
    awk -v want="$1" '
        /^For:$/ { list = ""; in_for = 1; next }
        in_for && /^  / { list = list substr($0, 3) ";"; next }
        in_for { in_for = 0 }
        index($0, want) { print list; exit }
    ' "$out"
}
# given <text> <packages>: the text is given once, for those packages.
given() {
    [ "$(grep -c -F -- "$1" "$out")" = 1 ] || fail "[$1] is not given once: $(cat "$out")"
    [ "$(for_of "$1")" = "$2" ] || fail "[$1] is for [$(for_of "$1")], not [$2]"
}
given "MIT TEXT ROOT" "root 1.0.0;zed 2.0.0;"
given "A NESTED NOTICE" "root 1.0.0;"
given "THE APACHE TEXT" "Rust standard library 1.2.3;apache 0.1.0;nestedonly 1.0.0;noticed 1.0.0;"
given "THE NOTICED PROJECT" "noticed 1.0.0;"
given "OF WHAT IS VENDORED" "nestedonly 1.0.0;"
given "THE SEAHASH TEXT, FROM ITS PROJECT" "seahash 4.1.0;"
given "THE FREETYPE LICENSE" "freetype-sys 0.1.0;"
given "SEE DOCS" "freetype-sys 0.1.0;"

# The same commit gives the same bytes.
notices x86_64-unknown-linux-gnu "$tmp/again" || fail "a second run failed"
cmp -s "$out" "$tmp/again" || fail "two runs gave other bytes"

# --check does the five targets, and writes nothing.
before=$(find "$tree" | sort)
said=$(notices --check) || fail "--check failed: $said"
[ "$(printf '%s\n' "$said" | wc -l | tr -d ' ')" = 5 ] || fail "--check said: $said"
case "$said" in
    *"x86_64-pc-windows-msvc: 9 packages, "*) ;;
    *) fail "--check did not count the packages of each target: $said" ;;
esac
[ "$(find "$tree" | sort)" = "$before" ] || fail "--check wrote something"

# A package with no text, and no Apache-2.0 or project's text to take, stops
# the script, which names each, and writes nothing. A licence that asks for
# Apache-2.0 and another does not offer it alone.
package nothing 0.0.1 MIT
package both 0.0.2 "Unicode-3.0 AND (MIT OR Apache-2.0)"
if err=$(notices x86_64-unknown-linux-gnu "$tmp/refused" 2>&1); then
    fail "a package with no licence text was passed: $err"
fi
for held in "no licence text" "nothing 0.0.1 (MIT)" "both 0.0.2 (Unicode-3.0 AND (MIT OR Apache-2.0))"; do
    case "$err" in
        *"$held"*) ;;
        *) fail "it did not say [$held]: $err" ;;
    esac
done
[ ! -e "$tmp/refused" ] || fail "a refused NOTICE was written"
if notices --check >/dev/null 2>&1; then
    fail "--check passed a package with no licence text"
fi

# Called any other way, the usage.
if err=$(notices 2>&1); then
    fail "no arguments passed"
fi
case "$err" in
    *"usage: scripts/notices.py <triple> <out> | --check"*) ;;
    *) fail "no arguments said: $err" ;;
esac

echo "test-notices.sh: pass"
