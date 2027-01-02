# Saran OS guide

What everything does and how to set it up. New here? Start with [installing it](https://sirsharanchakradhar.github.io/saran-os/#install).

## What's in it

- **Home**: Settings › Home Screen has two. *Classic* is a menu, a big music card and two widgets.
  *Album Alive* is widgets and apps on a grid, with more pages when you need them.
  Widgets and icons are glass over your wallpaper.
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
- **Games** (App Library): **Last played** first, then your consoles. A console's games are a list
  with the game's box art beside it. Box art comes from the card: `Roms/<console>/.media/<game>.png`
  (also `Imgs/<console>/` and `images/`), named like the game's file; ports bring their own cover.
- **Games need emulators**, and Saran doesn't come with any. With a [NextUI](https://github.com/LoveRetro/NextUI)
  card in, Saran copies its emulators into the Brick once and uses those; the card's own files stay as they are.
- **Emulators you add** (`Emus/tg5040` on the SD card) show up in the App Library's Games folder.
  Open one with no games and it says which folder in `Roms` its games go in.
- **PortMaster works**: put [PORTS.pak](https://github.com/ben16w/minui-portmaster) in `Emus/tg5040` and
  its games show up under Ports. The first start unpacks a lot and can take 10 minutes or more on an old
  card. Internal memory is much faster: keep the same folders in `/mnt/UDISK/Card` instead
  (`Card/Emus/tg5040/PORTS.pak` and `Card/Roms/Ports (PORTS)`, files marked executable) and restart.
- **Your Immich photos** are a tab in Gallery (L1/R1). Add your server and an API key in Settings ›
  Accounts; a key that may only read and view (`asset.read`, `asset.view`) is enough to look.
  With `asset.delete` as well, X pressed twice on an open photo moves it to Immich's trash.
  A on a video plays it, sound and all.
- **Four looks** for every card and panel (Settings › Appearance): **Glass**, **Noir** (black
  cards with a thin bright rim), **Liquid Clear** (clear glass that bends the wallpaper at its edges) and **Liquid Tinted** (the same, darker).

## Arranging Home

Hold **A** on Home (*Album Alive*) to arrange it; **B** when you are done.

- **Move**: A picks up a widget or an app, the D-pad moves it, A puts it down. An app goes to
  any place, with empty ones between if you like (outlines show where it can go), and the others
  stay where they are. A widget can go anywhere, up or down; the apps make room. Past the left or right edge is the next page, and
  past the last page a new one.
- **On a widget**: X makes it small or big, Y changes it to another, START takes it off Home
  (Music stays). Add widgets from the Widgets page (D-pad left): Y on one puts it on Home.
- **On an app**: X takes it off Home (it stays in the App Library), Y adds one. Settings can move too, but not off
  the first page.
- **Rounds** are small circles with one fact each: battery, weather, the date, the moon, UV,
  humidity, the SD card or your next alarm. Y › Rounds adds one; it stands in an icon's place, so it
  goes anywhere too, and A opens its app. There is also a widget with four of them (eight when big).
- **Photos widget**: open a photo in Gallery (also an Immich one) and press START to put it on the
  widget, or take it off. It shows another one every hour, up to 24. A on the widget opens Gallery.

## Find my Brick

Lost it in the sofa? Write a memo with `#findmybrick` in Memos on your phone, and the Brick rings
loudly until you press a button. Turn it on in Settings › Apps › Find my Brick. It looks every
minute while the Brick is awake (on the charger with Home mode on, that is always).
In deep sleep, or switched off, it can't ring. It needs Memos and a Wi-Fi network it knows.

## Fitness: only the workouts you use

Write the ones you don't want to see in `Saran/Data/fitness/hidden.txt` on the card, one a line:
`flow_pick`, `morning_lymph`, `lymph_14`, `evening_lymph`, `bell_basics`, `swing_squat`,
`power_bell`, `reset5`, `hip_daily`, `hip_quick`. Their moves stay in Moves. Delete a line to get
one back.

## Leaving an app open

- **Menu** leaves an app open behind Home: Home's own (Store, Settings, Notes, Calendar and so on),
  Music, and Saran's Store apps. Open one again and you are where you left off, half-written note
  included. **B** closes an app.
- **Menu twice** shows the open apps. On Home, once is enough.
- **Hold Select** opens Control Centre over anything, games and paks too. Put it away with B and you
  are back where you were. Menu there shows the open apps, so in a game: hold Select, then Menu.
- **A light button** pauses a `.pak` or a game and takes you Home. Open it again and it goes on from
  the same spot. A few old programs can't be paused; those close, as before. So an app that shows no
  way out, or an empty page (Storiies with no albums in its own `storiies` folder), is never a trap.
- The left light button on Home shows everything that is open, as cards: A opens one, X closes it.
  (Settings can give the light buttons other jobs.)

A paused game is not a saved game: save in the game before you turn the Brick off.

## Passcode

Off until you choose one: **Settings › System › Passcode**. It is six presses of the Brick's own
buttons (↑ ↓ ← → A B X Y L1 R1), so there is nothing to type.

- Home and Music ask for it when the Brick starts, and after the screen was off for longer than
  **Require passcode** allows: at once, or after 1, 5 or 15 minutes, 1 hour or 4 hours.
- **Lock screen**, just below, has a theme for the clock (Glass, White, Accent, Two-Tone, Light) and a
  layout (Centre, Large, Stacked, Corner, Cover, Duo). Any theme goes with any layout.
- The lock screen shows the time and what is playing; START plays and pauses it. Your first press of
  the code brings up its page.
- Home asks for it before it opens an app that is new here: one copied onto the card since you chose
  the code. Once allowed, it opens like any other. The Store's own installs don't ask.
- After five wrong tries there is a wait: 1 minute, then 5, 15 and 60.
- **Forgot it?** Put an empty file named `forgot-passcode` in the card's `Saran` folder and restart.
  The code goes, and your saved accounts and keys with it, so a stranger gains nothing by it.

What it is for: someone picking up your Brick. It does not encrypt anything: a person with a cable or
your SD card can still read files. A `.pak` or game handles its own screen, so it doesn't ask until you
come back to Home.

## Music

Saran Music plays your [Navidrome](https://www.navidrome.org) (Subsonic) library: playlists,
artists, albums, songs, recently added and favourites, with synced lyrics. Music keeps playing
in a small background service after you leave the app, and Home, Control Centre and the widgets
all show and control it.
**Album Flow** shows your albums as a row of covers in 3D, with reflections: the d-pad
glides through them, A opens one.

Your library and its covers are kept on the Brick, so pages open at once. Music asks the
server for a list again after Navidrome has scanned its folders, when you love a song, or
every ten minutes, and updates the page quietly. Menu leaves Music open behind Home; open it
again and you are where you left off.

**Download** (under Play on a playlist or album; Down from Play) saves its songs to the SD card.
They then play from the card, with or without Wi-Fi. Press it again to stop; it also stops by
itself when 500 MB are left. Holding Y on a row does the same for one song, album or playlist.

The mark on loved songs is a heart or a star, in your accent colour (Music › Settings).

While a song is loaded its cover sits at the top of every page: press Up from the first row,
then A, for Now Playing.

### Now Playing, seventeen ways

Press SELECT on Now Playing (or both light buttons together) to change the style. Each one
follows the chosen look.

Classic, Cover, Glass, Minimal, Saran, Island, Card, Retro, Classic v2, Classic v3, Lyrics,
Square, Noir, StandBy, Tinted, Duo and Queue.

## Home mode

Turn on **Home mode** in Control Centre and, at home with a Bluetooth speaker connected, the
Brick speaks: the hour in Telugu, and in English Rahu Kalam a quarter of an hour ahead, your
[Memos](https://usememos.com) reminders (`#remind 6pm puja`, `#daily` to repeat) and your
unticked `- [ ]` to-dos at 9 and 18. It's all on the device: [Piper](https://github.com/rhasspy/piper)
voices in `Saran/Voice` on the card, no cloud. The music dips while it speaks.
The Brick stays awake for this on the charger, or while the speaker is connected outside quiet
hours; otherwise it sleeps as usual and the battery lasts. Settings in
`homemode.cfg` (home network, quiet hours 22-7, voices, to-do hours; see [docs/settings.md](settings.md)).

## When something doesn't work

**Settings › System › Report a problem** writes `Saran-report.txt` onto the SD card and opens it
to read: which device and version this is, and the crashes and failed apps of the last three
days with their last errors. Addresses, network names, accounts, passwords and the names of
your files are taken out. Nothing is sent by itself: read it, then add it to an
[issue](https://github.com/SirSharanChakradhar/saran-os/issues) if you want help.
An app that closes by itself as it opens says so on Home.

## Saran apps

Built in, with a widget each and their settings in **Settings › Apps** (or START inside the app).

| App | What it does |
|---|---|
| Clock | World clock, alarms, stopwatch with lap times, timer (Y: ring at the end, or stop the music, for falling asleep to it). An alarm can repeat on the days you pick; when it rings, A stops it and any other button snoozes it for 9 minutes. It rings over games and wakes the Brick from sleep, but not when the Brick is powered off. Volume: Settings › Apps › Clock |
| Calculator | A calculator with a history tape |
| Weather | Now, the next hours and seven days ([Open-Meteo](https://open-meteo.com)); rain falling now comes from the radar ([RainViewer](https://www.rainviewer.com)). Fresh every 10 minutes, no key needed |
| Notes | Your [Memos](https://usememos.com) notes: read them, and write new ones |
| Panchang | Tithi, nakshatra, yoga, karana, sunrise and sunset, Rahu Kalam and the other times of the day, worked out on the Brick itself. Settings › Apps › Panchang can send you the day at sunrise |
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
| Radio | Internet radio from the free [Radio Browser](https://www.radio-browser.info) directory: top stations in your country, All India Radio (Akashvani, when the country is India), your languages and genres, recent ones. Plays in Saran Music's background player (Home and Control Centre show it, marked LIVE) |
| Podcasts | Top shows in your country, search and topics from the free iTunes podcast directory. Subscribe to shows; episodes play in Saran Music's background player, straight from each show's own feed |
| Videos | YouTube through your own [Invidious](https://invidious.io) server (with invidious-companion): search, trending and your topics, full screen at 480p. The server finds the video; the Brick streams it straight from YouTube where YouTube allows that. Needs `server=` in `Saran/Data/videos.cfg` |
| Bluetooth Scanner | Bluetooth devices around you, closest first, with their kind and maker. It only listens |

The lists in these apps leave out anything with a word, phrase or web site you put in
`Saran/Data/hidden.txt` on the SD card, one a line.

**Make your own:** the [Saran SDK](sdk.md) (for people and AI assistants) covers both kinds of app, the drawing kit, the design system, the rules and the Store. [apps/README.md](../apps/README.md) is the short version.
The Store's format is in [store/README.md](../store/README.md).

## Navidrome

Set it up on the Brick in **Settings › Music**:

| Setting | What it is |
|---|---|
| Home address | The server on your home network, e.g. `http://192.168.1.10:4533` |
| Home Wi-Fi | The Wi-Fi name the home address is used on |
| Internet address | The same server from outside, e.g. `https://music.example.com` |
| Username, Password | Your Navidrome login, used once: Saran asks the server for an API key of its own and forgets the password. You can revoke the key on the server, under Players |
| Streaming quality | Original (lossless), MP3 320 or MP3 192 kbps |

Saran Music uses the home address while the Brick is on your home Wi-Fi and the internet
address everywhere else, and switches by itself when the Wi-Fi changes. With only one address
set, it always uses that one. **Test connection** shows whether the server answers.

The settings are kept in internal storage, in Saran's private folder
(`/usr/saranpod/data/private/navidrome.cfg`), never on the SD card. The password itself is never stored.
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
