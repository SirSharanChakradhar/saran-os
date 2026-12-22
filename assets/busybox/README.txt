BusyBox 1.35.0, the static arm64 build from Debian 12 (package busybox-static,
version 1:1.35.0-4+deb12u1+b1), unchanged.

BusyBox is licensed under the GNU General Public License version 2 (see copyright).
Source: https://snapshot.debian.org/package/busybox/1:1.35.0-4+deb12u1/
and https://busybox.net/

Saran uses it only to fill in the tools the TrimUI firmware leaves out (timeout, unzip,
setsid, pkill, …): internal/boot.sh links the missing ones into /usr/saranpod/tools,
which comes last in PATH, so the firmware's own tools always come first.
