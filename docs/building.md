# Building Saran OS, and how it runs

## Build

You need Rust, [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) and an aarch64
`libSDL2-2.0.so.0` to link against (for example from Debian's arm64 `libsdl2-2.0-0` package),
symlinked as `build/linklib/libSDL2.so`.

```sh
RUSTFLAGS="-L $PWD/build/linklib" \
  cargo zigbuild --release --target aarch64-unknown-linux-gnu.2.28
cargo run -p saranpod-tools --bin mkrelease -- <version>   # target/saran-os-<version>.zip
```

### Fonts

Saran ships 28 free font families (Figtree by default; Inter, Lexend, Manrope, Outfit, Space
Grotesk, JetBrains Mono, Press Start 2P and more), chosen in Settings › Appearance › Font, plus
Noto fallback fonts for Indian and Southeast Asian scripts and emoji. They are in `assets/fonts/`,
each family in its own folder with its `OFL.txt` (SIL Open Font License).

### Icons

Saran uses MiepHD's [Cuscon](https://github.com/MiepHD/Cuscon) icons. On first start it downloads
the pack from this repo's `cuscon` release (checked against its SHA-256) into internal memory.
The icons are under CC BY-NC-ND 4.0: shared unchanged, with credit, not for sale. Until the
download finishes, apps use a small built-in set, their own icons or a letter tile.

To make that release from the Cuscon APK:

```sh
cargo run -p saranpod-tools --release --bin cuscon -- release <version>
```

Which icon an app gets is decided by its folder name, so an app keeps its icon when it is
deleted and installed again. The order is: `res/icons/app/<name>.png`, then the hand-picked list in
`res/app-icons.txt` (`App name = cuscon_icon`, or a `.png` path), then a pack icon with exactly the
app's name, then the app's own icon, then a word match. To change an icon, edit that list.

## How it runs

Saran is the Brick's whole system: **kernel -> stock firmware services -> Saran**. It lives in
the Brick's internal memory, and every program above the firmware is this repo's Rust:

| Program | Does |
|---|---|
| `saranpod-shell`, `saranpod-music` | home screen and apps, Music |
| `saranpod-sysd` (`sysd/`) | volume keys (MENU + volume = brightness, SELECT + volume = colour temperature), side mute switch, headphone jack, audio output (speaker / headphones / Bluetooth / USB DAC), CPU policy, LEDs, Wi-Fi and Bluetooth start-up, power off and restart |
| `saranpod-sshd` (`sshd/`) | SSH: public-key login, commands, terminal, SFTP/scp (built on [russh](https://github.com/Eugeny/russh)); turned on and off in Settings → Sharing → Remote Login |
| `saranpod-paks` (`paks/`) | runs `.pak` apps from the SD card, drawn in Saran's style (see below) |
| `saranpod-homemode` (`homemode/`) | Home mode's spoken hours, reminders and to-dos |
| `saranpod-hw` (`hw/`) | shared library: every setting file (`hw/src/conf.rs`), volume, backlight, display colour and calibration |

`saranpod-sysd status | vol <0-20> | bright <0-10> | cpu <mode> | wifi on/off | bt on/off | poweroff | reboot`
also work from a shell.

**Where things are kept:** Saran in `/usr/saranpod`; its defaults in `/usr/saranpod/defaults`; your
settings, accounts, records and cache in `/usr/saranpod/data/{settings,private,state,cache}`;
fonts, wallpapers and icons in `/mnt/UDISK/saranpod`. Apps you add live on the SD card
(`Apps`, in the stock app format; `.pak` apps in `Tools/tg5040`). Every file and setting is listed in [docs/settings.md](settings.md).
Updating replaces Saran and its defaults, never your settings.

Saran also brings the command-line tools the firmware lacks (BusyBox: `timeout`, `unzip`, `xz`,
`setsid`, `od`…, and small stand-ins for `pkill`, `nohup`, `bash`, `mountpoint`), added to `PATH`.

Safety: a file named `saranpod-off` on the SD card makes the Brick start the stock way; if
`saranpod-sshd` isn't listening within 3 s, a backup SSH server is started instead; ADB (stock)
always starts first.

### Pak apps in Saran's style

Many `.pak` apps are shell scripts that draw nothing themselves: they call small helper programs
for lists, messages, keyboards and progress. `saranpod-paks` answers to those helpers with the
same options and exit codes, and draws them in Saran's design (glass cards, switches, accent
colour, chosen font): lists become Settings-style lists with switches, messages become glass
cards, text entry gets Saran's keyboard, and loading screens get a glass progress card.

Saran starts every pak as `saranpod-paks run '<pak>/launch.sh'`. That puts Saran's helpers in place
of the ones the pak bundles (only while it runs; nothing on the SD card changes), runs the pak with
the environment paks expect (`DEVICE=brick`, `SYSTEM_PATH`, `ROMS_PATH`, …), and afterwards puts CPU,
LEDs, volume, brightness and colour back to Saran's settings. Apps with their own compiled screens
run unchanged in their own look.

Anything a pak leaves playing is remembered in `/tmp/saranpod-bg`; when Music starts playing it stops
those first, so two apps never play at once. `saranpod-paks background` lists them;
`saranpod-paks stop-background [name]` stops them.

## Layout

| Folder | What |
|---|---|
| `ui/` | shared design kit: drawing, glass, fonts, status bar, Now Playing styles |
| `shell/` | the home screen, Settings, Control Centre and the built-in apps |
| `music/` | the music app and its background service |
| `paks/` | `saranpod-paks`: runs `.pak` apps in Saran's style |
| `sysd/`, `sshd/`, `homemode/`, `hw/` | system service, SSH server, Home mode, shared settings and hardware library |
| `internal/` | start-up scripts, Saran's defaults (`internal/defaults`), command-line stand-ins |
| `install/` | the installer and uninstaller |
| `assets/` | fonts, BusyBox, wallpapers |
| `docs/` | [settings.md](settings.md): every file and setting |
| `apps/` | apps for the Saran Store, and a ready-made reader they share |
| `store/` | the Store's catalog, app manifests and icons |
| `tools/` | PC-side helpers: `mkrelease`, Cuscon release, `saranpod-bridge`, `mkstore` |
| `sd/` | resources the home screen and Music carry (icons, icon list, fonts) |
