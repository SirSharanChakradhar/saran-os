# Where Saran keeps things

Everything Saran stores belongs to one of five kinds. Each kind has its own folder,
so it's clear what a reset, a backup or an update does to it. The code declares every
file in one place, `hw/src/conf.rs`; this page is the same list in words.

| Kind | Folder | What's in it | Install / update | Reset |
|---|---|---|---|---|
| **Defaults** | `/usr/saranpod/defaults/` | Saran's value for every setting. Same for everyone. | Replaced whole | — |
| **Settings** | `/usr/saranpod/data/settings/` | The choices a person makes in Settings and Control Centre | Never touched | Deleted: everything goes back to the defaults |
| **Private** | `/usr/saranpod/data/private/` | Accounts, passwords and keys. Owner-only (700/600), never logged, never copied to the card | Never touched | Kept, unless the person signs out |
| **State** | `/usr/saranpod/data/state/` | What Saran records by itself | Never touched | Kept |
| **Cache** | `/usr/saranpod/data/cache/` | Things Saran can work out again | Never touched | Safe to delete at any time |

How a setting is read: **the person's value from `settings/`, else Saran's value from
`defaults/`** (same file name), else a last-resort value in the code. Deleting a file in
`settings/` puts those settings back to Saran's defaults.

Content that ships with Saran lives in `/mnt/UDISK/saranpod/` (internal memory): the
fonts, the wallpapers, the Cuscon icons downloaded on first start, and `music-cache` (the
library and covers Music has seen; safe to delete). Apps people
install live on the SD card (`Apps`, in the stock app format, and `.pak` apps in `Tools/tg5040`). Each Saran app keeps its own
data on the card in `Saran/Data`.

Saran up to 1.0.1 kept settings, accounts and records together in `data/`. `boot.sh` moves
them once and splits the files that mixed kinds (`apps.cfg`, `theme.cfg`, `hw.cfg`).

## Settings — `data/settings/` (defaults in `defaults/`)

### `theme.cfg` — Home (Settings › Home Screen, Display, Clock)

| Key | Default | Meaning |
|---|---|---|
| `title` | `Saran` | Name on Home's title card |
| `wallpaper` | `1` | Show the wallpaper |
| `wp` | *(empty: Saran's)* | Wallpaper file chosen |
| `follow_theme` | `0` | Take the accent colour from a theme on the SD card |
| `home_apps` / `home_more` | *(none)* | Home's apps in order (`;` between them); its extra pages (`|` between pages) |
| `home_row` / `home_rows` | *(none)* | The widgets of page 1; those of the extra pages (`\|` between pages). Each is `name@third.row`, `name:big@third.row` when big: `music@0.0,weather:big@1.2` |
| `clock12` | `0` | 12-hour clock |
| `clocks` | `0` | Show the world clock on Home |
| `world` | `Asia/Kolkata` | World Clock city |
| `datefmt` | `0` | Date format (index) |
| `home_boxes` / `lib_boxes` | `1` / `1` | A glass box behind each app's icon on Home / in the App Library's folders |
| `tiles` | `0` | Home menu as tiles instead of a list |
| `home` | `battery,calendar` | The two widgets on Home |
| `pins` | *(empty)* | Apps pinned to the dock |
| `led` | `0,1` | Left and right light buttons: Open apps, Now Playing |
| `autolock` | `2` | Auto-Lock after (index: 2 = 2 minutes) |
| `standby` | `1` | StandBy while charging |
| `standby_off` | `1` | Screen off in StandBy after (index) |

### `hw.cfg` — brightness, sound, colour, radios (Settings › Display, Sound; Control Centre)

| Key | Default | Meaning |
|---|---|---|
| `brightness` | `5` | 0–10 |
| `colortemp` | `20` | Warmth, 0–40 (20 = neutral) |
| `contrast` / `saturation` / `exposure` | `0` | Picture adjustments |
| `speaker` / `headphones` | `8` / `4` | Volume, 0–20 |
| `mute_volume` | `0` | Volume while the side switch is on |
| `cal` | `1,100,92,58` | Screen colour calibration: on, red/green/blue gain % |
| `wifi` / `bluetooth` | `1` / `1` | Radios on |

If the SD card already holds saved brightness, volumes and colour from another system, those
are used once, in place of these defaults.

### `apps.cfg` — the built-in apps (Settings › Apps)

| Key | Default | Meaning |
|---|---|---|
| `weather_place` | *(empty: from the time zone)* | Weather place by name |
| `weather` | *(empty)* | Weather place as `lat,lon,name` |
| `weather_units` | `c` | `c` or `f` |
| `calc_decimals` | *(empty: as needed)* | Calculator decimal places |
| `torch_leds` | `1` | Flashlight also lights the LEDs |
| `find` | `0` | Find my Brick: `1` looks for a call (`#findmybrick` in Memos) every minute while awake |
| `panchang_morning` | `0` | A notification at sunrise with the day's tithi, nakshatra and Rahu Kalam |
| `clocks` | `Asia/Kolkata,Europe/London,America/New_York` | Clock app's cities |
| `alarm_volume` | | How loud alarms get: `low`, empty for medium, or `high`. Half as loud in headphones |
| `store_url` | *(empty: Saran's catalogue)* | Saran Store catalogue address |
| `os_url` | *(empty: Saran's own)* | Where Saran OS updates are announced (they must be signed by Saran all the same) |
| `speed_lan` | *(empty)* | Speed test's home-network server |

### One-value files

| File | Default | Meaning |
|---|---|---|
| `look` | `glass` | `glass`, `noir` or `liquid` |
| `accent` | `red` | Accent colour |
| `standby-face` | `Duo` | StandBy's clock: `Duo`, `Calendar`, `Oversized`, `Bubbles` (L1 and R1 change it on StandBy) |
| `lock-theme` | `Glass` | The lock screen's clock: `Glass`, `White`, `Accent`, `Two-Tone`, `Light` |
| `lock-layout` | `Centre` | Where things are on it: `Centre`, `Large`, `Stacked`, `Corner`, `Cover`, `Duo` |
| `lock-after` | `60` | Seconds the screen may be off before the passcode is needed: `0`, `60`, `300`, `900`, `3600`, `14400` |
| `reduce-motion` | *(absent)* | While this file is there, screens fade instead of growing and sliding (Settings › Display) |
| `love` | `heart` | How a loved song is marked: `heart` or `star` |
| `mode` | `dark` | `dark`, `light`, `none` (Natural: clear glass) or `auto` (light from 6 am to 6 pm) |
| `vivid` | `8` | How vivid the wallpaper is, 0 to 15 (0 = the photo as it is) |
| `filter` | `off 6 1` | Colour Filters: `off`, `grey`, `protan`, `deutan`, `tritan` or `tint`, how strong (0 to 10), the tint's colour (0 to 11) |
| `font` | `figtree` | Font family (folder name under fonts) |
| `textsize` | `1` | Text size scale (0.9, 1, 1.12, 1.25) |
| `music-app` | `Saran Music` | App that opens for Music |
| `hidden-apps` | *(none)* | Apps hidden from the App Library, one per line |
| `bt-icons` | *(none)* | Icon chosen per Bluetooth device, `address=icon` |
| `dev-hud` | *(absent)* | Developer mode's readout: `on=1`, `place=` 0–3 (top left, top right, bottom left, bottom right), `show=fps,frame,cpu,mem,temp,batt,wifi` |
| `ssh-off` | *(absent)* | Present: Saran's SSH server stays off |

### `alarms.cfg` — alarms (Clock › Alarm)

One alarm a line: the time, seven marks for Monday to Sunday (`1` repeats that day; all `0` rings once),
and `on` or `off`. Example: `07:30 1111100 on`.

### `shape` — glass shape (Settings › Appearance)

`radius=12`, `smooth=15`, `tint=0`, `edge=7`, `bend=20`, `fringe=20`, `shine=20`, `blur=0`
(steps; Settings shows each one's range).

### `style.cfg` — Now Playing (long-press in Music)

`nowplaying=0` (Classic), `widget=0` (Cover).

### `homemode.cfg` — Home mode (Control Centre)

| Key | Default | Meaning |
|---|---|---|
| `on` | `0` | Home mode on |
| `wifi` | *(empty: Navidrome's home Wi-Fi)* | The home network |
| `speaker` | `bluetooth` | Speak only through a Bluetooth speaker, or `any` |
| `quiet` | `22-7` | Quiet hours |
| `hourly` / `rahu` | `1` / `1` | Say the hour; warn before Rahu Kalam |
| `todo` | `9,18` | Hours to read the Memos to-dos |
| `time_voice` / `say_voice` | `te_IN-padmavathi-medium` / `en_US-lessac-medium` | Piper voices |

## Private — `data/private/` (no defaults: each person's own)

| File | Holds |
|---|---|
| `accounts.cfg` | `memos_url`, `memos_token`, `bridge`, `bridge_key` (Claude), `ha_url`, `ha_token` (Home Assistant), `tv` (TV address) |
| `navidrome.cfg` | Navidrome server addresses, user, `api_key` (or `token` and `salt` on a server without keys), quality, home Wi-Fi. The password is used once and not kept |
| `passcode`, `passcode-tries`, `known-apps` | The passcode as a salted slow hash (never the code), wrong tries so far, and the apps allowed since it was chosen |
| `airplay-<id>.keys` | the keys from pairing with an AirPlay TV |
| `adbkey` | Saran's key for the TV remote |
| `claude-approvals` | Present: Claude approvals switched on |

## State — `data/state/` (Saran writes these)

| File | Holds |
|---|---|
| `battery-log` | Battery level every 10 minutes, last two days |
| `battery-cycles` | Charge cycles Saran has counted |
| `clock.json` | The timer, and the stopwatch with its laps |
| `recents.cfg` | Recently used apps |
| `hw-live.cfg` | Side switch, headphones plugged in, sound output |
| `tz-auto` | The time zone first start set, or `kept` |
| `homemode-said.txt` | What Home mode has said today |

## Cache — `data/cache/`

| File | Holds |
|---|---|
| `place.cfg` | Where the Brick is, from Weather (for Rahu Kalam) |

## Kept by the firmware, not Saran

Wi-Fi networks (`/etc/wifi`), Bluetooth pairings (`/etc/bluetooth`),
the time zone (`uci` system settings), SSH keys (`/root/.ssh`).

## Other places

- `data/disable`: present = don't start Saran's home screen (safe mode).
- `/mnt/SDCARD/saranpod-off`: the same, from the laptop with the card out.
- The uninstaller copies `settings/` and `state/` to `SaranOS/saved-settings` on the card.
  `private/` is left out, so passwords never land on the card.
