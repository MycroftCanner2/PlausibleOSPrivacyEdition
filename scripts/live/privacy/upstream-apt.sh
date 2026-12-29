#!/usr/bin/env bash
# Build-only, per-vendor trust roots. Do not install keys on the host.
set -euo pipefail
umask 022
[[ $# == 1 ]] || exit 2
keys="$1"
mkdir -p "$keys"
export GNUPGHOME="$keys/.gnupg"
mkdir -m 0700 "$GNUPGHOME"
trap 'rm -rf -- "$GNUPGHOME"' EXIT
fetch_key() {
    local vendor="$1" url="$2" expected="$3" fingerprints
    local raw="$keys/$vendor.download"
    curl --fail --silent --show-error --proto '=https' --max-time 45 --retry 2 "$url" -o "$raw"
    fingerprints="$(gpg --batch --with-colons --show-keys "$raw" | awk -F: '$1=="pub"{primary=1;next} primary && $1=="fpr"{print $10;primary=0}')"
    [[ "$fingerprints" == "$expected" ]] || { echo "Unexpected repository key for $vendor." >&2; exit 1; }
    gpg --batch --import "$raw" >&2
    gpg --batch --export "$expected" > "$keys/$vendor.gpg"
    [[ -s "$keys/$vendor.gpg" ]]
    chmod 0644 "$keys/$vendor.gpg"
    rm -f "$raw"
}
# Published Tor Project key, cross-checked against Prestium's apt keyring.
fetch_key tor https://deb.torproject.org/torproject.org/A3C4F0F979CAA22CDBA8F512EE8CBC9E886DDD89.asc A3C4F0F979CAA22CDBA8F512EE8CBC9E886DDD89
# The official PurpleI2P repository documented by i2pd; pin the primary key.
fetch_key i2pd https://repo.i2pd.xyz/r4sas.gpg 951928BB317024EFD053D73C66F6C87B98EBCFE2
# Published LibreWolf repository key: https://repo.librewolf.net/
fetch_key librewolf https://repo.librewolf.net/keyring.gpg 662E3CDD6FE329002D0CA5BB40339DD82B12EF16
