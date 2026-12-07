#!/usr/bin/env bash
# Runs inside the image of scripts/linux-build.Containerfile; started by scripts/linux-build.sh, not by hand.
# Reads `git archive HEAD` on stdin, builds the AppImage, deb and rpm, checks them and copies them to /out.
set -euo pipefail

glibc_floor="${GLIBC_FLOOR:?}"

fail() {
  printf 'FAIL: %s\n' "$1" >&2
  exit 1
}

mkdir /src
tar -x -C /src
cd /src
npm ci --no-audit --no-fund

# The bundler takes AppRun, linuxdeploy and the AppImage plugin from its tool folder and downloads, unchecked, only
# what is missing there. The image holds copies checked by SHA-256 (scripts/linux-build.Containerfile). Copies, since
# the bundler changes linuxdeploy in place.
tools=/opt/appimage-tools
tool_cache="${XDG_CACHE_HOME:-$HOME/.cache}/tauri"
pinned_cli="$(cat "$tools/tauri-cli-version")"
locked_cli="$(node -p 'require("./node_modules/@tauri-apps/cli/package.json").version')"
[ "$locked_cli" = "$pinned_cli" ] ||
  fail "@tauri-apps/cli is $locked_cli but the AppImage tools in the image are those of $pinned_cli; see scripts/linux-build.Containerfile"
[ ! -e "$tool_cache" ] || fail "$tool_cache exists before the build"
mkdir -p "$tool_cache"
install -m 0770 "$tools"/AppRun-x86_64 "$tools"/linuxdeploy-*-x86_64.AppImage \
  "$tools"/linuxdeploy-plugin-appimage.AppImage "$tool_cache/"

build_log="$(mktemp)"
npm run tauri build -- --bundles appimage,deb,rpm -- --locked </dev/null 2>&1 | tee "$build_log"
! grep -E 'Downloading +https?://' "$build_log" ||
  fail "the build downloaded a tool the image should hold"
expected_tools="$(cd "$tools" && ls AppRun-x86_64 linuxdeploy-*-x86_64.AppImage linuxdeploy-plugin-appimage.AppImage \
  && printf '%s\n' linuxdeploy-plugin-gstreamer.sh linuxdeploy-plugin-gtk.sh)"
[ "$(ls -A "$tool_cache" | sort)" = "$(printf '%s\n' "$expected_tools" | sort)" ] ||
  fail "the bundler's tool folder holds $(ls -A "$tool_cache" | tr '\n' ' ')instead of the pinned tools and the two plugin scripts"
cmp -s "$tools/AppRun-x86_64" "$tool_cache/AppRun-x86_64" &&
  cmp -s "$tools/linuxdeploy-plugin-appimage.AppImage" "$tool_cache/linuxdeploy-plugin-appimage.AppImage" ||
  fail "a pinned AppImage tool changed during the build"

bundle="src-tauri/target/release/bundle"
appdir="$bundle/appimage/Riggverk.AppDir"
# The bundler hides the plugin's output, so the log cannot show which runtime appimagetool took. An AppImage is the
# runtime followed by the file system image, so it must start with the pinned one. appimagetool writes the image's MD5
# into the runtime's .digest_md5 section: bytes within one span of 16 that are zero in the pinned file may differ.
runtime="$tools/runtime-x86_64"
runtime_diff="$(mktemp)"
status=0
cmp -l -n "$(stat -c %s "$runtime")" "$runtime" "$bundle"/appimage/*.AppImage >"$runtime_diff" || status=$?
[ "$status" -le 1 ] || fail "could not compare the AppImage with the pinned runtime"
awk 'NR == 1 { first = $1 } $2 != 0 || $1 - first > 15 { bad = 1 } END { exit bad }' "$runtime_diff" ||
  fail "the AppImage does not start with the runtime of scripts/linux-build.Containerfile"

needed="$(objdump -T src-tauri/target/release/riggverk | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -n 1)"
[ "$(printf '%s\n%s\n' "$needed" "$glibc_floor" | sort -V | tail -n 1)" = "$glibc_floor" ] ||
  fail "the binary needs glibc $needed, newer than $glibc_floor"
printf '  binary needs glibc %s (floor %s)\n' "$needed" "$glibc_floor"

cp "$bundle"/appimage/*.AppImage "$bundle"/deb/*.deb "$bundle"/rpm/*.rpm /out/
