#!/bin/bash
# Free, self-signed release identity. macOS ties Screen Recording access to the signing
# certificate, so every public build must use the same one. Only the public certificate is in Git.
set -euo pipefail
cd "$(dirname "$0")/../.."
public="${SILICON_SIGN_CERTIFICATE:-packaging/macos/signing.crt}"
bundle=com.github.gunter1235.silicon
fingerprint() {
    /usr/bin/openssl x509 -in "$public" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g'
}
case "${1:-}" in
create)
    # Usage: signing.sh create [keychain]. Run once. A second certificate would lose every grant.
    [[ ! -e "$public" ]] || { echo "$public already exists. Keep using it." >&2; exit 1; }
    keychain="${2:-$(security default-keychain | sed 's/^ *"//; s/"$//')}"
    umask 077
    work=$(mktemp -d "${TMPDIR:-/tmp}/silicon-sign.XXXXXXXX")
    trap 'rm -rf "$work"' EXIT
    cat > "$work/config" <<'CONFIG'
[req]
distinguished_name=name
x509_extensions=usage
prompt=no
[name]
CN=Silicon for macOS
[usage]
basicConstraints=critical,CA:false
keyUsage=critical,digitalSignature
extendedKeyUsage=critical,codeSigning
CONFIG
    /usr/bin/openssl req -x509 -newkey rsa:3072 -sha256 -nodes -days 7300 -config "$work/config" \
        -keyout "$work/key" -out "$work/crt" 2>/dev/null
    password=$(/usr/bin/openssl rand -hex 24)
    /usr/bin/openssl pkcs12 -export -inkey "$work/key" -in "$work/crt" -name "Silicon for macOS" \
        -out "$work/p12" -passout "pass:$password"
    security import "$work/p12" -f pkcs12 -k "$keychain" -P "$password" -T /usr/bin/codesign >/dev/null
    (umask 022; cp "$work/crt" "$public"; chmod 644 "$public")
    echo "Created $(fingerprint). Commit $public and back up the private key from Keychain Access."
    ;;
identity)
    [[ -f "$public" ]] || { echo "No release certificate at $public" >&2; exit 1; }
    fingerprint
    ;;
verify)
    # The requirement macOS saves with a grant. Any build that passes here keeps it.
    codesign --verify --deep --strict \
        -R="identifier \"${3:-$bundle}\" and certificate leaf = H\"$(fingerprint)\"" "$2"
    ;;
*)
    echo "Usage: signing.sh create [keychain] | identity | verify APP [identifier]" >&2
    exit 2
    ;;
esac
