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
fails=0
while :; do
	rm -f "$NEXT" /tmp/saranpod_games
	start=$(cut -d. -f1 /proc/uptime)
	( cd "$PAK" && ./launch.sh )
	code=$?
	[ -f /tmp/poweroff ] || [ -f /tmp/reboot ] && exit 0   # the start-up loop handles these

	# crash guard: three quick failures in a row -> give up and let the card's menu run
	now=$(cut -d. -f1 /proc/uptime)
	if [ "$code" -ne 0 ] && [ $((now - start)) -lt 5 ]; then
		fails=$((fails + 1)); [ $fails -ge 3 ] && exit 0
		continue
	fi
	fails=0

	rm -f /tmp/saranpod_games   # Games does nothing until Saran has its own

	if [ -f "$NEXT" ]; then
		# an app chosen in SaranPod
		saranpod-sysd cpu performance
		CMD=$(cat "$NEXT"); rm -f "$NEXT"
		eval "$CMD"
		continue
	fi
	# plain exit (Menu held): fall through to the card's menu
	[ -f /tmp/saranpod_exit ] && { rm -f /tmp/saranpod_exit; exit 0; }
done
