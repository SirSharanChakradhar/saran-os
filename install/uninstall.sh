#!/bin/sh
# Removes Saran OS from the Brick's internal memory and puts the firmware's own start-up back.
# Your Saran settings (and Saran's records, like battery history) are copied to
# SaranOS/saved-settings on the SD card first. Accounts and passwords (data/private) are not
# copied to the card: they are removed with Saran.
# Files on the SD card (music, games, Saran/Apps…) are not touched.
HERE="$(cd "$(dirname "$0")" && pwd)"
LOG="$HERE/uninstall.log"
exec >"$LOG" 2>&1
set -x
echo "Saran OS uninstall, $(date)"
B=/usr/trimui/bin
[ -f "$B/runtrimui-original.sh" ] || { echo "no runtrimui-original.sh: Saran's start-up wasn't installed by this installer, nothing changed"; exit 1; }
mkdir -p "$HERE/saved-settings" && for d in settings state; do [ -d "/usr/saranpod/data/$d" ] && cp -a "/usr/saranpod/data/$d" "$HERE/saved-settings/"; done
cp -f "$B/runtrimui-original.sh" "$B/runtrimui.sh.new" && chmod 755 "$B/runtrimui.sh.new" && mv -f "$B/runtrimui.sh.new" "$B/runtrimui.sh" && rm -f "$B/runtrimui-original.sh" || { echo "FAILED to restore the start-up"; exit 1; }
rm -rf /usr/trimui/apps/saranos /usr/saranpod /mnt/UDISK/saranpod
echo "removed"
sync
# NOREBOOT=1: for testing, don't restart
[ -n "$NOREBOOT" ] && exit 0
sleep 1
reboot
