#!/bin/bash
# update.txt for a release: "<version> <SHA-256 of the installer> <signature>". The helper checks it before it updates itself
# (src/update.rs).   SIGN_KEY="$(cat key.pem)" installer/sign.sh <version> <installer> > update.txt
# With no arguments: the public key that goes inside the helper.
set -euo pipefail
[ -n "${SIGN_KEY:-}" ] || { echo "SIGN_KEY is missing" >&2; exit 1; }
key() { printf '%s\n' "$SIGN_KEY"; }
if [ $# = 0 ]; then
  key | openssl ec -pubout -outform DER 2>/dev/null | tail -c 64 | od -An -v -tx1 | tr -d ' \n'
  exit
fi
what="$1 $(sha256sum "$2" | cut -d' ' -f1)"
numbers=$(printf '%s' "$what" | openssl dgst -sha256 -sign <(key) | openssl asn1parse -inform DER | sed -n 's/.*INTEGER *://p')
echo "$what $(for n in $numbers; do printf '%64s' "$n"; done | tr ' A-F' '0a-f')"
