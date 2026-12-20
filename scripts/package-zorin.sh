#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022
mode=${1:-all}
case "$mode" in all|deb|appimage) ;; *) echo "Uso: bash scripts/package-zorin.sh [all|deb|appimage]"; exit 2;; esac
[[ $(uname -m) == x86_64 && $(dpkg --print-architecture) == amd64 ]] || { echo "Requer Zorin OS amd64."; exit 1; }
version=$(awk -F '"' '/^version = "/ {print $2; exit}' Cargo.toml)
: "${version:?Falta a versão em Cargo.toml}"
debversion="${version/-beta./~beta.}-1zorin17"
id=com.rustyfiles.linux
out="$PWD/dist"
mkdir -p "$out"
export CARGO_TARGET_DIR="$PWD/target"
bash scripts/zorin.sh build
sha256sum target/fast/{rustyfiles,directlook}
tmp=$(mktemp -d "$out/.pack.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
app="$tmp/RustyFiles.AppDir"
data="$app/usr/share"
for bin in rustyfiles directlook; do
    install -Dm755 "target/fast/$bin" "$app/usr/bin/$bin"
    cmp "target/fast/$bin" "$app/usr/bin/$bin"
done
install -Dm644 LICENSE "$data/doc/rustyfiles/copyright"
install -Dm644 packaging/linux/rustyfiles.portal "$data/xdg-desktop-portal/portals/rustyfiles.portal"
install -Dm644 crates/rf-app/assets/rustyfiles.png "$data/icons/hicolor/256x256/apps/$id.png"
for f in extension.js metadata.json; do
    install -Dm644 "extensions/rustyfiles-glass/$f" "$data/rustyfiles/extensions/rustyfiles-glass/$f"
done
install -Dm755 scripts/glass.sh "$data/rustyfiles/scripts/glass.sh"
install -Dm755 scripts/launch-zorin.sh "$app/usr/bin/rustyfiles-launch"
mkdir -p "$data/applications"
cat > "$data/applications/$id.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=RustyFiles
GenericName=File Manager
GenericName[pt]=Gestor de ficheiros
Exec=rustyfiles-launch %F
Icon=$id
Terminal=false
Categories=System;FileTools;FileManager;
MimeType=inode/directory;
StartupWMClass=$id
EOF
publish() {
    local file=$1
    mv -f "$tmp/$file" "$out/$file"
    (cd "$out" && sha256sum "$file" > "$file.sha256")
    echo "Criado: $out/$file"
}
if [[ $mode != appimage ]]; then
    mkdir -p "$tmp/debian" "$tmp/deb/DEBIAN"
    cp -a "$app/usr" "$tmp/deb/"
    cat > "$tmp/debian/control" <<'EOF'
Source: rustyfiles
Section: utils
Priority: optional
Maintainer: RustyFiles Local <rustyfiles@localhost.invalid>

Package: rustyfiles
Architecture: amd64
Description: RustyFiles file manager
EOF
    deps=$(cd "$tmp" && dpkg-shlibdeps -O deb/usr/bin/{rustyfiles,directlook} | sed -n 's/^shlibs:Depends=//p')
    : "${deps:?Não foi possível identificar as bibliotecas do sistema}"
    cat > "$tmp/deb/DEBIAN/control" <<EOF
Package: rustyfiles
Version: $debversion
Architecture: amd64
Section: utils
Priority: optional
Maintainer: RustyFiles Local <rustyfiles@localhost.invalid>
Installed-Size: $(du -sk "$tmp/deb/usr" | cut -f1)
Depends: $deps, libvulkan1, libglib2.0-bin, xdg-utils, wl-clipboard, xclip, python3-gi, gir1.2-gtk-3.0, xdg-desktop-portal, zenity, desktop-file-utils, libnotify-bin
Recommends: udisks2, libnotify-bin, xdg-desktop-portal-gnome | xdg-desktop-portal-gtk, gvfs
Homepage: https://github.com/gelenmedya/rustyfiles
Description: RustyFiles file manager for Zorin OS
 Includes DirectLook and an optional GNOME Shell 46 blur extension.
EOF
    deb="rustyfiles_${debversion}_amd64.deb"
    dpkg-deb --root-owner-group -Zzstd --build "$tmp/deb" "$tmp/$deb"
    publish "$deb"
fi
if [[ $mode != deb ]]; then
    cp "$data/applications/$id.desktop" "$app/"
    cp "$data/icons/hicolor/256x256/apps/$id.png" "$app/"
    ln -s "$id.png" "$app/.DirIcon"
    cat > "$app/AppRun" <<'EOF'
#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
export PATH="$root/usr/bin:$PATH"
if [ -n "${APPIMAGE:-}" ]; then
    export RUSTYFILES_LAUNCH_PATH="$APPIMAGE"
fi
if [ "${1:-}" = --rustyfiles-glass ]; then
    shift
    exec bash "$root/usr/share/rustyfiles/scripts/glass.sh" "$@"
fi
exec "$root/usr/bin/rustyfiles-launch" "$@"
EOF
    chmod 755 "$app/AppRun"
    # Cache official GitHub release assets only after checking their SHA-256.
    cache="${XDG_CACHE_HOME:-$HOME/.cache}/rustyfiles/packaging"
    mkdir -p "$cache"
    fetch_asset() {
        local repo=$1 name=$2
        if [[ -s "$cache/$name" && -s "$cache/$name.sha256" ]] &&
           (cd "$cache" && sha256sum --status -c "$name.sha256"); then return; fi
        curl -fsSL --retry 3 "https://api.github.com/repos/AppImage/$repo/releases/tags/continuous" -o "$tmp/release.json"
        local digest
        digest=$(python3 - "$tmp/release.json" "$name" <<'PY'
import json, sys, re
assets = json.load(open(sys.argv[1]))["assets"]
digest = next((a.get("digest") for a in assets if a["name"] == sys.argv[2]), None)
if not re.fullmatch("sha256:[0-9a-f]{64}", digest or ""):
    sys.exit("SHA-256 indisponível para " + sys.argv[2])
print(digest.split(":")[1])
PY
)
        curl -fL --retry 3 "https://github.com/AppImage/$repo/releases/download/continuous/$name" -o "$tmp/$name"
        printf '%s  %s\n' "$digest" "$name" > "$tmp/$name.sha256"
        (cd "$tmp" && sha256sum -c "$name.sha256")
        mv "$tmp/$name" "$tmp/$name.sha256" "$cache/"
    }
    tool=appimagetool-x86_64.AppImage
    fetch_asset appimagetool "$tool"
    fetch_asset type2-runtime runtime-x86_64
    chmod 755 "$cache/$tool"
    image="RustyFiles-$version-zorin17-x86_64.AppImage"
    ARCH=x86_64 VERSION="$version" "$cache/$tool" --appimage-extract-and-run \
        --runtime-file "$cache/runtime-x86_64" "$app" "$tmp/$image"
    chmod 755 "$tmp/$image"
    publish "$image"
fi
