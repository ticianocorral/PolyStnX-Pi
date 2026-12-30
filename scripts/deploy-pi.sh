#!/usr/bin/env bash
# Manda o binário, o core e o setup para o Pi por SSH.
#   scripts/deploy-pi.sh [host]    (padrão: polystnx@polystnx-pi.local)
set -euo pipefail
cd "$(dirname "$0")/.."
HOST="${1:-polystnx@polystnx-pi.local}"

BIN=target/pi/release/polystnx
CORE=target/pi/cores/pcsx_rearmed_libretro.so
[ -x "$BIN" ] || { echo "rode scripts/build-pi.sh antes"; exit 1; }
[ -f "$CORE" ] || { echo "rode scripts/build-cores.sh antes"; exit 1; }

# A tela de boot: a do próprio app, capturada aqui no Mac.
cargo run -q --release -- shot boot target/splash.bmp --at 0 --dados target/vazio --sistema target/vazio

ssh "$HOST" 'mkdir -p ~/polystnx/cores'
rsync -az "$BIN" packaging/pi/setup.sh packaging/pi/polystnx-net packaging/pi/polystnx-crashlog \
    packaging/pi/polystnx.service packaging/pi/polystnx-splash.service \
    target/splash.bmp "$HOST":polystnx/
rsync -az "$CORE" "$HOST":polystnx/cores/
echo "enviado para $HOST:~/polystnx"

# Se o serviço já está instalado, reinicia para usar o binário novo.
ssh "$HOST" 'systemctl is-enabled polystnx.service >/dev/null 2>&1 && sudo -n systemctl restart polystnx.service || true'
