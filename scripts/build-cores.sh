#!/usr/bin/env bash
# Compila o core libretro (PCSX-ReARMed) para o Pi no mesmo Debian Bookworm do app.
# Saída: target/pi/cores/pcsx_rearmed_libretro.so
#
# Os binários do buildbot do libretro não servem mais: os de dezembro de 2026
# pedem a glibc 2.38, e o Pi OS Bookworm tem a 2.36 (o jogo não abria). E o
# nosso tem um patch (packaging/pi/patches): os discos 2 em diante de um
# .poly e o que o leitor está fazendo. Commit fixo: a imagem de uma versão sai
# sempre com o mesmo core.
set -euo pipefail
cd "$(dirname "$0")/.."

IMAGE=polystnx-pi-build
docker build --platform linux/arm64 -t "$IMAGE" packaging/pi
mkdir -p target/pi/cores .cache/cores
docker run --rm -i --platform linux/arm64 -v "$PWD":/src -w /src "$IMAGE" bash -s <<'SH'
set -euo pipefail
command -v git >/dev/null || { apt-get -qq update && apt-get -qq install -y --no-install-recommends git >/dev/null; }
git config --global --add safe.directory '*'

COMMIT=e18c57469424764a191275868fa292da5899cb42
PATCH=/src/packaging/pi/patches/pcsx_rearmed-polystnx.patch
SO=target/pi/cores/pcsx_rearmed_libretro.so SRC=.cache/cores/pcsx_rearmed
MARK="$COMMIT $(sha256sum "$PATCH" | cut -d' ' -f1)"
if [ -f "$SO" ] && [ "$(cat "$SO.commit" 2>/dev/null)" = "$MARK" ]; then
    echo "   já compilado (${COMMIT:0:7} + patch)"
    exit 0
fi
rm -rf "$SRC"; git init -q "$SRC"
git -C "$SRC" fetch -q --depth 1 https://github.com/libretro/pcsx_rearmed "$COMMIT"
git -C "$SRC" checkout -q FETCH_HEAD
git -C "$SRC" submodule update -q --init --recursive --depth 1
git -C "$SRC" apply "$PATCH"
# O alvo do próprio core para o Pi 3 de 64 bits: recompilador (ari64) e GPU em NEON.
make -C "$SRC" -f Makefile.libretro platform=rpi3_64 \
    -j"$(nproc)" >"$SRC.log" 2>&1 || { tail -30 "$SRC.log"; exit 1; }
strip -o "$SO" "$SRC/pcsx_rearmed_libretro.so"
if ldd "$SO" | grep "not found"; then exit 1; fi
grep -q retro_polystnx_drive <(nm -D "$SO") || { echo "o patch não entrou"; exit 1; }
echo "$MARK" > "$SO.commit"
SH
ls -lh target/pi/cores/*.so
