#!/usr/bin/env bash
# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
#
# Linux release for this machine's architecture, into target/dist:
#   keycove-linux-<x86_64|aarch64>.tar.gz, keycove-linux-<amd64|arm64>.deb, keycove-linux-<x86_64|aarch64>.rpm
# The packages install the app and native host to /usr/bin, the launcher, the icon and the polkit action
# (system unlock). Needs dpkg-deb and dpkg-shlibdeps for the .deb, rpmbuild for the .rpm (Debian/Ubuntu:
# apt install dpkg-dev rpm); a missing tool skips its package.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' apps/desktop/Cargo.toml | head -1)"
arch="$(uname -m)"
case "$arch" in
    x86_64) deb_arch=amd64 ;;
    aarch64) deb_arch=arm64 ;;
    *) echo "unsupported architecture: $arch" >&2; exit 1 ;;
esac

cargo build --release --locked -p keycove -p keycove-host

dist="target/dist"
mkdir -p "$dist"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# The installed tree, shared by every package.
stage="$work/root"
install -Dm755 target/release/keycove "$stage/usr/bin/keycove"
install -Dm755 target/release/keycove-host "$stage/usr/bin/keycove-host"
install -Dm644 apps/desktop/assets/linux/dev.xacnio.keycove.policy "$stage/usr/share/polkit-1/actions/dev.xacnio.keycove.policy"
install -Dm644 design/app-icons/violet.svg "$stage/usr/share/icons/hicolor/scalable/apps/keycove.svg"
install -Dm644 apps/desktop/assets/app-icons/violet.png "$stage/usr/share/icons/hicolor/128x128/apps/keycove.png"
mkdir -p "$stage/usr/share/doc/keycove"
cat LICENSE.md LICENSES/PolyForm-Strict-1.0.0.md LICENSES/GPL-3.0-or-later.txt > "$stage/usr/share/doc/keycove/copyright"
# Named after the window's app id (keycove), so Wayland docks match the window to it.
mkdir -p "$stage/usr/share/applications"
cat > "$stage/usr/share/applications/keycove.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Keycove
GenericName=Password Manager
Comment=Local-first password manager and authenticator
Exec=keycove %u
Icon=keycove
Terminal=false
Categories=Utility;Security;
Keywords=password;passkey;2fa;totp;authenticator;vault;
StartupWMClass=keycove
MimeType=x-scheme-handler/cloudkit-icloud.dev.xacnio.keycove;
DESKTOP

summary="Local-first password manager and authenticator"
description="No account and no Keycove server: the vault lives on your devices and syncs through Google Drive or iCloud."

# Portable archive: run keycove from the folder; the packages add the launcher and system unlock.
tarball="$work/keycove"
mkdir -p "$tarball"
cp -r "$stage/usr/bin/keycove" "$stage/usr/bin/keycove-host" LICENSE.md LICENSES "$tarball/"
cp -r "$stage/usr/share" "$tarball/share"
tar -C "$work" -czf "$dist/keycove-linux-$arch.tar.gz" keycove
echo "packaged $dist/keycove-linux-$arch.tar.gz"

if command -v dpkg-deb >/dev/null && command -v dpkg-shlibdeps >/dev/null; then
    deb="$work/deb"
    cp -a "$stage" "$deb"
    mkdir -p "$deb/DEBIAN" "$work/shlibs/debian"
    printf 'Source: keycove\n\nPackage: keycove\nArchitecture: any\n' > "$work/shlibs/debian/control"
    libraries="$(cd "$work/shlibs" && dpkg-shlibdeps -O "$deb/usr/bin/keycove" "$deb/usr/bin/keycove-host" | sed -n 's/^shlibs:Depends=//p')"
    # GPUI loads Vulkan at run time, so it isn't among the linked libraries.
    depends="${libraries:+$libraries, }libvulkan1"
    cat > "$deb/DEBIAN/control" <<CONTROL
Package: keycove
Version: $version
Architecture: $deb_arch
Maintainer: Alperen Çetin <keycove@xacnio.dev>
Installed-Size: $(du -sk "$deb/usr" | cut -f1)
Depends: $depends
Recommends: gnome-keyring | kwalletmanager, polkitd | policykit-1
Section: utils
Priority: optional
Homepage: https://keycove.xacnio.dev/
Description: $summary
 $description
CONTROL
    dpkg-deb --root-owner-group --build "$deb" "$dist/keycove-linux-$deb_arch.deb" >/dev/null
    echo "packaged $dist/keycove-linux-$deb_arch.deb"
else
    echo "dpkg-deb or dpkg-shlibdeps missing: no .deb" >&2
fi

if command -v rpmbuild >/dev/null; then
    top="$work/rpm"
    mkdir -p "$top/SPECS"
    files="$(cd "$stage" && find . -type f | sed 's#^\.##' | sort)"
    # Linked libraries come from rpm's own scan; Vulkan, loaded at run time, by its soname.
    cat > "$top/SPECS/keycove.spec" <<SPEC
%global debug_package %{nil}
%global __os_install_post %{nil}
%define _build_id_links none
Name: keycove
Version: $version
Release: 1
Summary: $summary
License: LicenseRef-PolyForm-Strict-1.0.0 AND GPL-3.0-or-later
URL: https://keycove.xacnio.dev/
Requires: libvulkan.so.1()(64bit)

%description
$description

%install
cp -a "$stage/." %{buildroot}/

%files
$files
SPEC
    rpmbuild -bb --quiet --target "$arch" --define "_topdir $top" "$top/SPECS/keycove.spec"
    cp "$top/RPMS/$arch/keycove-$version-1.$arch.rpm" "$dist/keycove-linux-$arch.rpm"
    echo "packaged $dist/keycove-linux-$arch.rpm"
else
    echo "rpmbuild missing: no .rpm" >&2
fi
