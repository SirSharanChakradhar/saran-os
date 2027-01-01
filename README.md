<p align="center"><a href="https://sirsharanchakradhar.github.io/saran-os/"><img src="docs/images/logo.svg" width="112" alt="Saran OS"></a></p>

<h1 align="center">Saran OS</h1>

<p align="center"><b>A modern take on the iPod classic</b>, for the TrimUI Brick.<br>Real buttons, your own music, lossless sound and seventeen Now Playing styles. Written in Rust.</p>

<p align="center"><a href="https://sirsharanchakradhar.github.io/saran-os/"><img src="docs/images/try.svg" height="46" alt="Try it in your browser"></a></p>

<p align="center">
<a href="https://sirsharanchakradhar.github.io/saran-os/#install">Install</a> ·
<a href="docs/guide.md">Guide</a> ·
<a href="docs/sdk.md">Make an app</a> ·
<a href="docs/building.md">Build</a>
</p>

<a href="https://sirsharanchakradhar.github.io/saran-os/">
<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.webp">
<img src="docs/images/hero-light.webp" width="100%" alt="A TrimUI Brick running Saran OS. Click to press its buttons in your browser.">
</picture>
</a>

<p align="center"><a href="https://sirsharanchakradhar.github.io/saran-os/"><b>▶ Press the buttons yourself</b></a>: the website has a Brick that works, on a phone or a computer.</p>

## The idea

The iPod classic did one thing, fitted in a pocket, and the music on it was yours. Saran OS starts from there and adds what has changed since: lossless streaming from your own server, lyrics that follow the song, moving covers, Bluetooth, AirPlay, and the everyday apps a player never had. No feed, no adverts, no subscription.

## Now Playing, seventeen ways

<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/images/music-dark.webp">
<img src="docs/images/music-light.webp" width="100%" alt="Now Playing in the Cover, Lyrics, Noir and Queue styles">
</picture>

Your [Navidrome](https://www.navidrome.org) library or the songs on your SD card, with synced lyrics, lossless playback and [seventeen styles](https://sirsharanchakradhar.github.io/saran-os/#music) to choose from.

## Home

<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/images/home-dark.webp">
<img src="docs/images/home-light.webp" width="100%" alt="Home with widgets and apps, the Widgets page and Control Centre">
</picture>

Widgets over a grid of your apps. Every widget and icon sits on glass that bends the wallpaper behind it. Search, Control Centre and the App Library are one press away, and `.pak` apps work too.

## Apps for every day

<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/images/apps-dark.webp">
<img src="docs/images/apps-light.webp" width="100%" alt="Panchang, Weather, Calendar and Gallery">
</picture>

| Built in | From the Store |
|---|---|
| Clock, Calculator, Weather, Notes, Panchang, Calendar, Gallery, Files, Battery, Fitness, Flashlight | Browser, Radio, Podcasts, Videos, News, Hacker News, Lobsters, GitHub, Wi-Fi Scanner, Bluetooth Scanner |

## Features

| | |
|---|---|
| **Home and looks** | • Two Home layouts, with extra pages of apps<br>• Widgets in different sizes, on Home and on their own page<br>• Control Centre, and an App Library sorted into folders<br>• Search for apps, settings, songs, notes, sums and tithis<br>• Four looks: Glass, Noir, Liquid Clear and Liquid Tinted<br>• Dark, Light or None on every page<br>• Several apps open at once: Menu leaves one, Menu again shows them all<br>• 28 fonts, accent colours and your own wallpaper |
| **Music** | • Plays your Navidrome library, or songs on the SD card<br>• Lossless and hi-res FLAC<br>• 17 Now Playing styles<br>• Synced lyrics, favourites, play counts, playlists and Up Next<br>• Album Flow and moving album covers<br>• Plays to a TV or speaker over AirPlay and DLNA<br>• Keeps playing when you leave the app |
| **Apps** | • Clock, Calculator, Calendar, Weather, Notes and Files<br>• Panchang, Gallery, Battery, Fitness and Flashlight<br>• Store: Browser, Radio, Podcasts, Videos, News, Hacker News, Lobsters, GitHub, Wi-Fi and Bluetooth scanners<br>• Runs `.pak` apps, with their menus in Saran's style<br>• An SDK to make your own |
| **Connects to** | • Navidrome, for music<br>• Claude Code, to see usage and answer its questions<br>• Memos, for notes, reminders and to-dos<br>• Android TV, as a remote<br>• Your Wi-Fi: speed test and a list of devices |
| **Comfort** | • Home mode speaks the hour in Telugu, warns before Rahu Kalam and reads reminders<br>• Four text sizes and a warm screen for the night<br>• Colour filters for people who see colours differently<br>• Bluetooth, USB and wired sound<br>• StandBy clock while charging |
| **Private and safe** | • Your music password is used once and never kept<br>• Accounts and keys stay in a folder only the system can read<br>• Store apps run in a sandbox, and downloads are checked<br>• Remote login by public key only<br>• Your settings survive updates, and you can go back to stock |

### Navidrome

[Navidrome](https://www.navidrome.org) is a free music server you run at home, and Saran Music plays everything on it. Give it your home and internet addresses and it uses the right one by itself. You type your password once: Saran asks the server for its own key and forgets the password. [Set it up](docs/guide.md#navidrome)

### Claude Code

If you use [Claude Code](https://claude.com/claude-code) on your computer, its permission questions can appear on the Brick, where you allow or deny them with a button. You also see how much of your plan you have used. Nothing is ever allowed by itself. [Set it up](docs/guide.md#claude-bridge-on-your-pc)

## How fast is it?

| **1%** | **0.1 s** | **25 MB** | **30 s** |
|:---:|:---:|:---:|:---:|
| of the processor while the screen is still (it was 10%) | from a press on Home to the new picture | to download, 40 MB unpacked | to install |

Measured on a real Brick in December 2026. Saran draws only when something changes, wakes at once when you press a button, and keeps glass, blur and covers instead of drawing them again for every frame. Home is the next thing to make faster.

## A quick look

<p align="center"><a href="https://sirsharanchakradhar.github.io/saran-os/"><img src="docs/images/tour.gif" width="640" alt="A tour: Home, Widgets, Control Centre, Music and Now Playing"></a></p>

## Install

> [!IMPORTANT]
> This is an early version. Installing, starting and removing it have been tested, but not yet on a Brick that never had Saran. Keep a backup of your SD card, and please [open an issue](https://github.com/SirSharanChakradhar/saran-os/issues) if something goes wrong. Only for the TrimUI Brick.
>
> Already on Saran OS? Open **Store › Updates** instead.

1. **Back up** your SD card.
2. **Download** `saran-os-<version>.zip` from the [newest Saran OS release](https://github.com/SirSharanChakradhar/saran-os/releases).
3. **Unzip** it onto the top level of the SD card. It adds a `SaranOS` folder and an *Install Saran OS* app.
4. **Open** *Install Saran OS* on the Brick, in the stock menu under Apps.
5. **Wait** about half a minute. The Brick restarts into Saran.
6. **Connect** to Wi-Fi when the welcome asks. Saran then sets the time zone and downloads its icons by itself.

The [website](https://sirsharanchakradhar.github.io/saran-os/#install) has the same steps in more detail.

<details>
<summary><b>Updating, going back and SSH</b></summary>

- **Update:** Store › Updates on the Brick. Your settings stay, and a version that doesn't start properly is undone by itself.
- **Go back:** put an empty file named `saranpod-off` on the SD card and restart: the Brick starts the stock way. Then open *Remove Saran OS* to take it off completely.
- **SSH** works with a public key only. Put your key in `SaranOS/authorized_keys` before installing.
- The installer writes what it did to `SaranOS/install.log`.

</details>

## Written in Rust

| | |
|---|---|
| **Fast** | Compiled for the Brick, with no garbage collector, web views or Python on the device. Home, Settings and all the built-in apps are one 5 MB program. |
| **Safer by design** | Rust's compiler rules out whole kinds of memory bugs. The few parts that talk to the hardware directly are marked `unsafe`, so they are easy to find and check. |
| **Private** | Accounts and keys stay in a folder only the system can read, never on the SD card. Store apps run in a [sandbox](sandbox/). |

Drawn with SDL2 and tiny-skia. The rest is start-up scripts, and BusyBox for the command-line tools the firmware leaves out. How the parts fit together is in [docs/building.md](docs/building.md).

## Docs

[Guide](docs/guide.md) · [Every setting](docs/settings.md) · [Design guide](docs/design-guide.md) · [App SDK](docs/sdk.md) · [Store format](store/README.md) · [Building](docs/building.md)

## Licence and credits

Saran OS is [MIT](LICENSE). The Rust libraries it uses are listed with their licences in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

- Icons: [Cuscon](https://github.com/MiepHD/cuscon) by MiepHD, CC BY-NC-ND 4.0, downloaded unchanged
- Fonts: SIL Open Font License 1.1, with each family's `OFL.txt` in `assets/fonts`
- BusyBox: GPL-2.0, source noted in [assets/busybox](assets/busybox)
- Space pictures: NASA, ESA, CSA, STScI and JPL-Caltech

The screens here are real, taken from Saran running with made-up songs and notes. This is a personal project, not made or endorsed by Apple, TrimUI, NASA, Navidrome, Anthropic, or the Rust Project and Rust Foundation. iPod, iPod classic, Cover Flow and AirPlay are trademarks of Apple Inc. Rust is a trademark of the Rust Foundation.
