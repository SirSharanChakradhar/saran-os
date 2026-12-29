<p align="center"><a href="https://sirsharanchakradhar.github.io/saran-os/"><img src="internal/trimui-app/icon.png" width="96" alt="Saran OS"></a></p>

<h1 align="center">Saran OS</h1>

<p align="center">A small operating system for the <b>TrimUI Brick</b>.<br>Home, Music, Control Centre, Settings and everyday apps in one design, written in Rust.</p>

<p align="center">
<a href="https://sirsharanchakradhar.github.io/saran-os/"><b>Try it in your browser</b></a> ·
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

## Home

<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/images/home-dark.webp">
<img src="docs/images/home-light.webp" width="100%" alt="Home with widgets and apps, the Widgets page and Control Centre">
</picture>

Widgets over a grid of your apps. While music plays, Home takes the colours of the album. Search, Control Centre and the App Library are one press away, and `.pak` apps work too.

## Now Playing, seventeen ways

<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/images/music-dark.webp">
<img src="docs/images/music-light.webp" width="100%" alt="Now Playing in the Cover, Lyrics, Noir and Queue styles">
</picture>

Your [Navidrome](https://www.navidrome.org) library or the songs on your SD card, with synced lyrics, lossless playback and [seventeen styles](https://sirsharanchakradhar.github.io/saran-os/#music) to choose from.

## Apps for every day

<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/images/apps-dark.webp">
<img src="docs/images/apps-light.webp" width="100%" alt="Panchang, Weather, Calendar and Gallery">
</picture>

| Built in | From the Store |
|---|---|
| Clock, Calculator, Weather, Notes, Panchang, Calendar, Gallery, Files, Battery, Fitness, Flashlight | Browser, Radio, Podcasts, Videos, News, Hacker News, Lobsters, GitHub, Wi-Fi Scanner, Bluetooth Scanner |

## A quick look

<p align="center"><a href="https://sirsharanchakradhar.github.io/saran-os/"><img src="docs/images/tour.gif" width="640" alt="A tour: Home, Widgets, Control Centre, Music and Now Playing"></a></p>

## Install

> [!NOTE]
> The first public download isn't out yet. It will appear on the [Releases page](https://github.com/SirSharanChakradhar/saran-os/releases). Until then you can [build it yourself](docs/building.md) and follow the same steps.

1. **Back up** your SD card.
2. **Download** `saran-os-<version>.zip` from [Releases](https://github.com/SirSharanChakradhar/saran-os/releases).
3. **Unzip** it onto the top level of the SD card. It adds a `SaranOS` folder and an *Install Saran OS* app.
4. **Open** *Install Saran OS* on the Brick, in the stock menu under Apps.
5. **Wait** about half a minute. The Brick restarts into Saran.
6. **Connect** to Wi-Fi in Settings. Saran sets the time zone and downloads its icons by itself.

The [website](https://sirsharanchakradhar.github.io/saran-os/#install) has the same steps in more detail.

<details>
<summary><b>Updating, going back and SSH</b></summary>

- **Update:** unzip the new version and open *Install Saran OS* again. Your settings stay.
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

About 45,000 lines of Rust, drawn with SDL2 and tiny-skia. The rest is start-up scripts, and BusyBox for the command-line tools the firmware leaves out. How the parts fit together is in [docs/building.md](docs/building.md).

## Docs

[Guide](docs/guide.md) · [Every setting](docs/settings.md) · [Design guide](docs/design-guide.md) · [App SDK](docs/sdk.md) · [Store format](store/README.md) · [Building](docs/building.md)

## Licence and credits

Saran OS is [MIT](LICENSE). The Rust libraries it uses are listed with their licences in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

- Icons: [Cuscon](https://github.com/MiepHD/cuscon) by MiepHD, CC BY-NC-ND 4.0, downloaded unchanged
- Fonts: SIL Open Font License 1.1, with each family's `OFL.txt` in `assets/fonts`
- BusyBox: GPL-2.0, source noted in [assets/busybox](assets/busybox)
- Space pictures: NASA, ESA, CSA, STScI and JPL-Caltech

The screens here are real, taken from Saran running with made-up songs and notes. This is a personal project, not made or endorsed by TrimUI, NASA, or the Rust Project and Rust Foundation. Rust is a trademark of the Rust Foundation.
