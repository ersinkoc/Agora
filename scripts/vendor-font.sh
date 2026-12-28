#!/usr/bin/env sh
# Makes the window's UI font files (ADR-0024 Amendment B): Inter Variable 4.1 from its release, the optical-size axis dropped (the
# text default, 14), the weights 400 to 900 (the window draws none lighter), tabular forms for the digits only
# (scripts/vendor-font-tnum.py), in two subsets: Latin with the symbols the locales write (arrows, check, cross, command, delete)
# and Latin Extended, without the letters only phonetic writing uses (most of U+0250-02B8, all of U+1D00-1DBF; the system's font draws them): the ones a
# living language writes stay, as Azerbaijani's schwa and the hooked and open letters of West Africa. The ranges and weights here and in the @font-face rules of apps/web/src/design/parts/base.css are the same, and
# apps/web/src/design/fonts.test.ts checks them against the files and the locales. Needs python3 with fonttools and brotli.
#
#   sh scripts/vendor-font.sh      # writes apps/web/src/design/fonts/inter-latin*.woff2 and OFL.txt
set -eu
# The files carry a fixed date (the release day of Inter 4.1), so two runs make the same bytes.
export SOURCE_DATE_EPOCH=1731628800
VERSION=4.1
SHA256=4989b125924991b90d05b2d16e0e388c48f7d5bb8b30539bbf9c755278d0ccaf # InterVariable.ttf in Inter-4.1.zip
LATIN='U+0000-00FF,U+0131,U+0152-0153,U+02BB-02BC,U+02C6,U+02DA,U+02DC,U+0304,U+0308,U+0329,U+2000-206F,U+20AC,U+2122,U+2190-2193,U+2212,U+2215,U+2318,U+232B,U+2713,U+2717,U+FEFF,U+FFFD'
LATIN_EXT='U+0100-024F,U+0253-0254,U+0256-0257,U+0259,U+025B,U+0260,U+0263,U+0268-0269,U+0272,U+0275,U+0289-028B,U+0292,U+02B9-02BA,U+02BD-02C5,U+02C7-02CC,U+02CE-02D7,U+02DD-02FF,U+1E00-1E9F,U+1EF2-1EFF,U+2020,U+20A0-20AB,U+20AD-20C4,U+2113,U+2C60-2C7F,U+A720-A7FF'
FEATURES='kern,mark,mkmk,calt,ccmp,case,dnom,frac,locl,numr,pnum,tnum'

root=$(cd "$(dirname "$0")/.." && pwd)
out="$root/apps/web/src/design/fonts"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSLo "$work/inter.zip" "https://github.com/rsms/inter/releases/download/v$VERSION/Inter-$VERSION.zip"
(cd "$work" && unzip -q inter.zip InterVariable.ttf LICENSE.txt)
echo "$SHA256  $work/InterVariable.ttf" | sha256sum -c - >/dev/null
python3 -I -m fontTools.varLib.instancer "$work/InterVariable.ttf" opsz=drop wght=400:900 -q -o "$work/InterOpsz.ttf"
python3 -I "$root/scripts/vendor-font-tnum.py" "$work/InterOpsz.ttf" "$work/InterWght.ttf"
python3 -I -m fontTools.subset "$work/InterWght.ttf" --unicodes="$LATIN" --layout-features="$FEATURES" --flavor=woff2 \
  --output-file="$out/inter-latin.woff2"
python3 -I -m fontTools.subset "$work/InterWght.ttf" --unicodes="$LATIN_EXT" --layout-features="$FEATURES" --flavor=woff2 \
  --output-file="$out/inter-latin-ext.woff2"
cp "$work/LICENSE.txt" "$out/OFL.txt"
ls -l "$out"
