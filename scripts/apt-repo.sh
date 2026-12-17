#!/bin/bash
# Builds the Blablador apt repository from a GitHub release: .deb packages of bla and of the desktop app for amd64
# and arm64, made from the release's own Linux builds (nothing is rebuilt, so the packages hold the very programs
# the release has), then the apt metadata. Signing is a step of its own, so the key isn't there while the release's
# files are unpacked.
#
#   scripts/apt-repo.sh build VERSION ASSETS_DIR REPO_DIR
#   scripts/apt-repo.sh sign REPO_DIR
#
# ASSETS_DIR holds Blablador-VERSION-linux-{x86_64,arm64}.tar.gz. REPO_DIR is a checkout of surak/blablador-apt; its
# pool keeps the last KEEP versions. To sign, the key must be in gpg already (APT_KEY_ID names it).
# Needs dpkg-deb, apt-ftparchive (apt-utils) and gpg.
set -euo pipefail
if [ "$1" = sign ]; then
  key=${APT_KEY_ID:?the signing key id}
  cd "$2"
  gpg --batch --yes --local-user "$key" --clearsign -o dists/stable/InRelease dists/stable/Release
  gpg --batch --yes --local-user "$key" -abs -o dists/stable/Release.gpg dists/stable/Release
  gpg --batch --yes --export "$key" > blablador-archive-keyring.gpg
  exit
fi
[ "$1" = build ] || { echo "usage: $0 build VERSION ASSETS_DIR REPO_DIR | sign REPO_DIR" >&2; exit 2; }
version=$2; assets=$(realpath "$3"); repo=$(realpath "$4")
here=$(cd "$(dirname "$0")/.." && pwd)
keep=${KEEP:-3}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

deb() { # name arch dir
  dpkg-deb --root-owner-group --build "$3" "$repo/pool/main/$1_${version}_$2.deb" >/dev/null
}

mkdir -p "$repo/pool/main"
for pair in amd64:x86_64 arm64:arm64; do
  arch=${pair%%:*}; platform=linux-${pair#*:}
  tar -xzf "$assets/Blablador-$version-$platform.tar.gz" -C "$work"
  src="$work/Blablador-$version-$platform"

  # bla, the command line.
  p="$work/bla-$arch"
  install -D -m 0755 "$src/bla" "$p/usr/bin/bla"
  install -D -m 0644 "$here/cli/bla.1" "$p/usr/share/man/man1/bla.1"
  gzip -9n "$p/usr/share/man/man1/bla.1"
  install -D -m 0644 "$here/LICENSE" "$p/usr/share/doc/bla/copyright"
  mkdir -p "$p/DEBIAN"
  cat > "$p/DEBIAN/control" <<EOF
Package: bla
Version: $version
Architecture: $arch
Maintainer: Alexandre Strube <a.strube@fz-juelich.de>
Installed-Size: $(du -sk "$p" | cut -f1)
Depends: libc6 (>= 2.34), libasound2t64 | libasound2, libdbus-1-3, libgcc-s1
Recommends: ripgrep, git
Section: utils
Priority: optional
Homepage: https://surak.github.io/blablador-ios/
Description: command-line coding agent for the Helmholtz Blablador AI service
 bla talks to Helmholtz Blablador, the AI inference service of the Jülich
 Supercomputing Centre, or to any OpenAI-compatible endpoint. It reads,
 searches and edits the files of a project, runs commands after asking, and
 keeps sessions that can be resumed. Updates come with apt.
EOF
  deb bla "$arch" "$p"

  # The desktop app.
  d="$work/desktop-$arch"
  install -D -m 0755 "$src/blablador" "$d/usr/bin/blablador"
  install -D -m 0644 "$here/desktop/windows/icon-256.png" "$d/usr/share/icons/hicolor/256x256/apps/blablador.png"
  install -D -m 0644 "$here/LICENSE" "$d/usr/share/doc/blablador-desktop/copyright"
  mkdir -p "$d/usr/share/applications"
  cat > "$d/usr/share/applications/blablador.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Blablador
Comment=Chat with the Helmholtz Blablador models
Exec=blablador
Icon=blablador
Categories=Office;Science;Utility;
Terminal=false
StartupWMClass=blablador
EOF
  mkdir -p "$d/DEBIAN"
  cat > "$d/DEBIAN/control" <<EOF
Package: blablador-desktop
Version: $version
Architecture: $arch
Maintainer: Alexandre Strube <a.strube@fz-juelich.de>
Installed-Size: $(du -sk "$d" | cut -f1)
Depends: libc6 (>= 2.35), libasound2t64 | libasound2, libdbus-1-3, libgcc-s1, libxkbcommon0, libegl1 | libgl1, libx11-6 | libwayland-client0, libgtk-3-0t64 | libgtk-3-0
Recommends: bla, libxcursor1, libxrandr2, libxi6, libwayland-egl1, gnome-keyring | kwalletmanager
Section: utils
Priority: optional
Homepage: https://surak.github.io/blablador-ios/
Description: desktop app for the Helmholtz Blablador AI service
 Chat with the models of Helmholtz Blablador, the AI inference service of the
 Jülich Supercomputing Centre: documents and knowledge bases, web search,
 pictures, video and speech, with the chats kept encrypted on this computer.
EOF
  deb blablador-desktop "$arch" "$d"
done

# Only the newest versions stay in the pool.
for name in bla blablador-desktop; do
  ls "$repo/pool/main/${name}"_*_amd64.deb 2>/dev/null | sed "s/.*${name}_\(.*\)_amd64.deb/\1/" | sort -V | head -n -"$keep" |
    while read -r old; do rm -f "$repo/pool/main/${name}_${old}_"*.deb; done
done

# The metadata, for one suite, "stable".
cd "$repo"
rm -rf dists
for arch in amd64 arm64; do
  mkdir -p "dists/stable/main/binary-$arch"
  apt-ftparchive --arch "$arch" packages pool/main > "dists/stable/main/binary-$arch/Packages"
  gzip -9nk "dists/stable/main/binary-$arch/Packages"
done
apt-ftparchive \
  -o APT::FTPArchive::Release::Origin="Blablador" -o APT::FTPArchive::Release::Label="Blablador" \
  -o APT::FTPArchive::Release::Suite="stable" -o APT::FTPArchive::Release::Codename="stable" \
  -o APT::FTPArchive::Release::Architectures="amd64 arm64" -o APT::FTPArchive::Release::Components="main" \
  -o APT::FTPArchive::Release::Description="Blablador apps for Debian and Ubuntu" \
  release dists/stable > dists/stable/Release
echo "apt repository: $(ls pool/main | wc -l) packages, version $version"
