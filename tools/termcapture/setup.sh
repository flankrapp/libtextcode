#!/bin/bash
# tools/termcapture/setup.sh: TermCapture's one-time setup, run by the
# owner from a Terminal window on the desktop (not over ssh), since macOS
# asks for the login password and shows the permission prompts there.
#
#   1. Creates a self-signed code-signing certificate, "TermCapture
#      Signing", in the login keychain, unless one exists. Signed with it,
#      TermCapture keeps its permissions across rebuilds.
#   2. Builds TermCapture.app signed with that certificate.
#   3. Runs TermCapture --check, which asks for Screen Recording and for
#      control of Terminal.
#
# Safe to run again: an existing certificate is kept.
set -euo pipefail

NAME="TermCapture Signing"
KEYCHAIN="$HOME/Library/Keychains/login.keychain-db"
HERE="$(cd "$(dirname "$0")" && pwd)"
OPENSSL=/usr/bin/openssl # LibreSSL: Homebrew's OpenSSL 3 writes .p12 files security cannot import

if [ -n "${SSH_CONNECTION:-}" ]; then
	echo "setup.sh: run this from a Terminal window on the desktop, not over ssh." >&2
	exit 1
fi

have_identity() {
	security find-identity -v -p codesigning "$KEYCHAIN" | grep -q "\"$NAME\""
}

if have_identity; then
	echo "== certificate: \"$NAME\" already exists, kept"
else
	echo "== certificate: creating \"$NAME\""
	work="$(mktemp -d)"
	trap 'rm -rf "$work"' EXIT
	cat >"$work/cs.cnf" <<EOF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $NAME
[ext]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
EOF
	"$OPENSSL" req -x509 -newkey rsa:2048 -nodes -days 3650 \
		-config "$work/cs.cnf" -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null
	# A throwaway passphrase, only to carry the key into the keychain.
	pass="$("$OPENSSL" rand -hex 16)"
	"$OPENSSL" pkcs12 -export -name "$NAME" \
		-inkey "$work/key.pem" -in "$work/cert.pem" \
		-out "$work/cs.p12" -passout "pass:$pass"
	security import "$work/cs.p12" -k "$KEYCHAIN" -P "$pass" -T /usr/bin/codesign >/dev/null
	unset pass
	echo "   trusting it for code signing, for this user only (macOS asks for your password)"
	security add-trusted-cert -p codeSign -k "$KEYCHAIN" "$work/cert.pem"
	rm -rf "$work"
	trap - EXIT
	if ! have_identity; then
		echo "setup.sh: the certificate was added but is not a valid signing identity:" >&2
		security find-identity -v -p codesigning "$KEYCHAIN" >&2
		exit 1
	fi
	echo "   done"
fi

echo "== building TermCapture.app signed with \"$NAME\""
TERMCAPTURE_SIGN_IDENTITY="$NAME" "$HERE/build.sh"

echo "== checking permissions (approve Screen Recording and control of Terminal if asked)"
if "$HERE/run.sh" --check; then
	echo "== ready: TermCapture can capture Terminal windows"
else
	cat <<EOF
== not ready yet. In System Settings > Privacy & Security:
   - Screen & System Audio Recording: turn TermCapture on
   - Automation: allow TermCapture to control Terminal
   then run this script again.
EOF
	exit 1
fi
