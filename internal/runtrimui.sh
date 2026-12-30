#!/bin/sh

# becomes /usr/trimui/bin/runtrimui.sh on tg5040/tg3040
# (the firmware's start-up, plus: start Saran from internal memory first)

#wait for SDCARD mounted
mounted=`cat /proc/mounts | grep SDCARD`
cnt=0
while [ "$mounted" == "" ] && [ $cnt -lt 6 ] ; do
   sleep 0.5
   cnt=`expr $cnt + 1`
   mounted=`cat /proc/mounts | grep SDCARD`
done

# an update that doesn't start is undone first (saran-os: ota/src/guard.sh). Internal memory
# may take a moment to appear
cnt=0
while ! grep -q " /mnt/UDISK " /proc/mounts && [ $cnt -lt 10 ]; do sleep 0.5; cnt=`expr $cnt + 1`; done
[ -f /mnt/UDISK/saranpod/update/pending ] && [ -f /mnt/UDISK/saranpod/update/guard.sh ] && sh /mnt/UDISK/saranpod/update/guard.sh boot

# SaranPod on internal memory. Off switch: a file named "saranpod-off" on the SD card.
if [ -x /usr/saranpod/boot.sh ] && [ ! -f /mnt/SDCARD/saranpod-off ]; then
	/usr/saranpod/boot.sh && exit 0
fi

UPDATER_PATH=/mnt/SDCARD/.tmp_update/updater
if [ -f "$UPDATER_PATH" ]; then
	"$UPDATER_PATH"
else
	/usr/trimui/bin/runtrimui-original.sh
fi
