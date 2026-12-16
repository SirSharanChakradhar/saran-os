#!/bin/sh
# Saran (the OS) start-up (installed as /usr/saranpod/boot.sh), called by /usr/trimui/bin/runtrimui.sh.
#   kernel -> stock services (Wi-Fi radio, USB/ADB, sound) -> this -> saranpod-sysd + SaranPod
# Only stock firmware tools and SaranPod's own programs are used.
# Exit 1 (before anything is started) hands over to the normal start-up from the SD card.
# Off switch: put a file named "saranpod-off" on the SD card.
SP=/usr/saranpod
LOG=/tmp/saranpod-boot.log
exec >>"$LOG" 2>&1
echo "saranpod boot $(cut -d' ' -f1 /proc/uptime)"
[ -x "$SP/SaranPod.pak/saranpod-shell" ] && [ -x "$SP/bin/saranpod-sysd" ] || exit 1

# Everything Saran needs lives in internal memory: the system (/usr/saranpod), apps
# (/mnt/UDISK/Apps) and app settings (/mnt/UDISK/userdata). The SD card holds your files
# (music, games, saves, wallpapers); with no card, or a damaged one, Saran still works.
# internal storage (apps, app settings, fonts and icons): wait for it (up to 5 s)
n=0; while ! grep -q " /mnt/UDISK " /proc/mounts && [ $n -lt 10 ]; do sleep 0.5; n=$((n + 1)); done

UD=/mnt/UDISK/userdata
export PLATFORM="tg5040"
export SDCARD_PATH="/mnt/SDCARD"
export USERDATA_PATH="$UD/$PLATFORM"
export LOGS_PATH="$USERDATA_PATH/logs" HOME="$USERDATA_PATH"
export LD_LIBRARY_PATH="/usr/trimui/lib:$LD_LIBRARY_PATH"
export PATH="$SP/bin:/usr/trimui/bin:$PATH"

# a step-by-step record of this start-up, kept in internal memory (survives a restart), so a
# start-up that gets stuck can be read afterwards; the one before is kept as boot-trace.old
TRACE=/mnt/UDISK/saranpod/boot-trace.log
mkdir -p /mnt/UDISK/saranpod && mv -f "$TRACE" "$TRACE.old" 2>/dev/null
exec 2>>"$TRACE"
PS4='+ $(cut -d" " -f1 /proc/uptime) '
set -x

# SSH first, before anything that touches the SD card, so the Brick can always be reached
( while :; do saranpod-sshd 22; sleep 2; done ) &

# the SD card. The system mounts it a little after start-up (sometimes 10+ s), so everything
# that needs it runs in the background, as soon as it appears (up to 2 minutes)
mkdir -p "$LOGS_PATH" "$UD/shared" "$USERDATA_PATH/SaranPod"
mount --bind "$SP/data" "$USERDATA_PATH/SaranPod"     # Saran's settings, also at the old path
T="$SDCARD_PATH/Tools/$PLATFORM"
SYS=/mnt/UDISK/System   # the emulators (NextUI's .system), kept in internal memory
mkdir -p /mnt/UDISK/Roms /mnt/UDISK/Saves /mnt/UDISK/Bios /mnt/UDISK/Cheats
card_setup() {
	# emulators: copied from the card into internal memory once, then shown at the card's
	# .system path (the emulator has some card paths built in)
	if [ ! -d "$SYS/$PLATFORM/cores" ] && [ -d "$SDCARD_PATH/.system/$PLATFORM/cores" ]; then
		echo "copying the emulators into internal memory"
		rm -rf "$SYS.new" && mkdir -p "$SYS.new" && cp -a "$SDCARD_PATH/.system/$PLATFORM" "$SDCARD_PATH/.system/res" "$SYS.new/" &&
			cp -a "$SDCARD_PATH/.system/version.txt" "$SYS.new/" 2>/dev/null; sync && mv "$SYS.new" "$SYS"
	fi
	[ -d "$SYS/$PLATFORM/cores" ] && timeout 10 mount --bind "$SYS" "$SDCARD_PATH/.system"
	# 1. app settings: moved from the card into internal memory once (the card copy stays as
	#    it was, unused), then shown at the card's .userdata path for apps that use it directly
	if [ ! -f "$UD/.moved-from-card" ] && [ -d "$SDCARD_PATH/.userdata" ]; then
		echo "moving app settings into internal memory"
		cp -a "$SDCARD_PATH/.userdata/." "$UD/" && rm -rf "$UD/$PLATFORM/SaranPod" && sync && touch "$UD/.moved-from-card"
	fi
	[ -f "$UD/.moved-from-card" ] && timeout 10 mount --bind "$UD" "$SDCARD_PATH/.userdata"
	# Saran's own folders, at the card paths older programs use
	for d in "SaranPod.pak" "SaranPod Music.pak"; do
		timeout 10 mkdir -p "$T/$d" && timeout 10 mount --bind "$SP/$d" "$T/$d"
	done
	# apps: Saran's stock apps live in internal memory (/mnt/UDISK/Apps); apps you add (copied,
	# or from the Pak Store) live on the card in Tools. The stock ones also show up in the
	# card's Tools folder, where NextUI and the Pak Store look.
	for p in /mnt/UDISK/Apps/*.pak; do
		[ -f "$p/launch.sh" ] || continue
		d="$T/${p##*/}"
		mountpoint -q "$d" || { timeout 10 mkdir -p "$d" && timeout 10 mount --bind "$p" "$d"; }
	done
	# the theme's wallpaper, kept in internal memory too
	[ -f "$SDCARD_PATH/bg.png" ] && cp -u "$SDCARD_PATH/bg.png" /mnt/UDISK/saranpod/bg.png
	echo "card ready"
}
# no card: a stand-in at /mnt/SDCARD showing the internal emulators, stock games and saves,
# so games (whose emulator has card paths built in) still play
no_card() {
	echo "no card: stand-in for /mnt/SDCARD"
	mount -t tmpfs -o size=1m,mode=755 saranpod-nocard "$SDCARD_PATH" || return
	for d in .system Roms Saves Bios Cheats; do mkdir -p "$SDCARD_PATH/$d"; done
	[ -d "$SYS/$PLATFORM/cores" ] && mount --bind "$SYS" "$SDCARD_PATH/.system"
	for d in Roms Saves Bios Cheats; do mount --bind "/mnt/UDISK/$d" "$SDCARD_PATH/$d"; done
}
card_mounted() { grep -q "^/dev/mmcblk[^ ]* $SDCARD_PATH " /proc/mounts; }
(
	# a card that is in gets mounted within a few seconds; with none, the stand-in goes up at once
	n=0; while [ -b /dev/mmcblk1p1 ] && ! card_mounted && [ $n -lt 240 ]; do sleep 0.5; n=$((n + 1)); done
	if card_mounted; then
		card_setup
	else
		no_card
		# a card put in later is mounted over the stand-in: set it up then
		while ! card_mounted; do sleep 5; done
		card_setup
	fi
) &

# 2. hardware (5 V rail, LEDs off, CPU policy, sound, backlight, display colour), then the daemon
syslogd -S
trimui_inputd &                       # stock: turns the buttons into a gamepad
saranpod-sysd init
( while :; do saranpod-sysd 2>>"$LOGS_PATH/saranpod-sysd.txt"; sleep 1; done ) &   # keys, side switch, jack, audio output, Wi-Fi/BT
( while :; do saranpod-media 2>>"$LOGS_PATH/saranpod-media.txt"; sleep 1; done ) &   # now playing, one sound at a time

# 3. SSH (saranpod-sshd; if it isn't listening on port 22 within 3 s, the old dropbear from the SD card as a safety net)
n=0; while ! grep -q ":0016 00000000:0000 0A" /proc/net/tcp && [ $n -lt 6 ]; do sleep 0.5; n=$((n + 1)); done
[ -f "$SP/data/ssh-off" ] || grep -q ":0016 00000000:0000 0A" /proc/net/tcp || { echo "saranpod-sshd not up, starting dropbear"; "/mnt/UDISK/Apps/SSH Server.pak/bin/on-boot"; }

set +x
exec 2>>"$LOG"
# 4. SaranPod, forever. If it ever stops, it is started again.
cd "$SP"
while :; do
	[ -f /tmp/poweroff ] && exec saranpod-sysd poweroff
	[ -f /tmp/reboot ] && exec saranpod-sysd reboot
	rm -f /tmp/saranpod_games /tmp/saranpod_exit /tmp/next
	"$SP/home.sh"
	[ -f /tmp/poweroff ] && exec saranpod-sysd poweroff
	[ -f /tmp/reboot ] && exec saranpod-sysd reboot
	sleep 1
done
