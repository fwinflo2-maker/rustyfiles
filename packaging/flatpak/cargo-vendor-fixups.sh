#!/bin/sh
# Run by com.rustyfiles.linux.yml in the build folder, once flatpak-cargo-generator's sources are in cargo/, so that an
# offline `cargo build --locked` finds every crate of Cargo.lock.
set -eu

# Some crates come both from crates.io and, at the same version, from a git repository (wasm_thread, xim-ctext,
# zed-font-kit, zed-xim). One vendor folder cannot hold both: cargo takes the git copy for the crates.io one and stops on
# its checksum. The git crates (their checksum file names no package) move to a folder of their own.
mkdir -p cargo/git-vendor
for d in cargo/vendor/*/; do
  if grep -q '"package": *null' "$d.cargo-checksum.json"; then
    mv "$d" cargo/git-vendor/
  fi
done
# The generator copies a crate's symlinks as they are, and rf-gpui's point out of the crate (gpui's README.md, which
# gpui.rs includes, is ../../README.md): each one left dangling is replaced by the file it points to in the git checkout.
find cargo/git-vendor -type l | while read -r link; do
  [ -e "$link" ] && continue
  inside=${link#cargo/git-vendor/*/}
  target=$(readlink "$link")
  find flatpak-cargo/git -type l -path "*/$inside" | while read -r orig; do
    if [ "$(readlink "$orig")" = "$target" ] && [ -e "$orig" ]; then
      cp -L --remove-destination "$orig" "$link"
      break
    fi
  done
done
# (in cargo/config the line after a git source's `git =` is its `replace-with`)
sed -i '/^git = /{n;s/"vendored-sources"/"vendored-git-sources"/}' cargo/config
printf '\n[source.vendored-git-sources]\ndirectory = "cargo/git-vendor"\n' >> cargo/config

# Cargo.toml patches gpui_bench_metrics from rf-gpui, but nothing in Cargo.lock uses it, so it is not among the sources,
# and cargo stops when a patch is missing. An empty crate of that name is enough: it is never built.
mkdir -p cargo/git-vendor/gpui_bench_metrics/src
: > cargo/git-vendor/gpui_bench_metrics/src/lib.rs
printf '[package]\nname = "gpui_bench_metrics"\nversion = "0.3.0"\nedition = "2024"\n' > cargo/git-vendor/gpui_bench_metrics/Cargo.toml
echo '{"package": null, "files": {}}' > cargo/git-vendor/gpui_bench_metrics/.cargo-checksum.json
