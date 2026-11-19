#!/usr/bin/env bash
# Build TennoScope Local and install it for this user: binary, icon and launcher entry under
# ~/.local. Run again after any change to update the installed app.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
bin_dir="$HOME/.local/bin"
apps_dir="$HOME/.local/share/applications"
icon_dir="$HOME/.local/share/icons/hicolor/128x128/apps"

(cd "$root/app" && pnpm install --frozen-lockfile --silent && pnpm tauri build --no-bundle)

mkdir -p "$bin_dir" "$apps_dir" "$icon_dir"
# Replaced rather than overwritten in place, so a running copy keeps its old file.
install -m 755 "$root/target/release/tennoscope-local" "$bin_dir/tennoscope-local.new"
mv -f "$bin_dir/tennoscope-local.new" "$bin_dir/tennoscope-local"
install -m 644 "$root/app/src-tauri/icons/128x128.png" "$icon_dir/tennoscope-local.png"
# Named after the app ID: the desktop shortcuts portal finds the app by this file name.
rm -f "$apps_dir/tennoscope-local.desktop"
cat > "$apps_dir/local.tennoscope-local.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=TennoScope Local
Comment=Warframe companion: collection, rivens, rewards and market
Exec=$bin_dir/tennoscope-local
Icon=tennoscope-local
StartupWMClass=tennoscope-local
Terminal=false
Categories=Utility;Game;
Keywords=Warframe;Riven;Relic;Prime;Platinum;
X-KDE-DBUS-Restricted-Interfaces=org.kde.KWin.ScreenShot2
Actions=overlay;

[Desktop Action overlay]
Name=Show over the game
Exec=$bin_dir/tennoscope-local --toggle
DESKTOP
update-desktop-database "$apps_dir" 2>/dev/null || true
echo "Installed: $bin_dir/tennoscope-local"
