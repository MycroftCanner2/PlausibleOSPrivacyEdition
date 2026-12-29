#!/bin/sh
# Invoked inside the staging root before mmdebstrap discards apt metadata.
set -eu
export LC_ALL=C
for spec in 'tor https://deb.torproject.org/torproject.org' 'i2pd https://repo.i2pd.xyz/debian' 'firefox-esr https://packages.mozilla.org/apt'; do
    pkg=${spec%% *}
    origin=${spec#* }
    installed=$(dpkg-query -W -f='${Version}' "$pkg")
    candidate=$(apt-cache policy "$pkg" | awk '/Candidate:/ {print $2; exit}')
    [ -n "$candidate" ] && [ "$installed" = "$candidate" ] || {
        echo "Installed $pkg is not the current signed APT candidate." >&2; exit 1;
    }
    apt-cache madison "$pkg" | awk -F'|' -v version="$installed" -v origin="$origin" '
      { v=$2; gsub(/^[[:space:]]+|[[:space:]]+$/, "", v); s=$3; sub(/^[[:space:]]+/, "", s) }
      v==version && index(s, origin " ")==1 { found=1 }
      END { exit !found }' || {
        echo "$pkg version $installed is not present in its required upstream repository." >&2; exit 1;
    }
    printf 'Verified current upstream candidate: %s %s\n' "$pkg" "$installed"
done
