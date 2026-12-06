#!/bin/sh
# Builds TermCapture.app into target/termcapture/ and signs it with
# TERMCAPTURE_SIGN_IDENTITY, else with "TermCapture Signing" when that
# identity exists (setup.sh makes it), else ad hoc. The new bundle replaces
# the old one only once it is signed: over ssh the login keychain is
# locked, so signing fails there, and the old signed app, with the
# permissions granted to it, is kept.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
app="$repo/target/termcapture/TermCapture.app"
new="$repo/target/termcapture/TermCapture.new.app"
identity="${TERMCAPTURE_SIGN_IDENTITY:-}"
if [ -z "$identity" ] &&
    /usr/bin/security find-identity -v -p codesigning | grep -q '"TermCapture Signing"'; then
    identity="TermCapture Signing"
fi
rm -rf "$new"
mkdir -p "$new/Contents/MacOS"
cp "$here/Info.plist" "$new/Contents/Info.plist"
/usr/bin/swiftc -O -swift-version 5 -target arm64-apple-macosx15.0 \
    -o "$new/Contents/MacOS/TermCapture" \
    "$here/main.swift" "$here/Suite.swift" "$here/Child.swift" "$here/Capture.swift" \
    "$here/Profiles.swift"
if ! /usr/bin/codesign --force --sign "${identity:--}" \
    --identifier dev.libtextcode.termcapture "$new"; then
    rm -rf "$new"
    echo "build.sh: signing with \"$identity\" failed; $app is unchanged." >&2
    echo "  Over ssh the login keychain is locked: build from the desktop (setup.sh)." >&2
    exit 1
fi
rm -rf "$app"
mv "$new" "$app"
echo "$app (signed: ${identity:-ad hoc})"
