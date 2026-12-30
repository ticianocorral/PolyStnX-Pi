#!/bin/bash
# Gera os desenhos embutidos no app (crates/app/assets/ui) a partir de
# arte.html. Só no Mac, e só quando o desenho muda: os PNGs ficam no repo.
set -euo pipefail
cd "$(dirname "$0")/../.."
OUT=crates/app/assets/ui
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" --headless=new --disable-gpu --no-first-run \
  --user-data-dir="$TMP/perfil" --allow-file-access-from-files --default-background-color=00000000 \
  --window-size=1300,1000 --virtual-time-budget=4000 --screenshot="$TMP/folha.png" "file://$PWD/scripts/arte/arte.html" 2>/dev/null
corta() { ffmpeg -loglevel error -y -i "$TMP/folha.png" -vf "crop=$2:$3:$4:$5" -pix_fmt rgba "$OUT/$1.png"; }
corta console_560_on 560 361 0 0
corta console_560_off 560 361 600 0
corta console_426 426 275 0 400
corta console_430 430 277 440 400
corta console_284 284 183 900 400
corta face_x 28 28 0 700; corta face_o 28 28 40 700; corta face_t 28 28 80 700; corta face_q 28 28 120 700
corta pad_a 44 30 200 700; corta pad_d 44 30 260 700; corta pad_0 44 30 320 700
for n in 0 1 2 3; do corta wifi_$n 32 28 $((400 + n * 50)) 700; done
corta check 26 26 620 700; corta check_p 18 18 660 700
corta pi 220 170 0 760
