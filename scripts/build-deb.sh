#!/usr/bin/env bash
set -euo pipefail

version="${1:?usage: build-deb.sh VERSION BIN_DIR OUT_DIR}"
bin_dir="${2:?usage: build-deb.sh VERSION BIN_DIR OUT_DIR}"
out_dir="${3:?usage: build-deb.sh VERSION BIN_DIR OUT_DIR}"

root="$(mktemp -d)"
trap 'rm -rf "$root"' EXIT

install -Dm755 "$bin_dir/token-trigger" "$root/usr/bin/token-trigger"
install -Dm755 "$bin_dir/tt" "$root/usr/bin/tt"
install -Dm644 README.md "$root/usr/share/doc/token-trigger/README.md"
install -Dm644 LICENSE "$root/usr/share/doc/token-trigger/copyright"

mkdir -p "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<EOF
Package: token-trigger
Version: ${version}-1
Section: utils
Priority: optional
Architecture: amd64
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: libc6
Maintainer: leni8ec <leni8ec@gmail.com>
Homepage: https://github.com/leni8ec/token-trigger
Description: Start subscription usage windows for AI coding agents
 Starts a rolling usage window with the smallest practical request through
 official provider CLIs, guards against spending while a window is active,
 and reports exact token usage.
EOF

mkdir -p "$out_dir"
deb="$out_dir/token-trigger_${version}-1_amd64.deb"
dpkg-deb --build --root-owner-group "$root" "$deb" >/dev/null
echo "$deb"
