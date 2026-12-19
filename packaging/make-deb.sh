#!/bin/sh
# Fabrique acces-ssh_<version>_amd64.deb à la racine du projet.
set -eu
cd "$(dirname "$0")/.."

PKG=acces-ssh
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ARCH=$(dpkg --print-architecture)
DEB="${PKG}_${VERSION}_${ARCH}.deb"
ROOT=target/deb/$PKG

# Compilé dans Ubuntu 22.04 (Docker) : fait sur un système récent, le programme
# ne se lancerait pas sur les plus anciens.
GLIBC_MAX=2.35
BIN=target/ubuntu2204/release
docker build -q -t acces-ssh-construction packaging/ >/dev/null
mkdir -p "$HOME/.cargo/registry"
docker run --rm --user "$(id -u):$(id -g)" \
    -v "$PWD:/projet" -w /projet \
    -v "$HOME/.cargo/registry:/cargo/registry" \
    -e CARGO_HOME=/cargo -e CARGO_TARGET_DIR=target/ubuntu2204 \
    -e RUSTFLAGS="--remap-path-prefix=/cargo=cargo" \
    -e PATH=/opt/rust/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    acces-ssh-construction /opt/rust/bin/cargo build --release --locked
rm -rf "$ROOT"
GLIBC=$(objdump -T "$BIN/acces-ssh" "$BIN/acces-ssh-aide" | awk '$2 != "w"' | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -Vu | tail -1)
if [ "$(printf '%s\n%s\n' "$GLIBC" "$GLIBC_MAX" | sort -V | tail -1)" != "$GLIBC_MAX" ]; then
    echo "Le programme exige la glibc $GLIBC (maximum voulu : $GLIBC_MAX)" >&2
    exit 1
fi
install -Dm755 "$BIN/acces-ssh" "$ROOT/usr/bin/acces-ssh"
install -Dm755 "$BIN/acces-ssh-aide" "$ROOT/usr/libexec/acces-ssh/aide"
install -Dm755 packaging/50-acces-ssh "$ROOT/usr/lib/NetworkManager/dispatcher.d/50-acces-ssh"
install -Dm644 packaging/acces-ssh.service "$ROOT/usr/lib/systemd/system/acces-ssh.service"
install -Dm644 packaging/org.accesssh.policy "$ROOT/usr/share/polkit-1/actions/org.accesssh.policy"
install -Dm644 packaging/acces-ssh.desktop "$ROOT/usr/share/applications/acces-ssh.desktop"
install -Dm644 packaging/acces-ssh.svg "$ROOT/usr/share/icons/hicolor/scalable/apps/acces-ssh.svg"
install -Dm644 README.md "$ROOT/usr/share/doc/$PKG/README.md"
cat > "$ROOT/usr/share/doc/$PKG/copyright" <<COPYRIGHT
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: $PKG

Files: *
Copyright: 2026 Jean-Baptiste Andrivet
License: GPL-3+
 On Debian systems, the full text of the GNU General Public License
 version 3 can be found in /usr/share/common-licenses/GPL-3.
COPYRIGHT
chmod 644 "$ROOT/usr/share/doc/$PKG/"*

mkdir -p "$ROOT/DEBIAN"
cat > "$ROOT/DEBIAN/control" <<CONTROL
Package: $PKG
Version: $VERSION
Section: admin
Priority: optional
Architecture: $ARCH
Installed-Size: $(du -sk "$ROOT/usr" | cut -f1)
Depends: libc6 (>= $GLIBC), libgcc-s1, libgl1, libegl1, libxkbcommon0, libxkbcommon-x11-0, libx11-xcb1, libxcb1, libwayland-client0, libwayland-cursor0, libwayland-egl1, libx11-6, libxcursor1, libxrandr2, libxi6, openssh-server, nftables, iproute2, procps, pkexec, polkitd
Recommends: fonts-dejavu-core, network-manager, mes-adresses-ip
Maintainer: Jean-Baptiste Andrivet <jbandrivet@users.noreply.github.com>
Description: activer ou désactiver l'accès SSH à l'ordinateur
 Une fenêtre avec trois choix : désactivé, réseau local seulement, ou accès
 distant avec une clé obligatoire. Le choix reste après un redémarrage.
CONTROL
cat > "$ROOT/DEBIAN/postinst" <<'P'
#!/bin/sh
set -e
if [ "$1" = configure ] && [ -d /run/systemd/system ]; then
    systemctl daemon-reload
    systemctl enable acces-ssh.service >/dev/null 2>&1 || true
fi
P
cat > "$ROOT/DEBIAN/prerm" <<'P'
#!/bin/sh
set -e
if [ "$1" = remove ]; then
    /usr/libexec/acces-ssh/aide retirer || true
    if [ -d /run/systemd/system ]; then
        systemctl disable acces-ssh.service >/dev/null 2>&1 || true
        systemctl try-reload-or-restart ssh.service || true
    fi
fi
P
chmod 755 "$ROOT/DEBIAN/postinst" "$ROOT/DEBIAN/prerm"

dpkg-deb --root-owner-group --build "$ROOT" "$DEB"
