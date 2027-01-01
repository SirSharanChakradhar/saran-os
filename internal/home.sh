#!/bin/sh
# SaranPod home loop (installed as /usr/saranpod/home.sh, run by boot.sh).
# Returns when the card's own menu is wanted, on power-off/reboot, or after 3 quick crashes.
# Safe mode: create .userdata/tg5040/SaranPod/disable (or delete this file) to skip Saran's home screen.
# Saran runs from internal memory only: with no SD card (or a damaged one) Home still starts
PAK=/usr/saranpod/SaranPod.pak
DATA=/usr/saranpod/data
mkdir -p "$DATA"
[ -f "$DATA/disable" ] && exit 0
[ -x "$PAK/saranpod-shell" ] || exit 0

NEXT=/tmp/next
export SARANPOD_HOME=1
# Saran's journal (one file a day, kept): what opened, how it ended
J() { d=/mnt/UDISK/saranpod/logs/journal; mkdir -p "$d"; echo "$(date '+%m-%d %H:%M:%S') home: $*" >> "$d/$(date +%Y-%m-%d).log"; }
# keeps the hidden apps; started again if it ever stops
command -v saran-keeper >/dev/null 2>&1 && ( while :; do saran-keeper serve; sleep 10; done ) &
fails=0
while :; do
	rm -f "$NEXT" /tmp/saranpod_games
	start=$(cut -d. -f1 /proc/uptime)
	( cd "$PAK" && ./launch.sh )
	code=$?
	[ "$code" -ne 0 ] && J "Home screen ended with code $code"
	[ -f /tmp/poweroff ] || [ -f /tmp/reboot ] && exit 0   # the start-up loop handles these

	# crash guard: three quick failures in a row -> give up and let the card's menu run
	now=$(cut -d. -f1 /proc/uptime)
	if [ "$code" -ne 0 ] && [ $((now - start)) -lt 5 ]; then
		fails=$((fails + 1)); [ $fails -ge 3 ] && { J "Home screen failed 3 times in a row: falling back to the card's menu"; exit 0; }
		continue
	fi
	fails=0

	rm -f /tmp/saranpod_games   # Games does nothing until Saran has its own

	if [ -f "$NEXT" ]; then
		# an app chosen in SaranPod
		saranpod-sysd cpu performance
		CMD=$(cat "$NEXT"); rm -f "$NEXT"
		J "open $CMD"
		rm -f /tmp/saran-closing /tmp/poweroff /tmp/reboot
		t0=$(cut -d. -f1 /proc/uptime)
		# one of Saran's own apps may hide (code 88) and stay open behind Home
		if command -v saran-keeper >/dev/null 2>&1; then saran-keeper open "$CMD" 2>/tmp/saran-app-err.txt
		else eval "$CMD" 2>/tmp/saran-app-err.txt; fi
		code=$?
		# at once the wallpaper Home left (hw/src/fb.rs), not a black screen until Home is up
		if [ -f /tmp/saran-wall.raw ] && [ ! -f /tmp/poweroff ] && [ ! -f /tmp/reboot ]; then
			dd if=/tmp/saran-wall.raw of=/dev/fb0 bs=4096 seek="$(cut -d, -f2 /sys/class/graphics/fb0/pan)" conv=notrunc 2>/dev/null
		fi
		t1=$(cut -d. -f1 /proc/uptime)
		if [ "$code" -eq 88 ]; then
			J "app hidden after $((t1 - t0)) s"
		elif [ "$code" -ne 0 ]; then
			J "app ended with code $code after $((t1 - t0)) s; its last errors:"
			# ended by itself at once: Home says that it didn't open (shell/src/behind.rs)
			[ $((t1 - t0)) -lt 10 ] && [ "$code" -ne 143 ] && [ ! -f /tmp/saran-closing ] && echo "$CMD" > /tmp/saran-app-failed
			tail -n 15 /tmp/saran-app-err.txt | while IFS= read -r l; do J "  $l"; done
		else
			J "app closed after $((t1 - t0)) s"
		fi
		# an emulator that is told to close says "power off" (/tmp/poweroff): not when it was Saran
		# that closed it. When it was the person, holding Power in the game, the Brick goes off now
		if [ -f /tmp/saran-closing ]; then rm -f /tmp/saran-closing /tmp/poweroff /tmp/reboot
		elif [ -f /tmp/poweroff ] || [ -f /tmp/reboot ]; then J "switched off from the app"; exit 0; fi
		continue
	fi
	# plain exit (Menu held): fall through to the card's menu
	[ -f /tmp/saranpod_exit ] && { rm -f /tmp/saranpod_exit; exit 0; }
done
