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
# the tools the firmware leaves out (TrimUI 1.1.x has a small toolbox: no timeout, unzip,
# setsid, pkill, …), from Saran's own BusyBox; linked once per firmware, and last in PATH,
# so the firmware's own tools always come first. Apps get them too.
TOOLS="$SP/tools"
# (plus small stand-ins, in tools-extra, for the few that BusyBox build lacks)
STAMP="$(cat /etc/version 2>/dev/null) $(cat "$SP/VERSION" 2>/dev/null)"
if [ -x "$SP/bin/busybox" ] && [ "$(cat "$TOOLS/.stamp" 2>/dev/null)" != "$STAMP" ]; then
	rm -rf "$TOOLS" && mkdir -p "$TOOLS"
	for a in $("$SP/bin/busybox" --list); do
		command -v "$a" >/dev/null 2>&1 || ln -s ../bin/busybox "$TOOLS/$a"
	done
	for t in "$SP"/tools-extra/*; do
		[ -f "$t" ] && ! command -v "${t##*/}" >/dev/null 2>&1 && [ ! -e "$TOOLS/${t##*/}" ] && ln -s "../tools-extra/${t##*/}" "$TOOLS/${t##*/}"
	done
	echo "$STAMP" > "$TOOLS/.stamp"
fi
export PATH="$PATH:$TOOLS"
# stand-ins, in case the toolbox above is missing
command -v timeout >/dev/null 2>&1 || timeout() { shift; "$@"; }
command -v mountpoint >/dev/null 2>&1 || mountpoint() {
	[ "$1" = "-q" ] && shift
	grep -q " $(echo "$1" | sed 's/ /\\040/g') " /proc/mounts
}

# a step-by-step record of this start-up, kept in internal memory (survives a restart), so a
# start-up that gets stuck can be read afterwards; the one before is kept as boot-trace.old
TRACE=/mnt/UDISK/saranpod/boot-trace.log
mkdir -p /mnt/UDISK/saranpod && mv -f "$TRACE" "$TRACE.old" 2>/dev/null
exec 2>>"$TRACE"
# a plain prefix: the shell in TrimUI firmware 1.1.x traces the commands inside PS4 too, so a
# $(...) here re-expands itself forever and the start-up never gets past this line
PS4='+ '
set -x

# SSH first, before anything that touches the SD card, so the Brick can always be reached
# The firmware's own SSH server lets root in with a password every such Brick shares: it goes,
# and Saran's takes the port (keys only; Settings > Sharing > Remote Login turns it off).
( set +x; while :; do
	[ -x /etc/init.d/sshd ] && pidof sshd >/dev/null && /etc/init.d/sshd stop
	if grep -q ":0016 00000000:0000 0A" /proc/net/tcp; then sleep 30; else saranpod-sshd 22; sleep 2; fi
done ) &

# the SD card. The system mounts it a little after start-up (sometimes 10+ s), so everything
# that needs it runs in the background, as soon as it appears (up to 2 minutes)
# Saran's files by kind (docs/settings.md): settings/ (your choices), private/ (accounts,
# passwords, keys), state/ (what Saran records), cache/ (worked out again). Saran up to 1.0.1
# kept them all together in data/: moved once, splitting the files that mixed kinds.
D="$SP/data"
mkdir -p "$D/settings" "$D/private" "$D/state" "$D/cache" && chmod 700 "$D/private"
move_to() {
	dir=$1
	shift
	for f; do [ -e "$D/$f" ] && [ ! -e "$D/$dir/$f" ] && mv "$D/$f" "$D/$dir/$f"; done
}
move_to settings theme.cfg hw.cfg accent font look shape textsize style.cfg music-app hidden-apps homemode.cfg bt-icons ssh-off
move_to private navidrome.cfg adbkey claude-approvals
move_to state battery-log battery-cycles tz-auto homemode-said.txt
move_to cache place.cfg
rm -f "$D/pakstore-categories.txt" "$D/cache/pakstore-categories.txt"   # no longer used
ACCT='^(memos_url|memos_token|bridge|bridge_key|tv)='
if [ -f "$D/apps.cfg" ]; then
	# apps.cfg held the apps' options and the accounts: accounts go to private/
	grep -E "$ACCT" "$D/apps.cfg" >> "$D/private/accounts.cfg"
	grep -vE "$ACCT" "$D/apps.cfg" | grep -v '^#' >> "$D/settings/apps.cfg"
	rm -f "$D/apps.cfg"
fi
if grep -q '^recents=' "$D/settings/theme.cfg" 2>/dev/null; then
	# recently used apps are a record, not a choice
	[ -f "$D/state/recents.cfg" ] || grep '^recents=' "$D/settings/theme.cfg" > "$D/state/recents.cfg"
	sed -i '/^recents=/d' "$D/settings/theme.cfg"
fi
if grep -qE '^(mute|jack|sink)=' "$D/settings/hw.cfg" 2>/dev/null; then
	# the side switch, headphones and sound output are live state (sysd sets them again)
	[ -f "$D/state/hw-live.cfg" ] || grep -E '^(mute|jack|sink)=' "$D/settings/hw.cfg" > "$D/state/hw-live.cfg"
	sed -i -E '/^(mute|jack|sink)=/d' "$D/settings/hw.cfg"
fi
chmod 600 "$D"/private/* 2>/dev/null

mkdir -p "$LOGS_PATH" "$UD/shared" "$USERDATA_PATH/SaranPod"
mount --bind "$SP/data" "$USERDATA_PATH/SaranPod"     # Saran's settings, also at the old path
T="$SDCARD_PATH/Tools/$PLATFORM"
SYS=/mnt/UDISK/System   # the emulators (the card's .system folder), kept in internal memory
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
		# everything except the card's old SaranPod folder: in internal memory that path is
		# Saran's own data folder (mounted there above), so nothing may be copied over or removed
		ok=1
		for e in "$SDCARD_PATH/.userdata/"* "$SDCARD_PATH/.userdata/".[!.]*; do
			[ -e "$e" ] || continue
			if [ "${e##*/}" = "$PLATFORM" ]; then
				mkdir -p "$UD/$PLATFORM"
				for f in "$e/"* "$e/".[!.]*; do
					[ -e "$f" ] && [ "${f##*/}" != SaranPod ] && { cp -a "$f" "$UD/$PLATFORM/" || ok=0; }
				done
			else
				cp -a "$e" "$UD/" || ok=0
			fi
		done
		[ $ok = 1 ] && sync && touch "$UD/.moved-from-card"
	fi
	[ -f "$UD/.moved-from-card" ] && timeout 10 mount --bind "$UD" "$SDCARD_PATH/.userdata"
	# Saran's own folders, at the card paths older programs use
	for d in "SaranPod.pak" "SaranPod Music.pak"; do
		timeout 10 mkdir -p "$T/$d" && timeout 10 mount --bind "$SP/$d" "$T/$d"
	done
	# apps: Saran's stock apps live in internal memory (/mnt/UDISK/Apps); apps you add (copied,
	# or from the Pak Store) live on the card in Tools. The stock ones also show up in the
	# card's Tools folder, where pak apps and installers look.
	for p in /mnt/UDISK/Apps/*.pak; do
		[ -f "$p/launch.sh" ] || continue
		d="$T/${p##*/}"
		mountpoint -q "$d" || { timeout 10 mkdir -p "$d" && timeout 10 mount --bind "$p" "$d"; }
	done
	# card folders kept in internal memory because they are slow on a card (PortMaster): what is
	# in /mnt/UDISK/Card/Emus/tg5040 and /mnt/UDISK/Card/Roms shows at the same place on the card
	for p in "/mnt/UDISK/Card/Emus/$PLATFORM"/* /mnt/UDISK/Card/Roms/*; do
		[ -d "$p" ] || continue
		d="$SDCARD_PATH/${p#/mnt/UDISK/Card/}"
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
[ -f "$SP/data/settings/ssh-off" ] || grep -q ":0016 00000000:0000 0A" /proc/net/tcp || { echo "saranpod-sshd not up, starting dropbear"; "/mnt/UDISK/Apps/SSH Server.pak/bin/on-boot"; }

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
