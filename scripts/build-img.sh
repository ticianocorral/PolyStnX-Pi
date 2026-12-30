#!/usr/bin/env bash
# Gera a .img pronta para gravar no cartão do Pi 3 B+: Pi OS Lite 64-bit
# (Bookworm) + PolyStnX Pi instalado pelo mesmo setup.sh do Pi.
#   scripts/build-img.sh [base.img.xz]
# Saída: target/img/polystnx-pi-<versão>.img.xz
# Senha padrão do SSH: psx. Para outra senha e o Wi-Fi, rode
# scripts/personalize-img.sh depois.
set -euo pipefail
cd "$(dirname "$0")/.."

BASE="${1:-$(ls -t .cache/pios/*.img.xz 2>/dev/null | head -1)}"
[ -f "$BASE" ] || { echo "baixe o Pi OS Lite 64-bit (Bookworm) para .cache/pios/"; exit 1; }

echo "== binário do Pi"
scripts/build-pi.sh
echo "== core"
scripts/build-cores.sh

echo "== arquivos do PolyStnX Pi"
STAGE=target/img/stage
rm -rf "$STAGE" target/vazio; mkdir -p "$STAGE/polystnx/cores" "$STAGE/dados"
# As telas do começo do boot saem do próprio app, no Mac.
for tela in boot:splash firstboot:firstboot; do
    cargo run -q --release -- shot "${tela%:*}" "target/${tela#*:}.bmp" --at 0 --dados target/vazio --sistema target/vazio
done
cp target/pi/release/polystnx packaging/pi/setup.sh packaging/pi/polystnx-net packaging/pi/polystnx-crashlog \
   packaging/pi/polystnx.service packaging/pi/polystnx-splash.service \
   target/splash.bmp target/firstboot.bmp "$STAGE/polystnx/"
cp target/pi/cores/pcsx_rearmed_libretro.so "$STAGE/polystnx/cores/"
# BIOS, jogos e capas são do usuário (pasta da rede): não vão na imagem.
# As licenças do que vai junto, e a mudança feita no core (GPL).
mkdir -p "$STAGE/polystnx/licenses"
cp packaging/pi/licenses/*.txt packaging/pi/patches/*.patch LICENSE THIRD-PARTY-NOTICES.md \
   crates/app/assets/fonts/OFL.txt "$STAGE/polystnx/licenses/"

VER=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
OUT=target/img/polystnx-pi-$VER.img
docker build -q --platform linux/arm64 -t polystnx-img-build - >/dev/null <<'DOCKER'
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
    parted e2fsprogs xz-utils util-linux fdisk dosfstools && rm -rf /var/lib/apt/lists/*
DOCKER
docker run --rm --privileged --platform linux/arm64 -v "$PWD":/src -w /src \
    polystnx-img-build bash packaging/pi/img/build-inside.sh "/src/$BASE" "/src/$STAGE" "/src/$OUT"

echo "== compactando"
rm -f "$OUT.xz"
xz -T0 -6 "$OUT"
(cd target/img && shasum -a 256 "$(basename "$OUT").xz" > "$(basename "$OUT").xz.sha256")
ls -lh "$OUT.xz"
echo "grave com o Raspberry Pi Imager (Use custom) ou balenaEtcher."
