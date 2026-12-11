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
sysroot=$(rustc --print sysroot)

# embed MANIFEST BINARY NAME: builds BINARY for the app's architectures and puts it in Resources as NAME.
embed() {
  local manifest=$1 binary=$2 name=$3
  export CARGO_TARGET_DIR="${manifest:h}/target"
  local built=() arch triple
  for arch in ${=ARCHS:-arm64}; do
    case $arch in
      arm64) triple=aarch64-apple-darwin ;;
      x86_64) triple=x86_64-apple-darwin ;;
      *) continue ;;
    esac
    if [ ! -d "$sysroot/lib/rustlib/$triple" ]; then
      echo "warning: Rust target $triple is not installed (rustup target add $triple); $name is built without $arch"
      continue
    fi
    "$cargo" build --release --quiet --manifest-path "$manifest" --target "$triple" --bin "$binary"
    built+=("$CARGO_TARGET_DIR/$triple/release/$binary")
  done
  if [ ${#built} -eq 0 ]; then
    echo "warning: no Rust target for $ARCHS; $name is not built"
    return 0
  fi
  local dest="$TARGET_BUILD_DIR/$UNLOCALIZED_RESOURCES_FOLDER_PATH/$name"
  # Xcode copies the shell-script bla over its file on every build, and this phase puts the real one back. When the
  # app is up to date Xcode does not sign it again, so the program must come back byte for byte as it was signed: one
  # signed anew has new bytes, and the app's seal no longer matches ("a sealed resource is missing or invalid", the
  # state every released app was in, whose updater then refused every update). So it is signed only when it changed,
  # and the signed copy is kept and reused.
  local cache="${DERIVED_FILE_DIR:-$TARGET_TEMP_DIR}/$name-embed"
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
}

embed "$root/cli/Cargo.toml" bla bla
# The Windows/Linux app, built for the Mac too: Homebrew links it as blablador-rust-gui.
embed "$root/desktop/Cargo.toml" blablador blablador-rust-gui
