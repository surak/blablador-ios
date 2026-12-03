#!/bin/zsh
# Xcode build phase (macOS): builds the Rust bla in cli/ for the app's architectures and puts it in the app's
# Resources in place of the bla shell script, signed like the app. Without cargo the script stays, and bla runs
# the Swift command line in the app instead.
set -eu
[ "${PLATFORM_NAME:-macosx}" = macosx ] || exit 0
root=${0:A:h:h}
cargo=$(command -v cargo || true)
if [ -z "$cargo" ]; then
  for c in "$HOME/.cargo/bin/cargo" $HOME/.rustup/toolchains/stable-*/bin/cargo(N); do
    [ -x "$c" ] && { cargo=$c; break; }
  done
fi
if [ -z "$cargo" ]; then
  echo "warning: cargo not found; the app keeps the shell-script bla (Swift command line)"
  exit 0
fi
export PATH="${cargo:h}:$PATH"
export CARGO_TARGET_DIR="$root/cli/target"
sysroot=$(rustc --print sysroot)
built=()
for arch in ${=ARCHS:-arm64}; do
  case $arch in
    arm64) triple=aarch64-apple-darwin ;;
    x86_64) triple=x86_64-apple-darwin ;;
    *) continue ;;
  esac
  if [ ! -d "$sysroot/lib/rustlib/$triple" ]; then
    echo "warning: Rust target $triple is not installed (rustup target add $triple); bla is built without $arch"
    continue
  fi
  "$cargo" build --release --quiet --manifest-path "$root/cli/Cargo.toml" --target "$triple"
  built+=("$CARGO_TARGET_DIR/$triple/release/bla")
done
if [ ${#built} -eq 0 ]; then
  echo "warning: no Rust target for $ARCHS; the app keeps the shell-script bla"
  exit 0
fi
dest="$TARGET_BUILD_DIR/$UNLOCALIZED_RESOURCES_FOLDER_PATH/bla"
# Xcode copies the shell-script bla over this file on every build, and this phase puts the real one back. When the
# app is up to date Xcode does not sign it again, so bla must come back byte for byte as it was signed: a bla signed
# anew has new bytes, and the app's seal no longer matches ("a sealed resource is missing or invalid" for
# Resources/bla, the state every released app was in, whose updater then refused every update). So the program is
# signed only when it changed, and the signed copy is kept and reused.
cache="${DERIVED_FILE_DIR:-$TARGET_TEMP_DIR}/bla-embed"
mkdir -p "$cache"
lipo -create "${built[@]}" -output "$cache/unsigned.new"
if [ -f "$cache/signed" ] && [ -f "$cache/unsigned" ] && cmp -s "$cache/unsigned.new" "$cache/unsigned"; then
  rm -f "$cache/unsigned.new"
else
  mv -f "$cache/unsigned.new" "$cache/unsigned"
  cp "$cache/unsigned" "$cache/signed"
  chmod 755 "$cache/signed"
  if [ -n "${EXPANDED_CODE_SIGN_IDENTITY:-}" ]; then
    codesign --force --sign "$EXPANDED_CODE_SIGN_IDENTITY" --options runtime --timestamp=none "$cache/signed"
  else
    codesign --force --sign - "$cache/signed"
  fi
fi
rm -f "$dest"
cp -p "$cache/signed" "$dest"
