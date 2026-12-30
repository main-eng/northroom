# Signs an update and writes the channel file its app reads, for the Windows setup and the Linux
# AppImage (DECISIONS.md, ADR-0010). Sourced by release-windows.sh, release-linux.sh and
# update-check.sh, with $here at apps/native. Needs python3, and minisign to sign.

# The key built into the app (core/src/update/signature.rs).
update_key="$here/core/src/update/update-key.pub"

# sign_update <file> <secret key file> <version> <minisig to write>: signs the file with its name
# and version, which the app checks. minisign asks for the key's password.
sign_update() {
  signed="file:$(basename "$1") version:$3"
  minisign -S -s "$2" -m "$1" -x "$4" -t "$signed" || return 1
  # The app takes only prehashed (BLAKE2b) signatures. minisign before 0.10 needs -H for that.
  if [ "$(sed -n 2p "$4" | cut -c1-2)" != RU ]; then
    minisign -S -H -s "$2" -m "$1" -x "$4" -t "$signed" || return 1
  fi
  [ "$(sed -n 2p "$4" | cut -c1-2)" = RU ]
}

# write_channel <channel file to write> <file> <version> [<minisig>]: electron-builder's channel
# format, with the signature.
write_channel() {
  sum=$(python3 -I -c 'import base64,hashlib,sys; print(base64.b64encode(hashlib.sha512(open(sys.argv[1],"rb").read()).digest()).decode())' "$2" | tr -d '\r') || return 1
  {
    echo "version: $3"
    echo "files:"
    echo "  - url: $(basename "$2")"
    echo "    sha512: $sum"
    echo "    size: $(wc -c < "$2" | tr -d ' ')"
    [ -z "${4:-}" ] || echo "    signature: $(base64 < "$4" | tr -d '\r\n')"
    echo "path: $(basename "$2")"
    echo "sha512: $sum"
    echo "releaseDate: '$(date -u +%Y-%m-%dT%H:%M:%S.000Z)'"
  } > "$1"
}

# Says why a release can't be signed here, or nothing.
why_unsigned() {
  if ! command -v minisign >/dev/null; then
    echo "minisign is not installed (brew install minisign, apt install minisign)"
  elif [ -z "${NR_MINISIGN_KEY:-}" ] || [ ! -f "$NR_MINISIGN_KEY" ]; then
    echo "NR_MINISIGN_KEY does not name the minisign secret key file"
  elif [ -z "$(tr -d '[:space:]' < "$update_key")" ]; then
    echo "the app has no update key yet ($update_key): the app would refuse every update"
  fi
}

# release_update <file> <version> <channel file name>: signs the file with NR_MINISIGN_KEY, checks
# the signature with the app's key, and writes <file>.minisig and the channel file beside it.
release_update() {
  sign_update "$1" "$NR_MINISIGN_KEY" "$2" "$1.minisig" ||
    { echo "minisign could not sign, or only the legacy way (use 0.10 or later)" >&2; return 1; }
  minisign -V -q -p "$update_key" -m "$1" -x "$1.minisig" ||
    { echo "the signature does not check against the app's key ($update_key)" >&2; return 1; }
  write_channel "$(dirname "$1")/$3" "$1" "$2" "$1.minisig"
}
