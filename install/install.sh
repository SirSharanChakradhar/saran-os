#!/bin/sh
# Saran OS installer for the TrimUI Brick. Run from the SD card: "Install Saran OS" in the
# stock menu's Apps. It copies Saran into the Brick's internal memory,
# makes the Brick start into it, and restarts. Your settings are kept when you update.
# Nothing on the SD card is changed. To go back: "Remove Saran OS" (uninstall.sh).
HERE="$(cd "$(dirname "$0")" && pwd)"
SRC="$HERE/system"
LOG="$HERE/install.log"
exec >"$LOG" 2>&1
set -x
echo "Saran OS install, $(date)"

fail() { echo "FAILED: $1"; sync; exit 1; }
[ "$(uname -m)" = "aarch64" ] || fail "this isn't an aarch64 device"
[ -f /usr/trimui/bin/runtrimui.sh ] || fail "no /usr/trimui/bin/runtrimui.sh: this isn't TrimUI firmware"
# (a Smart Pro has the same chip but another screen and buttons)
grep -q "Trimui Brick" /usr/trimui/bin/MainUI || fail "this isn't a TrimUI Brick: Saran OS is only for the Brick"
[ -x "$SRC/SaranPod.pak/saranpod-shell" ] || [ -f "$SRC/SaranPod.pak/saranpod-shell" ] || fail "the package is incomplete"
grep -q " /mnt/UDISK " /proc/mounts || fail "internal storage (/mnt/UDISK) isn't mounted"

SP=/usr/saranpod
UDS=/mnt/UDISK/saranpod
mkdir -p "$SP/bin" "$SP/data/settings" "$SP/data/private" "$SP/data/state" "$SP/data/cache" "$UDS/fonts" "$UDS/cuscon" "$UDS/wallpapers" || fail "can't write to internal memory"
chmod 700 "$SP/data/private"

# copy a file into place whole: to a temporary name, then renamed (safe while it runs)
put() { cp -f "$1" "$2.new" && chmod 755 "$2.new" && mv -f "$2.new" "$2" || fail "copying $1"; }

for b in "$SRC"/bin/*; do put "$b" "$SP/bin/${b##*/}"; done
for pak in "SaranPod.pak" "SaranPod Music.pak"; do
	mkdir -p "$SP/$pak/res"
	for f in "$SRC/$pak"/*; do
		[ -f "$f" ] && put "$f" "$SP/$pak/${f##*/}"
	done
	[ -d "$SRC/$pak/res" ] && cp -f "$SRC/$pak/res/"* "$SP/$pak/res/" 2>/dev/null
	# fonts and the (optional) icon pack live in internal storage, shared by both
	for d in fonts cuscon; do
		[ -L "$SP/$pak/res/$d" ] || rm -rf "$SP/$pak/res/$d"
		ln -sfn "$UDS/$d" "$SP/$pak/res/$d"
	done
done
# the fonts Saran ships, each family in its own folder (others you added stay)
for d in "$SRC"/fonts/*/; do
	d=${d%/}
	rm -rf "$UDS/fonts/${d##*/}"
	cp -a "$d" "$UDS/fonts/" || fail "copying fonts"
done
# wallpapers: added, never replacing one you have
for w in "$SRC"/wallpapers/*; do [ -f "$UDS/wallpapers/${w##*/}" ] || cp "$w" "$UDS/wallpapers/"; done
rm -rf "$SP/tools-extra" "$SP/tools" && cp -a "$SRC/tools-extra" "$SP/" || fail "copying tools"
# an update never changes how your Brick looks: whatever you left at the old defaults is
# written down as yours before the new defaults arrive
keep_look() {
	old="$SP/defaults"; mine="$SP/data/settings"
	[ -d "$old" ] || return 0
	for kv in look=glass mode=dark font=figtree lock-layout=Centre; do
		f=${kv%%=*}
		[ -s "$mine/$f" ] && continue
		if [ -s "$old/$f" ]; then cp "$old/$f" "$mine/$f"; else echo "${kv#*=}" > "$mine/$f"; fi
	done
	t="$mine/theme.cfg"
	[ -s "$t" ] && [ -n "$(tail -c 1 "$t")" ] && echo >> "$t"
	# (home_apps: no line means the usual order, so it is kept as an empty one)
	{ cat "$old/theme.cfg" 2>/dev/null; echo; echo "home_apps="; } | while IFS= read -r l; do
		case "$l" in "#"*) continue ;; *=*) ;; *) continue ;; esac
		grep -q "^${l%%=*}=" "$t" 2>/dev/null || echo "$l" >> "$t"
	done
}
keep_look
# Saran's defaults: replaced whole every time (your own settings are in data/, never touched)
rm -rf "$SP/defaults" && cp -a "$SRC/defaults" "$SP/" || fail "copying defaults"
put "$SRC/boot.sh" "$SP/boot.sh"
put "$SRC/home.sh" "$SP/home.sh"

# start-up: the firmware's runtrimui.sh starts Saran first. The original is kept (once) as
# runtrimui-original.sh, which runs when Saran is off or can't start.
B=/usr/trimui/bin
if [ ! -f "$B/runtrimui-original.sh" ]; then
	cp -f "$B/runtrimui.sh" "$B/runtrimui-original.sh" || fail "keeping the original start-up"
fi
put "$SRC/runtrimui.sh" "$B/runtrimui.sh"
# "Saran OS" in the stock menu (restarts into Saran when it was switched off)
mkdir -p /usr/trimui/apps/saranos && cp -f "$SRC/trimui-app/"* /usr/trimui/apps/saranos/ && chmod 755 /usr/trimui/apps/saranos/launch.sh
rm -f /mnt/SDCARD/saranpod-off
# SSH (public keys only): keys in SaranOS/authorized_keys on the card are added
if [ -s "$HERE/authorized_keys" ]; then
	mkdir -p /root/.ssh && chmod 700 /root/.ssh
	while read -r k; do
		[ -n "$k" ] && ! grep -qF "$k" /root/.ssh/authorized_keys 2>/dev/null && echo "$k" >> /root/.ssh/authorized_keys
	done < "$HERE/authorized_keys"
	chmod 600 /root/.ssh/authorized_keys
fi

echo "installed $(cat "$SRC/VERSION" 2>/dev/null)"
cp -f "$SRC/VERSION" "$SP/VERSION" 2>/dev/null
sync
# NOREBOOT=1: for testing, don't restart
[ -n "$NOREBOOT" ] && exit 0
sleep 1
reboot
