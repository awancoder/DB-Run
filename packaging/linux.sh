#!/usr/bin/env bash
# Package the Linux build as a .tar.gz and a .deb.
# Usage: packaging/linux.sh <version> <deb-arch: amd64|arm64> <platform-name> <output-dir>
set -euo pipefail

version="$1"; deb_arch="$2"; platform="$3"; out="$4"
mkdir -p "$out"; out="$(cd "$out" && pwd)"
binary="target/release/dbrun"

# --- tar.gz -------------------------------------------------------------------------------
name="dbrun-${version}-${platform}"
stage="$(mktemp -d)/${name}"
mkdir -p "$stage"
cp "$binary" LICENSE README.md README.id.md THIRD-PARTY-NOTICES.md SECURITY.md CHANGELOG.md "$stage/"
tar -C "$(dirname "$stage")" -czf "${out}/${name}.tar.gz" "$name"

# --- .deb ---------------------------------------------------------------------------------
root="$(mktemp -d)/pkg"
install -Dm755 "$binary" "${root}/usr/bin/dbrun"
install -Dm644 assets/logo-512.png "${root}/usr/share/icons/hicolor/512x512/apps/dbrun.png"
install -Dm644 LICENSE "${root}/usr/share/doc/dbrun/copyright"
install -Dm644 THIRD-PARTY-NOTICES.md "${root}/usr/share/doc/dbrun/THIRD-PARTY-NOTICES.md"
install -Dm644 README.md "${root}/usr/share/doc/dbrun/README.md"
install -d "${root}/usr/share/applications" "${root}/DEBIAN"
cat > "${root}/usr/share/applications/dbrun.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=DB Run
Comment=Portable local databases: PostgreSQL, MariaDB, MySQL, MongoDB, Redis, Qdrant, Elasticsearch
Exec=dbrun
Icon=dbrun
Terminal=false
Categories=Development;Database;
DESKTOP
size_kb="$(du -sk "${root}/usr" | cut -f1)"
cat > "${root}/DEBIAN/control" <<CONTROL
Package: dbrun
Version: ${version}
Section: database
Priority: optional
Architecture: ${deb_arch}
Installed-Size: ${size_kb}
Maintainer: Awan Digitals <support@awandigitals.com>
Depends: libc6, libfontconfig1, libxkbcommon0, libxkbcommon-x11-0, libxcb1, libwayland-client0, libvulkan1, libssl3 | libssl3t64
Recommends: mesa-vulkan-drivers
Homepage: https://github.com/awancoder/DB-Run
Description: Portable local database manager
 Install, run, and manage PostgreSQL, MariaDB, MySQL, MongoDB, Redis, Qdrant, and Elasticsearch from one app,
 with a data browser, query console, backups, and an optional MCP server for AI agents.
CONTROL
dpkg-deb --root-owner-group --build "$root" "${out}/dbrun_${version}_${deb_arch}.deb"
ls -l "$out"
