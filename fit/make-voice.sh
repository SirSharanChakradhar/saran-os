#!/bin/sh
# Make the coach's voice pack on a computer (the Brick is too slow to run Piper mid-workout).
#   1. list the phrases:  saran-fit --phrases > fit/voice-phrases.tsv   (key, language, text)
#   2. ./fit/make-voice.sh PIPER_DIR VOICES_DIR OUT_DIR
#      PIPER_DIR has the piper program (github.com/rhasspy/piper, 2023.11.14-2);
#      VOICES_DIR has en_US-lessac-medium.onnx and te_IN-padmavathi-medium.onnx (+ .json)
#   3. copy OUT_DIR/*.wav to /mnt/SDCARD/Saran/Data/fitness/voice/ on the Brick
set -e
PIPER=$1/piper; VOICES=$2; OUT=$3
LIST=$(dirname "$0")/voice-phrases.tsv
mkdir -p "$OUT"
for L in en te; do
	M=$VOICES/en_US-lessac-medium.onnx
	[ $L = te ] && M=$VOICES/te_IN-padmavathi-medium.onnx
	awk -F'\t' -v L=$L -v O="$OUT" '$2==L {t=$3; gsub(/90\/90/,"ninety ninety",t); gsub(/\\/,"\\\\",t); gsub(/"/,"\\\"",t); printf "{\"text\": \"%s\", \"output_file\": \"%s/%s.wav\"}\n", t, O, $1}' "$LIST" |
		"$PIPER" -m "$M" --json-input --length_scale 0.92 --sentence_silence 0.15 >/dev/null 2>&1
done
ls "$OUT" | wc -l
