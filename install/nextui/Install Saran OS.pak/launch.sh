#!/bin/sh
# "Install Saran OS" in NextUI's Tools: runs SaranOS/install.sh from the SD card.
exec sh "${SDCARD_PATH:-/mnt/SDCARD}/SaranOS/install.sh"
