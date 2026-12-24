#!/bin/sh
# Compile Vesper and pack it as a .deb. Runs inside the Dockerfile beside it.
set -eu
arch=$1
case $arch in
    arm64) triple=aarch64-unknown-linux-gnu; multiarch=aarch64-linux-gnu ;;
    amd64) triple=x86_64-unknown-linux-gnu; multiarch=x86_64-linux-gnu ;;
    *) echo "unsupported architecture: $arch" >&2; exit 1 ;;
esac
export PKG_CONFIG_PATH=/usr/lib/$multiarch/pkgconfig CARGO_TARGET_DIR=/target
cargo build --release --locked --target "$triple" --manifest-path native/Cargo.toml

version=$(sed -n 's/^version = "\(.*\)"/\1/p' native/Cargo.toml | head -1)
root=/pkg
install -Dm755 "/target/$triple/release/vesper" $root/usr/bin/vesper
install -d $root/usr/share/vesper/images $root/usr/share/vesper/audio
install -m644 images/*.png $root/usr/share/vesper/images/
install -m644 audio/*.ogg audio/*.wav $root/usr/share/vesper/audio/
install -Dm644 branding/vesper_icon_256.png $root/usr/share/vesper/branding/vesper_icon_256.png
install -Dm644 branding/vesper_icon_256.png $root/usr/share/icons/hicolor/256x256/apps/vesper.png
install -Dm644 packaging/linux/vesper.desktop $root/usr/share/applications/vesper.desktop
install -Dm644 CREDITS.md $root/usr/share/doc/vesper/CREDITS.md

mkdir -p $root/DEBIAN
# The window-system libraries are loaded at run time, so nothing would notice
# them missing until the window failed to open: name them all.
# libasound2 needs a version: on Ubuntu 24.04 and Linux Mint 22 the OSS stand-in
# liboss4-salsa-asound2 also provides the bare name, and Vesper can't start on it.
cat > $root/DEBIAN/control <<CONTROL
Package: vesper
Version: $version
Architecture: $arch
Maintainer: tallmansamadam <tallmansamadam@users.noreply.github.com>
Section: utils
Priority: optional
Installed-Size: $(du -sk $root/usr | cut -f1)
Depends: libc6 (>= 2.35), libgcc-s1, libssl3 | libssl3t64, libasound2t64 | libasound2 (>= 1.2), libegl1, libgl1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-cursor0, libwayland-egl1, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxrandr2, ca-certificates
Recommends: grim, pulseaudio-utils
Homepage: https://github.com/tallmansamadam/vesper-desktop
Description: Smart light controller for your local network
 Scenes, live effects and screen sync for LIFX, Philips Hue, WiZ, Yeelight,
 Nanoleaf and Govee lights, with no cloud account. Runs as a desktop app, or
 from the command line with --apply "<scene>".
CONTROL
mkdir -p /out
dpkg-deb --root-owner-group --build $root "/out/vesper_${version}_${arch}.deb"
