#!/usr/bin/env bash
# Use a disposable Ubuntu runner. Keep the test repository and its trust root private to the test.
set -euo pipefail
work=$(mktemp -d)
trap 'sudo rm -rf "$work"' EXIT
chmod 755 "$work"
export HORUST_HOME="$work/profile"
mkdir -p "$HORUST_HOME"
echo "keep" > "$HORUST_HOME/settings.json"
echo "keep" > "$HORUST_HOME/library.db"
check_data() {
  test "$(cat "$HORUST_HOME/settings.json")" = keep
  test "$(cat "$HORUST_HOME/library.db")" = keep
}
deb=dist/horust-linux-x64.deb
tag="v$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml","rb"))["package"]["version"])')"
export GNUPGHOME="$work/gnupg"
mkdir -m 700 "$GNUPGHOME"
gpg --batch --passphrase '' --quick-generate-key 'Horust isolated APT test' ed25519 sign 1d
fingerprint=$(gpg --batch --with-colons --list-keys | awk -F: '$1=="fpr"{print $10;exit}')
python3 scripts/apt_repo.py "$tag" "$deb" "$work/repo" --fingerprint "$fingerprint"
gpg --dearmor -o "$work/keyring.gpg" "$work/repo/Horust.gpg"
chmod 644 "$work/keyring.gpg"
echo "deb [arch=amd64 signed-by=$work/keyring.gpg] file:$work/repo stable main" > "$work/horust.list"
mkdir -p "$work/lists/partial"
apt=(sudo apt-get -o "Dir::Etc::sourcelist=$work/horust.list" -o Dir::Etc::sourceparts=- -o "Dir::State::lists=$work/lists")
sudo apt-get install -y ./dist/horust-linux-x64.deb
check_data
desktop-file-validate /usr/share/applications/horust.desktop
test -f /usr/share/icons/hicolor/1024x1024/apps/horust.png
for binary in /usr/bin/horust /usr/bin/horust-mcp; do
  ldd "$binary" > "$work/ldd"
  if grep -q 'not found' "$work/ldd"; then cat "$work/ldd"; exit 1; fi
  "$binary" --version
done
sudo apt-get remove -y horust
check_data
"${apt[@]}" update
"${apt[@]}" install -y horust
# Repackage only the test copy with an older version to exercise a real upgrade.
dpkg-deb -R "$deb" "$work/old"
sed -i 's/^Version: .*/Version: 0.0.0/' "$work/old/DEBIAN/control"
dpkg-deb --build --root-owner-group "$work/old" "$work/old.deb"
sudo dpkg -i "$work/old.deb"
test "$(dpkg-query -W -f='${Version}' horust)" = 0.0.0
"${apt[@]}" install -y --only-upgrade horust
check_data
test "$(dpkg-query -W -f='${Version}' horust)" = "${tag#v}"
"${apt[@]}" remove -y horust
check_data
tar -xzf dist/horust-linux-x64.tar.gz -C "$work"
"$work/Horust-${tag#v}-linux-x64/horust" --version
"$work/Horust-${tag#v}-linux-x64/horust-mcp" --version
APPIMAGE_EXTRACT_AND_RUN=1 dist/horust-linux-x64.AppImage --version
check_data
