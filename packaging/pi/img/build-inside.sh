#!/bin/bash
# Roda dentro de um container Debian arm64 --privileged (scripts/build-img.sh).
# Pega o Pi OS Lite oficial, aumenta a partição do sistema, monta, e dentro de
# um chroot cria o usuário polystnx e roda o mesmo setup.sh do Pi.
#   build-inside.sh <base.img.xz> <stage dir> <saída.img>
set -euo pipefail
BASE=$1 STAGE=$2 OUT=$3
GROW_MB=${GROW_MB:-1536}
ROOT=/mnt/rp

echo "== descompactando $(basename "$BASE")"
xz -dc -T0 "$BASE" > "$OUT"
truncate -s +"${GROW_MB}M" "$OUT"
parted -s "$OUT" resizepart 2 100%

part() { # offset e tamanho em bytes da partição $1
    parted -sm "$OUT" unit B print | awk -F: -v n="$1" '$1==n {gsub("B","",$2); gsub("B","",$4); print $2, $4}'
}
read -r BOOT_OFF BOOT_SIZE < <(part 1)
read -r ROOT_OFF ROOT_SIZE < <(part 2)

LROOT=$(losetup -f --show -o "$ROOT_OFF" --sizelimit "$ROOT_SIZE" "$OUT")
LBOOT=$(losetup -f --show -o "$BOOT_OFF" --sizelimit "$BOOT_SIZE" "$OUT")
cleanup() {
    set +e
    for m in dev/pts dev proc sys boot/firmware ""; do umount "$ROOT/$m" 2>/dev/null; done
    losetup -d "$LBOOT" "$LROOT" 2>/dev/null
}
trap cleanup EXIT

e2fsck -pf "$LROOT" || [ $? -le 1 ]
resize2fs "$LROOT"
mkdir -p "$ROOT"
mount "$LROOT" "$ROOT"
mount "$LBOOT" "$ROOT/boot/firmware"
mount --bind /dev "$ROOT/dev"
mount --bind /dev/pts "$ROOT/dev/pts"
mount -t proc proc "$ROOT/proc"
mount -t sysfs sys "$ROOT/sys"

# Sem serviços subindo durante o apt, e DNS do container para baixar pacotes.
printf '#!/bin/sh\nexit 101\n' > "$ROOT/usr/sbin/policy-rc.d"
chmod +x "$ROOT/usr/sbin/policy-rc.d"
cp "$ROOT/etc/resolv.conf" /tmp/resolv.conf.orig 2>/dev/null || true
rm -f "$ROOT/etc/resolv.conf"
cp /etc/resolv.conf "$ROOT/etc/resolv.conf"

echo "== usuário polystnx"
if chroot "$ROOT" id pi >/dev/null 2>&1; then
    # O Pi OS vem com o usuário pi (uid 1000) só como modelo: renomeia.
    chroot "$ROOT" usermod -l polystnx -d /home/polystnx -m pi
    chroot "$ROOT" groupmod -n polystnx pi
    [ -f "$ROOT/etc/sudoers.d/010_pi-nopasswd" ] && \
        sed 's/^pi /polystnx /' "$ROOT/etc/sudoers.d/010_pi-nopasswd" > "$ROOT/etc/sudoers.d/010_polystnx-nopasswd" && \
        rm "$ROOT/etc/sudoers.d/010_pi-nopasswd"
elif ! chroot "$ROOT" id polystnx >/dev/null 2>&1; then
    chroot "$ROOT" useradd -m -s /bin/bash -G sudo polystnx
    echo "polystnx ALL=(ALL) NOPASSWD: ALL" > "$ROOT/etc/sudoers.d/010_polystnx-nopasswd"
fi
chmod 0440 "$ROOT/etc/sudoers.d/010_polystnx-nopasswd"
# Senha padrão do SSH (troque nas boas-vindas ou em Configurações → Rede,
# ou com scripts/personalize-img.sh antes de gravar).
printf 'polystnx:%s\n' "${POLYSTNX_PASSWORD:-psx}" | chroot "$ROOT" chpasswd
# Sem o assistente de criar usuário na TV no primeiro boot.
chroot "$ROOT" systemctl disable userconfig.service 2>/dev/null || true
chroot "$ROOT" systemctl mask userconfig.service 2>/dev/null || true
rm -f "$ROOT/etc/ssh/sshd_config.d/rename_user.conf"

echo "== fuso: ${POLYSTNX_TZ:-America/Sao_Paulo} (o relógio da barra do jogo)"
ln -sf "/usr/share/zoneinfo/${POLYSTNX_TZ:-America/Sao_Paulo}" "$ROOT/etc/localtime"
echo "${POLYSTNX_TZ:-America/Sao_Paulo}" > "$ROOT/etc/timezone"

echo "== nome na rede: polystnx-pi"
echo polystnx-pi > "$ROOT/etc/hostname"
sed -i 's/\braspberrypi\b/polystnx-pi/g' "$ROOT/etc/hosts"
chroot "$ROOT" systemctl enable ssh

echo "== arquivos do PolyStnX Pi"
# O stage tem polystnx/ (o sistema) e dados/ (a pasta da rede).
cp -a "$STAGE/." "$ROOT/home/polystnx/"
chroot "$ROOT" chown -R polystnx:polystnx /home/polystnx
install -m 0755 /src/packaging/pi/img/polystnx-firstboot "$ROOT/usr/local/sbin/polystnx-firstboot"
install -m 0644 /src/packaging/pi/img/polystnx-firstboot.service "$ROOT/etc/systemd/system/"
chroot "$ROOT" systemctl enable polystnx-firstboot.service

echo "== setup.sh (o mesmo do Pi)"
chroot "$ROOT" su - polystnx -c 'POLYSTNX_IMG=1 bash ~/polystnx/setup.sh'

echo "== primeiro boot com a tela de orientação na TV"
install -m 0755 /src/packaging/pi/img/polystnx-firstboot-init "$ROOT/usr/local/sbin/polystnx-firstboot-init"
sed -i 's| init=/usr/lib/raspberrypi-sys-mods/firstboot| init=/usr/local/sbin/polystnx-firstboot-init|' "$ROOT/boot/firmware/cmdline.txt"
grep -q "init=/usr/local/sbin/polystnx-firstboot-init" "$ROOT/boot/firmware/cmdline.txt"

echo "== driver da GPU (sem ele o SDL cai no renderer por software)"
ls "$ROOT"/usr/lib/aarch64-linux-gnu/dri/vc4_dri.so

echo "== limpando"
chroot "$ROOT" apt-get clean
rm -f "$ROOT/usr/sbin/policy-rc.d"
rm -f "$ROOT/etc/resolv.conf"
if [ -f /tmp/resolv.conf.orig ]; then cp /tmp/resolv.conf.orig "$ROOT/etc/resolv.conf"; fi
# Chaves SSH do host: o Pi OS gera novas no primeiro boot se faltarem.
rm -f "$ROOT"/etc/ssh/ssh_host_*
rm -rf "$ROOT"/tmp/* "$ROOT"/var/lib/apt/lists/*
fstrim "$ROOT" 2>/dev/null || true
echo "== cmdline.txt"; cat "$ROOT/boot/firmware/cmdline.txt"
for m in dev/pts dev proc sys boot/firmware ""; do umount "$ROOT/$m"; done
e2fsck -pf "$LROOT" || [ $? -le 1 ]
cleanup
trap - EXIT
echo "pronto: $OUT"
