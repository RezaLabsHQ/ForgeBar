#!/bin/sh
# Writes the texts that go into every package: dist/LICENSE.txt, which is LICENSE.md without
# heading marks, and dist/THIRD-PARTY-LICENSES.txt. Needs cargo-about.
set -eu
cd "$(dirname "$0")/.."
mkdir -p dist
sed 's/^##* //' LICENSE.md >dist/LICENSE.txt
out=dist/THIRD-PARTY-LICENSES.txt
"${CARGO_ABOUT:-cargo-about}" generate --locked --fail packaging/licenses.hbs >"$out"
line=$(printf '%080d' 0 | tr 0 =)
{
    printf '%s\nLucide icons\n\n' "$line"
    cat assets/icons/LICENSE
    printf '\n%s\nIBM Plex fonts\n\n' "$line"
    cat assets/fonts/OFL.txt
    printf '\n%s\nNoto Emoji font\n\n' "$line"
    cat assets/fonts/NotoEmoji-OFL.txt
} >>"$out"
