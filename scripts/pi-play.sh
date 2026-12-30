#!/usr/bin/env bash
# Roda um jogo só na TV do Pi pelo SSH, com o log aqui (pare o serviço antes:
# sudo systemctl stop polystnx).
#   scripts/pi-play.sh "MediEvil (USA).chd" [host]
set -euo pipefail
# -t: Ctrl+C no Mac fecha o jogo no Pi.
ssh -t "${2:-polystnx@polystnx-pi.local}" \
    "cd ~/polystnx && SDL_VIDEODRIVER=kmsdrm RUST_LOG=info ./polystnx play \"\$HOME/dados/roms/$1\" --fullscreen"
