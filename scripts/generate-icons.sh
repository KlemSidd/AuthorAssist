#!/usr/bin/env bash
# Regenerate every app icon from apps/desktop/src-tauri/icons/app-icon.svg,
# the one source. The Android adaptive-icon layers are derived from it: the
# background is its background square at full bleed (launchers apply their own
# mask), and the foreground is the rest of the art scaled to 0.62 around the
# center, inside the 66% safe zone every mask keeps. (Tauri's
# android_fg_scale has no effect on an SVG foreground.)
#
#   scripts/generate-icons.sh
#
# Desktop (Linux PNGs, Windows .ico and Square*Logo, macOS .icns), the 256 px
# Linux icon, the Android adaptive and legacy launcher icons, and the web
# favicon. iOS output is discarded (no iOS target).
set -euo pipefail
cd "$(dirname "$0")/.."
icons=apps/desktop/src-tauri/icons
res=apps/desktop/src-tauri/gen/android/app/src/main/res
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

src=$icons/app-icon.svg
node - "$src" "$tmp" <<'JS'
const fs = require("fs");
const [src, out] = process.argv.slice(2);
const svg = fs.readFileSync(src, "utf8");
const rect = svg.match(/^\s*<rect width="1024" height="1024" rx="\d+" fill="url\(#bg\)"\/>\n/m);
if (!rect) throw new Error(`${src}: no background <rect ... fill="url(#bg)"/> line`);
const [before, after] = [svg.slice(0, rect.index), svg.slice(rect.index + rect[0].length)];
fs.writeFileSync(`${out}/bg.svg`, before + rect[0].replace(/ rx="\d+"/, "") + "</svg>\n");
fs.writeFileSync(
  `${out}/fg.svg`,
  before + '  <g transform="translate(512 512) scale(0.62) translate(-512 -512)">\n' +
    after.replace(/<\/svg>\s*$/, "  </g>\n</svg>\n"),
);
fs.writeFileSync(
  `${out}/app-icon.json`,
  JSON.stringify({ default: `${process.cwd()}/${src}`, bg_color: "#1d2846", android_bg: "bg.svg", android_fg: "fg.svg" }, null, 2),
);
JS
run_icon() { # Tauri logs every file it writes; show the log only on failure.
  if ! (cd apps/desktop && npx --no-install tauri icon "$@") >"$tmp/log" 2>&1; then
    cat "$tmp/log" >&2
    exit 1
  fi
}
run_icon "$tmp/app-icon.json" -o "$tmp/all"
run_icon src-tauri/icons/app-icon.svg -o "$tmp/256" -p 256

cp "$tmp"/all/*.png "$tmp/all/icon.ico" "$tmp/all/icon.icns" "$icons/"
cp "$tmp/256/256x256.png" "$icons/256x256.png"
cp -r "$tmp/all/android/." "$res/"
# The Tauri template's vector launcher layers are replaced by the mipmaps above.
rm -f "$res/drawable/ic_launcher_background.xml" "$res/drawable-v24/ic_launcher_foreground.xml"
rmdir "$res/drawable-v24" "$res/drawable" 2>/dev/null || true
cp "$icons/128x128.png" apps/desktop/public/favicon.png
chmod go-w "$icons"/* apps/desktop/public/favicon.png
echo "icons regenerated from $icons/app-icon.svg"
