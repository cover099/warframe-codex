#!/usr/bin/env bash
# Build Warframe Codex and install it for this user: binary, icon and launcher entry under
# ~/.local. Run again after any change to update the installed app.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
bin_dir="$HOME/.local/bin"
apps_dir="$HOME/.local/share/applications"
icon_dir="$HOME/.local/share/icons/hicolor/128x128/apps"

(cd "$root/app" && pnpm install --frozen-lockfile --silent && pnpm tauri build --no-bundle)

mkdir -p "$bin_dir" "$apps_dir" "$icon_dir"
# Replaced rather than overwritten in place, so a running copy keeps its old file.
install -m 755 "$root/target/release/warframe-codex" "$bin_dir/warframe-codex.new"
mv -f "$bin_dir/warframe-codex.new" "$bin_dir/warframe-codex"
install -m 644 "$root/app/src-tauri/icons/128x128.png" "$icon_dir/warframe-codex.png"
# Named after the app ID: the desktop shortcuts portal finds the app by this file name.
rm -f "$apps_dir/warframe-codex.desktop"
cat > "$apps_dir/io.github.cover099.warframe-codex.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Warframe Codex
Comment=Warframe companion: collection, rivens, rewards and market
Exec=$bin_dir/warframe-codex
Icon=warframe-codex
StartupWMClass=warframe-codex
Terminal=false
Categories=Utility;Game;
Keywords=Warframe;Riven;Relic;Prime;Platinum;
X-KDE-DBUS-Restricted-Interfaces=org.kde.KWin.ScreenShot2
Actions=overlay;

[Desktop Action overlay]
Name=Show over the game
Exec=$bin_dir/warframe-codex --toggle
DESKTOP
update-desktop-database "$apps_dir" 2>/dev/null || true
echo "Installed: $bin_dir/warframe-codex"
