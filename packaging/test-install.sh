#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# test-install.sh [folder]: installs into a temporary folder, or takes an installation, and starts ek and ekg there.
set -eu
# The name is short, because the path of a socket has a limit.
work=$(mktemp -d /tmp/ek.XXXXXX)
work=$(cd "$work" && pwd -P)
child=
end() { [ -z "$child" ] || kill "$child" 2> /dev/null || :; rm -rf "${work:?}"; }
trap end EXIT
trap 'exit 1' INT TERM
fail() { echo "test-install: $1" >&2; exit 1; }
is() { [ "$2" = "$3" ] || fail "$1 is '$2' and not '$3'"; }

if [ $# = 0 ]; then
  root=$work/prefix
  ${MAKE:-make} tree PREFIX="$root" > /dev/null
  ${MAKE:-make} tree PREFIX="$root" > /dev/null || fail "a second installation in the same folder does not work"
else
  root=$(cd "$1" && pwd -P)
fi
# A home folder with a settings file, so that neither program asks a question.
mkdir -p "$work/home/.eigenkleid/workbenches/default" "$work/links"
echo "prompt = 'test> '" > "$work/home/.eigenkleid/config"
export HOME="$work/home"
unset EIGENKLEID_CONFIG EIGENKLEID_PREFDIR EIGENKLEID_HISTORY EIGENKLEID_WORKERS || :

if [ -d "$root/Contents" ]; then
  ek=$root/Contents/Resources/bin/ek ekg=$root/Contents/MacOS/eigenkreide
  folders="$root/Contents/Resources/lib/eigenkleid $root/Contents/Resources/eigenkleid-root"
  codesign --verify --deep --strict "$root" || fail "the signature is not correct"
else
  ek=$root/bin/ek ekg=$root/bin/ekg
  folders="$root/lib/eigenkleid $root/share/eigenkreide/eigenkleid-root"
fi
# A link in a different folder must find the same files.
ln -s "$ek" "$work/links/ek"
ln -s "$ekg" "$work/links/ekg"
for p in "$ek" "$work/links/ek"; do
  is "the result of $p" "$("$p" -e 'fprintf("%d", 1+1)')" 2
  is "matlabroot of $p" "$("$p" -e 'disp(matlabroot)')" "${folders% *}"
  is "prefdir of $p" "$("$p" -e 'disp(prefdir)')" "$work/home/.eigenkleid"
done
cat > "$work/twice.c" <<'C'
#include "mex.h"
void mexFunction(int nl, mxArray *l[], int nr, const mxArray *r[]) { l[0] = mxCreateDoubleScalar(2 * mxGetScalar(r[0])); }
C
is "a MEX file of $ek" "$(cd "$work" && "$ek" -e 'mex twice.c; fprintf("%d", twice(21))' | tail -c 2)" 42
case $("$ekg" --help) in "usage: eigenkreide"*) ;; *) fail "ekg --help gives no help" ;; esac
case $("$ekg" --version) in "eigenkreide "[0-9]*) ;; *) fail "ekg --version gives no version" ;; esac

if [ "$(uname)" != Darwin ] && [ -z "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
  echo "test-install: passed, but without a display ekg did not open a window"
  exit 0
fi
for p in "$ekg" "$work/links/ekg"; do
  out=$work/out.txt
  echo none > "$out"
  "$p" --new --no-mcp -r "f = fopen('$out', 'w'); fprintf(f, '%s\n%s\n', matlabroot, prefdir); fclose(f); exit" &
  child=$!
  # The window can need some time, but it must end.
  n=0
  while kill -0 $child 2> /dev/null; do
    n=$((n + 1))
    [ $n -lt 300 ] || fail "$p does not end"
    sleep 0.1
  done
  child=
  is "matlabroot and prefdir of $p" "$(cat "$out")" "$(printf '%s\n%s' "${folders#* }" "$work/home/.eigenkleid")"
done
echo "test-install: passed"
