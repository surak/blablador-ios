#!/bin/sh
# Signs a release's SHA256SUMS.txt with the release key, on the maintainer's computer: the last step of a release,
# after the Desktop and Xbox workflows have attached their builds. bla's updater, docs/install.sh and the apt
# workflow refuse a release whose SHA256SUMS.txt isn't signed by this key.
#
#   scripts/sign-release.sh vX.Y.Z
#
# The key: ~/.config/blablador/release-ed25519.pem, or BLA_RELEASE_KEY. It never goes to CI or GitHub. Its public
# half is pinned in cli/src/update.rs, docs/install.sh and .github/workflows/apt.yml; a new key goes there a release
# before it signs.
#
# What is signed is what this computer downloaded from the release just now: every file CI built must carry
# GitHub's attestation that this repository's workflows made it, and the files uploaded by hand (the Mac app and the
# Android app) are listed with their checksums for a last look. Then SHA256SUMS.txt and SHA256SUMS.txt.sig are
# uploaded, checked again as a user would, and the apt repository is published.
set -eu

REPO=surak/blablador-ios
TAG=${1:?usage: $0 vX.Y.Z}
case $TAG in v[0-9]*.[0-9]*.[0-9]*) ;; *) echo "not a release tag: $TAG" >&2; exit 2 ;; esac
KEY=${BLA_RELEASE_KEY:-$HOME/.config/blablador/release-ed25519.pem}
ROOT=$(cd "$(dirname "$0")/.." && pwd)

ssl=
for o in openssl /opt/homebrew/bin/openssl /usr/local/bin/openssl; do
    command -v "$o" >/dev/null 2>&1 && "$o" pkeyutl -help 2>&1 | grep -q rawin && { ssl=$o; break; }
done
[ -n "$ssl" ] || { echo 'needs OpenSSL 3 or newer (brew install openssl)' >&2; exit 1; }
[ -r "$KEY" ] || { echo "no release key at $KEY" >&2; exit 1; }

# The key must be the one the clients trust, or every update would be refused.
public=$("$ssl" pkey -in "$KEY" -pubout -outform DER | tail -c 32 | "$ssl" base64 -A)
grep -q "\"$public\"" "$ROOT/cli/src/update.rs" || { echo "the key at $KEY is not in RELEASE_KEYS (cli/src/update.rs)" >&2; exit 1; }

work=$(mktemp -d "${TMPDIR:-/tmp}/bla-sign.XXXXXX")
trap 'rm -rf "$work"' EXIT INT TERM
mkdir "$work/files"
gh release download "$TAG" -R "$REPO" -D "$work/files"
rm -f "$work/files/SHA256SUMS.txt" "$work/files/SHA256SUMS.txt.sig"

by_hand=
cd "$work/files"
for file in *; do
    case $file in
        *-macOS.dmg|*-macOS.zip|*-android.apk|*-android.aab) by_hand="$by_hand $file" ;;
        *) gh attestation verify "$file" -R "$REPO" >/dev/null || { echo "$file has no attestation from $REPO's workflows; not signing" >&2; exit 1; } ;;
    esac
done
echo "Attested: every file built by CI."
if [ -n "$by_hand" ]; then
    echo "Uploaded by hand, signed as they are on the release now:"
    for file in $by_hand; do shasum -a 256 "$file"; done
fi

# Two spaces between checksum and name, as sha256sum writes and every checker reads.
shasum -a 256 * | sort -k2 > "$work/SHA256SUMS.txt"
"$ssl" pkeyutl -sign -rawin -inkey "$KEY" -in "$work/SHA256SUMS.txt" | "$ssl" base64 -A > "$work/SHA256SUMS.txt.sig"
cd "$work"
gh release upload "$TAG" SHA256SUMS.txt SHA256SUMS.txt.sig --clobber -R "$REPO"

# As a user gets it.
mkdir check
gh release download "$TAG" -R "$REPO" -p SHA256SUMS.txt -p SHA256SUMS.txt.sig -D check
"$ssl" pkey -in "$KEY" -pubout -out release.pem
"$ssl" base64 -d -A -in check/SHA256SUMS.txt.sig -out signature.bin
"$ssl" pkeyutl -verify -pubin -inkey release.pem -rawin -in check/SHA256SUMS.txt -sigfile signature.bin
echo "$TAG: SHA256SUMS.txt is signed ($(wc -l < check/SHA256SUMS.txt | tr -d ' ') files)."

if [ "${BLA_NO_APT:-}" != 1 ]; then
    gh workflow run apt.yml -R "$REPO" -f tag="$TAG"
    echo "The apt repository is being published."
fi
