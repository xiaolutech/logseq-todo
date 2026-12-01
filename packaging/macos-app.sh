#!/usr/bin/env bash
# Build, sign, and notarize the macOS app bundle.
#
# Signing and notarization are opt-in so pull requests from forks, which never
# receive repository secrets, still produce a runnable artifact:
#
#   APPLE_SIGNING_IDENTITY       "Developer ID Application: Name (TEAMID)"
#   APPLE_CERTIFICATE_P12        base64 of the exported .p12 (certificate + key)
#   APPLE_CERTIFICATE_PASSWORD   password used when exporting the .p12
#   APPLE_NOTARY_KEY_ID          App Store Connect API key ID
#   APPLE_NOTARY_ISSUER_ID       API key issuer ID (team keys only)
#   APPLE_NOTARY_KEY_P8          base64 of the AuthKey_<id>.p8 file
#
# Without APPLE_SIGNING_IDENTITY the bundle is ad-hoc signed, and without
# APPLE_NOTARY_KEY_ID it is not notarized. See packaging/README.md.
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd -- "$root"

app="Logseq Todo.app"
zip="Logseq Todo.zip"

work=""
keychain=""
original_keychains=()
cleanup() {
  if [[ -n $keychain ]]; then
    # codesign finds identities through the search list, so put it back.
    if (( ${#original_keychains[@]} )); then
      security list-keychains -d user -s "${original_keychains[@]}" 2>/dev/null || true
    fi
    security delete-keychain "$keychain" 2>/dev/null || true
  fi
  if [[ -n $work ]]; then
    rm -rf -- "$work"
  fi
}
trap cleanup EXIT

decode() {
  printf '%s' "$1" | openssl base64 -d -A -out "$2"
}

cargo build --release --locked

rm -rf -- "$app" "$zip"
mkdir -p -- "$app/Contents/MacOS"
cp -- target/release/logseq-todo "$app/Contents/MacOS/"
cp -- packaging/Info.plist "$app/Contents/"

if [[ -n ${APPLE_SIGNING_IDENTITY:-} && -n ${APPLE_CERTIFICATE_P12:-} ]]; then
  work=$(mktemp -d)
  keychain="$work/signing.keychain-db"
  password=$(openssl rand -hex 24)
  security create-keychain -p "$password" "$keychain"
  security set-keychain-settings -lut 21600 "$keychain"
  security unlock-keychain -p "$password" "$keychain"
  decode "$APPLE_CERTIFICATE_P12" "$work/certificate.p12"
  security import "$work/certificate.p12" -k "$keychain" -A \
    -P "${APPLE_CERTIFICATE_PASSWORD:-}" \
    -T /usr/bin/codesign -T /usr/bin/security
  # codesign builds the chain from the signing keychain alone, so copy in the
  # Developer ID intermediate when the .p12 does not carry it.
  security find-certificate -a -c "Developer ID Certification Authority" -p \
    "$HOME/Library/Keychains/login.keychain-db" /Library/Keychains/System.keychain \
    >"$work/intermediates.pem" 2>/dev/null || true
  if [[ -s $work/intermediates.pem ]]; then
    security import "$work/intermediates.pem" -k "$keychain" -T /usr/bin/codesign
  fi
  # Let codesign read the private key without an interactive prompt.
  security set-key-partition-list -S apple-tool:,apple:,codesign: \
    -s -k "$password" "$keychain" >/dev/null
  while IFS= read -r existing; do
    [[ -n $existing ]] && original_keychains+=("$existing")
  done <<<"$(security list-keychains -d user |
    sed -e 's/^[[:space:]]*//' -e 's/^"//' -e 's/"$//')"
  security list-keychains -d user -s "$keychain" "${original_keychains[@]}"
  sign_args=(--force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY")
else
  sign_args=(--force --sign -)
fi

# The timestamp service occasionally drops a request; retry before giving up.
sign() {
  local target=$1 attempt
  for attempt in 1 2 3; do
    codesign "${sign_args[@]}" "$target" && return 0
    sleep $((attempt * 10))
  done
  return 1
}
sign "$app/Contents/MacOS/logseq-todo"
sign "$app"
codesign --verify --strict --verbose=2 "$app"

if [[ -n ${APPLE_NOTARY_KEY_ID:-} && -n ${APPLE_NOTARY_KEY_P8:-} ]]; then
  key_dir=$(mktemp -d)
  key="$key_dir/AuthKey_$APPLE_NOTARY_KEY_ID.p8"
  decode "$APPLE_NOTARY_KEY_P8" "$key"
  notary=(--key "$key" --key-id "$APPLE_NOTARY_KEY_ID")
  if [[ -n ${APPLE_NOTARY_ISSUER_ID:-} ]]; then
    notary+=(--issuer "$APPLE_NOTARY_ISSUER_ID")
  fi
  ditto -c -k --sequesterRsrc --keepParent "$app" "$zip"
  xcrun notarytool submit "$zip" --wait "${notary[@]}"
  xcrun stapler staple "$app"
  xcrun stapler validate "$app"
  rm -f -- "$zip"
fi

ditto -c -k --sequesterRsrc --keepParent "$app" "$zip"
