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
# Android app, by their exact release names) must be byte for byte the ones `make release` left in dist/. Then SHA256SUMS.txt and SHA256SUMS.txt.sig are
# uploaded, checked again as a user would, and the apt repository is published.
set -eu

REPO=surak/blablador-ios
TAG=${1:?usage: $0 vX.Y.Z}
case $TAG in v[0-9]*.[0-9]*.[0-9]*) ;; *) echo "not a release tag: $TAG" >&2; exit 2 ;; esac
KEY=${BLA_RELEASE_KEY:-$HOME/.config/blablador/release-ed25519.pem}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
VERSION=${TAG#v}

ssl=
for o in openssl /opt/homebrew/bin/openssl /usr/local/bin/openssl /opt/homebrew/opt/openssl@3/bin/openssl /usr/local/opt/openssl@3/bin/openssl; do
    command -v "$o" >/dev/null 2>&1 && "$o" pkeyutl -help 2>&1 | grep -q rawin && { ssl=$o; break; }
done
[ -n "$ssl" ] || { echo 'needs OpenSSL 3 or newer (brew install openssl)' >&2; exit 1; }
[ -r "$KEY" ] || { echo "no release key at $KEY" >&2; exit 1; }

work=$(mktemp -d "${TMPDIR:-/tmp}/bla-sign.XXXXXX")
trap 'rm -rf "$work"' EXIT INT TERM

# The key must be the one the clients trust, or every update would be refused. Each step writes a file and is
# checked on its own: sh has no pipefail, and an empty key would match any "" in the sources.
"$ssl" pkey -in "$KEY" -pubout -out "$work/release.pem" || { echo "can't read the release key at $KEY" >&2; exit 1; }
"$ssl" pkey -pubin -in "$work/release.pem" -outform DER -out "$work/release.der" || exit 1
public=$(tail -c 32 "$work/release.der" | "$ssl" base64 -A)
[ ${#public} -eq 44 ] || { echo "the key at $KEY is not an Ed25519 key" >&2; exit 1; }
grep -q "\"$public\"" "$ROOT/cli/src/update.rs" || { echo "the key at $KEY is not in RELEASE_KEYS (cli/src/update.rs)" >&2; exit 1; }
# The other two pins hold the key as PEM: the same bytes with their header, in base64.
pem=$("$ssl" base64 -A -in "$work/release.der")
[ ${#pem} -eq 60 ] || exit 1
for pin in docs/install.sh .github/workflows/apt.yml; do
    grep -q "$pem" "$ROOT/$pin" || { echo "the key at $KEY is not the one pinned in $pin" >&2; exit 1; }
done
mkdir "$work/files"
gh release download "$TAG" -R "$REPO" -D "$work/files"
rm -f "$work/files/SHA256SUMS.txt" "$work/files/SHA256SUMS.txt.sig"

cd "$work/files"
# The Mac and Android files must all be there: a list signed without one leaves its updates nothing to fetch.
for file in "Blablador-$VERSION-macOS.dmg" "Blablador-$VERSION-macOS.zip" "Blablador-$VERSION-android.apk"; do
    [ -f "$file" ] || { echo "$file is missing from the release; not signing" >&2; exit 1; }
done
for file in *; do
    case $file in
        "Blablador-$VERSION-macOS.dmg"|"Blablador-$VERSION-macOS.zip"|"Blablador-$VERSION-android.apk")
            # Not built by CI: it must be the maintainer's own build, still in dist/.
            cmp -s "$file" "$ROOT/dist/$file" || { echo "$file on the release is not dist/$file from this computer; not signing" >&2; exit 1; }
            echo "Matches dist/: $file" ;;
        *)
            # Made for this release by its own workflow: an attestation of an older release's file, uploaded again
            # under a new name, names another ref or another file.
            case $file in *xbox*|*Xbox*|*.msixbundle|*.appx*) workflow=xbox.yml ;; *) workflow=desktop.yml ;; esac
            gh attestation verify "$file" -R "$REPO" --signer-workflow "$REPO/.github/workflows/$workflow" \
                --source-ref "refs/tags/$TAG" --format json > "$work/attestation.json" 2>/dev/null ||
                { echo "$file has no attestation from $workflow for $TAG; not signing" >&2; exit 1; }
            grep -q "\"name\": *\"$file\"" "$work/attestation.json" ||
                { echo "$file's attestation is for another file; not signing" >&2; exit 1; } ;;
    esac
done
echo "Attested: every file built by CI."

# Two spaces between checksum and name, as sha256sum writes and every checker reads.
shasum -a 256 * > "$work/sums.unsorted"
sort -k2 "$work/sums.unsorted" > "$work/SHA256SUMS.txt"
cd "$work"
"$ssl" pkeyutl -sign -rawin -inkey "$KEY" -in SHA256SUMS.txt -out signature.new || exit 1
"$ssl" pkeyutl -verify -pubin -inkey release.pem -rawin -in SHA256SUMS.txt -sigfile signature.new >/dev/null ||
    { echo "the new signature doesn't verify; not uploading" >&2; exit 1; }
"$ssl" base64 -A -in signature.new -out SHA256SUMS.txt.sig
[ -s SHA256SUMS.txt.sig ] || exit 1
gh release upload "$TAG" SHA256SUMS.txt SHA256SUMS.txt.sig --clobber -R "$REPO"

# As a user gets it.
mkdir check
gh release download "$TAG" -R "$REPO" -p SHA256SUMS.txt -p SHA256SUMS.txt.sig -D check
"$ssl" base64 -d -A -in check/SHA256SUMS.txt.sig -out signature.bin
"$ssl" pkeyutl -verify -pubin -inkey release.pem -rawin -in check/SHA256SUMS.txt -sigfile signature.bin
echo "$TAG: SHA256SUMS.txt is signed ($(wc -l < check/SHA256SUMS.txt | tr -d ' ') files)."

if [ "${BLA_NO_APT:-}" != 1 ]; then
    gh workflow run apt.yml -R "$REPO" -f tag="$TAG"
    echo "The apt repository is being published."
fi
