#!/bin/sh
# "Saran OS" in the stock TrimUI menu (installed as /usr/trimui/apps/saranos). The Brick is
# only in the stock menu when Saran was switched off (a "saranpod-off" file on the SD card)
# or Saran's start-up failed: this removes the off switch and restarts, so Saran starts.
rm -f /mnt/SDCARD/saranpod-off
chmod +x /usr/saranpod/boot.sh 2>/dev/null
sync
if [ -x /usr/saranpod/bin/saranpod-sysd ]; then
	/usr/saranpod/bin/saranpod-sysd reboot
fi
reboot
