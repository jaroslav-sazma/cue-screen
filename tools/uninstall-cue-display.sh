#!/bin/sh
# Removes Cue: Detect & Display from this Mac: the agent in every session, its LaunchAgent, the
# app and its settings. Run it with sudo.
set -eu
if [ "$(id -u)" -ne 0 ]; then
	echo "Run this with sudo." >&2
	exit 1
fi
label=app.cue.display.agent
for uid in $(ps -axo uid=,comm= | awk '$2 ~ /\/loginwindow$/ && $1 != 0 { print $1 }' | sort -u); do
	launchctl bootout "gui/$uid/$label" 2>/dev/null || true
done
rm -f "/Library/LaunchAgents/$label.plist"
rm -rf "/Applications/Cue Display.app"
rm -rf "/Library/Application Support/Cue Display"
pkgutil --forget app.cue.display.pkg >/dev/null 2>&1 || true
echo "Cue: Detect & Display is removed."
