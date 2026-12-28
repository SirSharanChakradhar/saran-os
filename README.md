# Saran OS

A small operating system for the **TrimUI Brick**: a home screen, a music player, Control
Centre, Settings and a set of everyday apps, all drawn in one design. Written in Rust (SDL2 +
tiny-skia): no web views, no Python on the device. It runs straight on the Brick's stock firmware
from internal memory, so it works with or without an SD card.

![Home](screenshots/home.jpg)

![Home, then Now Playing in six of its styles](screenshots/tour.gif)

| Widgets | Control Centre | App Library |
|---|---|---|
| ![Widgets](screenshots/widgets.jpg) | ![Control Centre](screenshots/control-centre.jpg) | ![App Library](screenshots/app-library.jpg) |

## Install

1. Download `saran-os-<version>.zip` from [Releases](https://github.com/SirSharanChakradhar/saran-os/releases)
   and unzip it onto the root of the Brick's SD card (it adds `SaranOS/` and an **Install Saran OS** app).
2. On the Brick, open **Install Saran OS** (in the stock menu, under Apps).
3. About half a minute later the Brick restarts into Saran.

Updating is the same: unzip the new version and open Install Saran OS again; your settings stay.
To go back, open **Remove Saran OS** from the stock menu (to reach it, put an empty file named
`saranpod-off` on the SD card and restart). SSH is public-key only: put your key in
`SaranOS/authorized_keys` before installing. The installer writes what it did to `SaranOS/install.log`.

On first start Saran sets the time zone from the internet, downloads the Cuscon icon pack in the
background, and has every look, style, wallpaper and font ready: nothing else to install.

To build the package yourself: build the device programs (see [Build](#build)), then
`cargo run -p saranpod-tools --bin mkrelease -- <version>` makes `target/saran-os-<version>.zip`.

## What's in it

- **Home**: a menu, a big music card with the whole cover over its own blurred colours, and a
  dock of your apps. Pin up to two widgets next to it.
- **Widgets** (D-pad left): weather, panchang, clocks, calendar, battery, Wi-Fi, storage, notes,
  flashlight and timer.
- **Control Centre**: Wi-Fi, Bluetooth, the music that's playing, brightness and volume, the
  audio output, restart, power off and screen off.
- **App Library** (D-pad right): apps sorted into folders, Saran's own apps first.
- **Spotlight** (X on Home): one search for everything. Apps and consoles, Settings pages,
  your music library (songs, albums, artists), today's panchang ("tithi", "rahu"), sums worked
  out as you type ("18% of 2400") and quick actions, with the best match on top.
- **Settings**: Wi-Fi, Bluetooth, sound, display, appearance, Home Screen, music, battery, apps,
  accounts and more, laid out like a phone's.
- **`.pak` apps work in Saran**: put them in `Tools/tg5040` on the SD card and they show up in
  the App Library, their menus drawn in Saran's style.
- **Three looks** for every card and panel (Settings › Appearance): **Glass**, **Noir** (black
  cards with a thin bright rim) and **Liquid** (clear glass that bends the wallpaper at its edges).

## Music

Saran Music plays your [Navidrome](https://www.navidrome.org) (Subsonic) library: playlists,
artists, albums, songs, recently added and favourites, with synced lyrics. Music keeps playing
in a small background service after you leave the app, and Home, Control Centre and the widgets
all show and control it.
**Album Flow** shows your albums as a row of covers in 3D, with reflections: the d-pad
glides through them, A opens one.

| | | |
|---|---|---|
| ![Music](screenshots/music.jpg) | ![Cover](screenshots/np-cover.jpg) | ![Classic](screenshots/np-classic.jpg) |

### Now Playing, fifteen ways

Press SELECT on Now Playing (or both light buttons together) to change the style. Each one
follows the chosen look. Shown here with AC/DC (24-bit FLAC).

| | | |
|---|---|---|
| ![Glass](screenshots/np-glass.jpg) | ![Lyrics](screenshots/np-lyrics.jpg) | ![Noir](screenshots/np-noir.jpg) |
| ![Island](screenshots/np-island.jpg) | ![Card](screenshots/np-card.jpg) | ![Classic v2](screenshots/np-classic-v2.jpg) |
| ![Saran](screenshots/np-saran.jpg) | ![Tinted](screenshots/np-tinted.jpg) | ![Retro](screenshots/np-retro.jpg) |

Classic, Cover, Glass, Minimal, Saran, Island, Card, Retro, Classic v2, Classic v3, Lyrics,
Square, Noir, StandBy and Tinted.

## Home mode

Turn on **Home mode** in Control Centre and, at home with a Bluetooth speaker connected, the
Brick speaks: the hour in Telugu, and in English Rahu Kalam a quarter of an hour ahead, your
[Memos](https://usememos.com) reminders (`#remind 6pm puja`, `#daily` to repeat) and your
unticked `- [ ]` to-dos at 9 and 18. It's all on the device: [Piper](https://github.com/rhasspy/piper)
voices in `Saran/Voice` on the card, no cloud. The music dips while it speaks. Settings in
`homemode.cfg` (home network, quiet hours 22-7, voices, to-do hours; see [docs/settings.md](docs/settings.md)).

## Saran apps

Built in, with a widget each and their settings in **Settings › Apps** (or START inside the app).

| | | |
|---|---|---|
| ![Saran apps](screenshots/saran-apps.jpg) | ![Clock](screenshots/app-clock.jpg) | ![Weather](screenshots/app-weather.jpg) |
| ![Panchang](screenshots/app-panchang.jpg) | ![Calendar](screenshots/app-calendar.jpg) | ![Battery](screenshots/app-battery.jpg) |
| ![Calculator](screenshots/app-calculator.jpg) | ![Files](screenshots/app-files.jpg) | ![Settings](screenshots/settings.jpg) |

| App | What it does |
|---|---|
| Clock | World clock, stopwatch with lap times, timer |
| Calculator | A calculator with a history tape |
| Weather | Now, the next hours and seven days ([Open-Meteo](https://open-meteo.com), no key needed) |
| Notes | Your [Memos](https://usememos.com) notes: read them, and write new ones |
| Panchang | Tithi, nakshatra, yoga, karana, sunrise and sunset, Rahu Kalam and the other times of the day, worked out on the Brick itself |
| Calendar | A month with each day's tithi; Ekadashi, Purnima and Amavasya marked. The icon shows today's date |
| Flashlight | The screen and all fourteen of the Brick's lights, in white, warm or night red |
| Battery | Level, time left, today's charge as a curve, health, cycles and temperature |
| Files | The SD card and the Brick's own storage: browse, sort, read text files, delete files |

The place for weather and panchang comes from Settings › Apps, or else from the time zone
(India: Tirupati).

## Saran Store

Our own store: **App Library › Saran › Store**. Apps made for Saran install onto the SD card
in the Brick's own app format (`Apps/<id>/`), so they show up in the App Library under their
own category, and in the stock menu too. Every download is checked against
the catalog's SHA-256 and swapped in only once it is complete; X twice removes an app.

| App | What it does |
|---|---|
| Browser | A reading browser: search, web addresses, links and bookmarks, pages as clean text |
| Hacker News | Top, new, best, Ask and Show HN, with each story's text and top comments |
| Lobsters | The computing community, by tag, with comments |
| News | World, India, tech, science and space headlines, and the full article |
| GitHub | This week's fastest-rising projects (all, Rust, Python, TypeScript, Go) and the all-time greats, with their READMEs |
| Wi-Fi Scanner | Networks around you: signal, channel, band, security, and crowded channels |
| Radio | Internet radio from the free [Radio Browser](https://www.radio-browser.info) directory: top stations in your country, your languages and genres, recent ones. Plays in Saran Music's background player (Home and Control Centre show it, marked LIVE) |
| Podcasts | Top shows in your country, search and topics from the free iTunes podcast directory. Subscribe to shows; episodes play in Saran Music's background player, straight from each show's own feed |
| Videos | YouTube through your own [Invidious](https://invidious.io) server (with invidious-companion): search, trending and your topics, full screen at 480p. Needs `server=` in `Saran/Data/videos.cfg` |
| Bluetooth Scanner | Bluetooth devices around you, closest first, with their kind and maker. It only listens |

The lists in these apps leave out anything with a word, phrase or web site you put in
`Saran/Data/hidden.txt` on the SD card, one a line.

**Make your own:** the [Saran SDK](docs/sdk.md) (for people and AI assistants) covers both kinds of app, the drawing kit, the design system, the rules and the Store. [apps/README.md](apps/README.md) is the short version.
The Store's format is in [store/README.md](store/README.md).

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

## Navidrome

Set it up on the Brick in **Settings › Music**:

| Setting | What it is |
|---|---|
| Home address | The server on your home network, e.g. `http://192.168.1.10:4533` |
| Home Wi-Fi | The Wi-Fi name the home address is used on |
| Internet address | The same server from outside, e.g. `https://music.example.com` |
| Username, Password | Your Navidrome login |
| Streaming quality | Original (lossless), MP3 320 or MP3 192 kbps |

Saran Music uses the home address while the Brick is on your home Wi-Fi and the internet
address everywhere else, and switches by itself when the Wi-Fi changes. With only one address
set, it always uses that one. **Test connection** shows whether the server answers.

The settings are kept in internal storage, in Saran's private folder
(`/usr/saranpod/data/private/navidrome.cfg`), never on the SD card. Requests use Subsonic's salted token auth, so the password itself is never sent.
Songs in `/Music` on the SD card play without any server.

## More apps

Some widgets are small apps: press A on the tile to open them over the current screen.

| App | What it does |
|---|---|
| Claude | Shows your Claude plan usage (5-hour and weekly), and lets you **allow or deny** Claude Code's permission prompts from the Brick. |
| Speed Test | Measures download, upload and ping (Cloudflare), plus optional home-network speed. |
| LAN Devices | Lists the devices on your Wi-Fi, with names from your DNS (e.g. Pi-hole). |
| Memos | Shows recent notes from a [Memos](https://usememos.com) server. X posts what's playing. |
| TV Remote | Controls an Android TV over ADB (network debugging on). The Brick's buttons become the remote. |

Set them up in **Settings › Accounts**: the Claude bridge address and key (with a Test
button), the Memos address and access token, and the TV's address (`192.168.1.50:5555`).
They are kept in internal storage, in Saran's private folder (`/usr/saranpod/data/private`,
owner-only, never copied to the SD card). An optional home-network speed test address can be
added by hand to `settings/apps.cfg`: `speed_lan=http://your-server:3010/downloading`.

### Claude bridge (on your PC)

`saranpod-bridge` runs next to Claude Code and serves the Brick:

```sh
cargo install --path tools --bin saranpod-bridge   # or copy target/release/saranpod-bridge
saranpod-bridge key                                # put this in Settings › Accounts › Claude
saranpod-bridge serve                              # run it as a user service
```

Then in `~/.claude/settings.json` add a `PermissionRequest` command hook running
`saranpod-bridge hook`, and a `statusLine` command running `saranpod-bridge statusline` (that's
how the plan usage reaches it). On the Brick, open Claude and press Y ("Answer here").

The hook never allows anything by itself. If the bridge isn't running, the Brick isn't
answering, or nobody answers in 90 seconds, Claude Code shows its normal prompt.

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
(`Apps`, in the stock app format; `.pak` apps in `Tools/tg5040`). Every file and setting is listed in [docs/settings.md](docs/settings.md).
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
| `docs/` | [settings.md](docs/settings.md): every file and setting |
| `apps/` | apps for the Saran Store, and a ready-made reader they share |
| `store/` | the Store's catalog, app manifests and icons |
| `tools/` | PC-side helpers: `mkrelease`, Cuscon release, `saranpod-bridge`, `mkstore` |
| `sd/` | resources the home screen and Music carry (icons, icon list, fonts) |

## License

Saran is MIT, see `LICENSE`. The fonts are under the SIL Open Font License 1.1 (each family's
`OFL.txt`). The Cuscon icons are MiepHD's, under CC BY-NC-ND 4.0, downloaded unchanged. BusyBox
is GPL-2.0 (`assets/busybox`, with where its source is).
