#!/bin/sh
# Undoes a Saran OS update that doesn't start. Written by the version being replaced (into
# /mnt/UDISK/saranpod/update) and run at every start-up, before Saran, by runtrimui.sh.
# "pending" says how far the update is:  installing 0 <new> <old>   or   trial <starts> <new> <old>
# Home removes it once it has run for a while. Only the firmware's own small toolbox is used.
U=/mnt/UDISK/saranpod/update
P=$U/pending
SP=/usr/saranpod
B=/usr/trimui/bin
[ -f "$P" ] || exit 0

put() { cp -p "$1" "$2.new" && mv -f "$2.new" "$2"; }

back() (
	# every file of $1, into $2 (each whole: to a temporary name, then renamed)
	mkdir -p "$2"
	for f in "$1"/* "$1"/.[!.]*; do
		n=${f##*/}
		[ -L "$f" ] && continue
		if [ -d "$f" ]; then back "$f" "$2/$n"; elif [ -f "$f" ]; then put "$f" "$2/$n"; fi
	done
)

undo() {
	read -r what n new old < "$P"
	# (no whole copy of the old version: the update had not begun to change anything)
	if [ -f "$U/previous/complete" ]; then
		back "$U/previous/system" "$SP"
		put "$U/previous/runtrimui.sh" "$B/runtrimui.sh"
		rm -f "$SP/tools/.stamp"
	fi
	echo "$new $old" > "$U/failed"
	sync
	rm -f "$P"
	rm -rf "$U/new"
	sync
}

read -r what n new old < "$P"
case "$1 $what" in
undo*) undo ;;
"boot installing") undo ;; # the power went during the install
"boot trial")
	n=$((n + 1))
	if [ "$n" -gt 3 ]; then undo; exit 0; fi
	echo "trial $n $new $old" > "$P.new" && mv -f "$P.new" "$P" && sync
	# a new version that never gets as far as Home is undone after three minutes
	( sleep "${WAIT:-180}"; [ -f "$P" ] && undo && ${RESTART:-reboot} ) > /dev/null 2>&1 &
	;;
esac
exit 0
