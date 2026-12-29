# Saran SDK

Everything you need to write an app for **Saran OS**, the music-first, button-driven OS for
the TrimUI Brick (1024×768, D-pad, A/B/X/Y, L1/R1, START, SELECT, MENU, no touch).

This guide is for **people and for AI coding assistants** alike. Each section starts with
the rule, then the code. If you are an AI assistant, read [For AI assistants](#for-ai-assistants)
first: it is the short version with nothing left out.

- Language: **Rust** (edition 2024). Apps are small native binaries.
- Target: `aarch64-unknown-linux-gnu`, glibc 2.28, built with `cargo-zigbuild`.
- The SDK is two crates in this repo:
  - **`saranpod-ui`** (`ui/`): the window, buttons, drawing kit and the design system.
  - **`saran-apps`** (`apps/`): the app kit (a ready-made list-and-pages app) and helpers.
- An app ships as a folder in `/mnt/SDCARD/Apps/<id>/` and through the Saran Store.

---

## 1. Set up

```sh
# Rust and the cross-compiler
rustup target add aarch64-unknown-linux-gnu
uv tool install cargo-zigbuild          # or: pip install cargo-zigbuild
git clone https://github.com/SirSharanChakradhar/saran-os && cd saran-os

# build one app (from the repo root: build/linklib holds the Brick's SDL2 to link against)
RUSTFLAGS="-L $PWD/build/linklib" cargo zigbuild --release \
    --target aarch64-unknown-linux-gnu.2.28 -p saran-apps --bin saran-<id>
```

The binary is `target/aarch64-unknown-linux-gnu/release/saran-<id>`.

**Names.** An app has one short lowercase `id`, used everywhere: `apps/src/bin/saran-<id>.rs`,
`store/apps/<id>/app.json`, `/mnt/SDCARD/Apps/<id>/`, and `/mnt/SDCARD/Saran/Data/<id>.cfg`.

---

## 2. Pick a model

| Your app is… | Model | You write | Template |
|---|---|---|---|
| Things in a list you can open: news, repos, networks, stations, results | **List app** (`Source`) | 4 functions | `apps/examples/template_list.rs` |
| Its own screen: a game, a tool, a dashboard, a player | **Screen app** (`Ui`) | a loop: keys, then draw | `apps/examples/template_screen.rs` |

Copy the template to `apps/src/bin/saran-<id>.rs` and start there. Real apps to read:

| App | Lines | Shows |
|---|---|---|
| `saran-hn.rs` | ~100 | the smallest complete list app: tabs, a page, comments |
| `saran-lobsters.rs`, `saran-news.rs` | small | feeds, HTML to text |
| `saran-podcasts.rs` | medium | lists inside lists (`opens_list`), playing media, `changes_lists` |
| `saran-wifi.rs`, `saran-bt.rs` | medium | reading the system |
| `saran-browser.rs` | large | a screen app with typing |

---

## 3. List apps: `saran_apps::Source`

You describe the data; the kit draws the title, the L1/R1 tabs, the list, scrolling,
"Loading…", errors, the item page and what each button does. Every `Source` call runs on a
**worker thread**, so you may fetch from the network or read files in it. The screen never
waits for you.

```rust
use saran_apps::{Item, Para, Source, agent, get_json, run};

struct Quakes;

impl Source for Quakes {
    fn name(&self) -> &str { "Earthquakes" }
    fn tabs(&self) -> Vec<String> { vec!["Today".into(), "This week".into()] }

    fn list(&self, tab: usize) -> Result<Vec<Item>, String> {
        let feed = ["all_day", "all_week"][tab];
        let v = get_json(&agent(), &format!(
            "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/{feed}.geojson"))?;
        Ok(v["features"].as_array().ok_or("bad answer")?.iter().take(50).map(|f| Item {
            id: f["id"].as_str().unwrap_or("").into(),
            title: f["properties"]["place"].as_str().unwrap_or("?").into(),
            sub: saran_apps::ago(f["properties"]["time"].as_i64().unwrap_or(0) / 1000),
            badge: format!("{:.1}", f["properties"]["mag"].as_f64().unwrap_or(0.0)),
        }).collect())
    }

    fn page(&self, item: &Item) -> Result<Vec<Para>, String> {
        Ok(vec![Para::Title(item.title.clone()), Para::Meta(item.sub.clone()),
                Para::Text(format!("Magnitude {}", item.badge))])
    }
}

fn main() { run(Quakes); }
```

### `Item`: one row

| Field | Shown as |
|---|---|
| `id` | not shown; yours, to find the thing again |
| `title` | the row's main line |
| `sub` | the grey line under it |
| `badge` | a short word or number in the row's circle (score, magnitude, rank) |

### `Para`: a piece of an item's page

`Title(text)`, `Meta(grey line)`, `Head(section heading)`, `Text(paragraph)`,
`Note(who, what)` (an indented comment with a name on top).

### `Source` methods

| Method | Required | When it runs | Return |
|---|---|---|---|
| `name()` | yes | the big title | `&str` |
| `tabs()` | yes | once; L1/R1 switch them (one tab is fine) | `Vec<String>` |
| `list(tab)` | yes | worker thread, on open and on Y (refresh) | `Ok(items)`, or `Err("plain words")` shown in the list |
| `page(item)` | yes | worker thread, on A | `Ok(paras)` |
| `open_label()` | no | the A hint in the list | default `"Read"` |
| `open(item, ui)` | no | A, on the screen thread, before the page | `true` if you handled it (played a video…) and no page should open |
| `start(tab, ui)` / `start_label()` | no | START in the list (search, add…) | `true` to reload the tab |
| `opens_list(item)` / `sublist(item)` / `sub_label()` | no | A opens a list of its own (a show's episodes) | B goes back |
| `changes_lists(item)` | no | after `open` changed data (subscribed, deleted) | `true` to reload |

### Helpers (`saran_apps::…`)

| Function | Does |
|---|---|
| `agent()` | an HTTP agent with sensible timeouts |
| `get_json(&agent, url)` | GET and parse JSON; `Err` is a short, friendly reason |
| `setting(file, key)` | read `key=value` from `/mnt/SDCARD/Saran/Data/<file>` (`#` lines are notes) |
| `data_path(file)` | the full path for your saved data (creates the folder) |
| `html_text(s)` | plain text from a bit of HTML: tags dropped, entities decoded |
| `ago(unix)` | "3h", "2d" |
| `short_num(n)` | "12.3k" |
| `short_err(e)` | a friendly reason from a raw error |

---

## 4. Screen apps: `saranpod_ui::app::Ui`

You own the loop: read buttons, change your state, draw **only when something changed**.

```rust
use saranpod_ui::app::{K, Ui, signalled};
use saranpod_ui::design::{color, size};
use saranpod_ui::gfx::{Align, F, H, W};
use std::time::Duration;

fn main() {
    let mut ui = Ui::new();
    let (mut n, mut dirty) = (0i32, true);
    loop {
        if signalled().is_some() { return; }                 // the system asked us to close
        for k in ui.keys(Duration::from_millis(250)) {       // waits up to 250 ms
            dirty = true;
            match k {
                K::B | K::Menu => return,                    // B closes, like every app
                K::A | K::Up => n += 1,
                K::Down => n -= 1,
                K::X => n = 0,
                _ => {}
            }
        }
        if !dirty { continue; }                              // nothing changed: draw nothing
        dirty = false;
        ui.backdrop(true, color::DIM_ART);                   // wallpaper, dimmed, + status bar
        ui.title("Counter", "left");
        ui.g.text(F::Bold, size::TITLE1 * 2.0, &n.to_string(),
                  W as f32 / 2.0, H as f32 / 2.0, color::WHITE, Align::Center);
        ui.hints(&[("B".into(), "Close".into()), ("X".into(), "Reset".into())],
                 &[("A".into(), "Add".into())]);
        ui.present();
    }
}
```

### `Ui`

| Method | Does |
|---|---|
| `Ui::new()` | opens the full-screen window, loads the fonts, the wallpaper and the user's accent |
| `keys(wait)` | the buttons pressed since last time (held keys repeat); waits at most `wait` |
| `backdrop(status, shade)` | the wallpaper with a dark shade over it, and the status bar when `status` |
| `title(text, "left" or "center")` | the screen's big title |
| `hints(left, right)` | tells the user what the buttons do (`("A", "Open")` pairs) |
| `present()` | shows the frame |
| `fresh()` | true on the first frame |
| `ui.g` | the drawing kit (`Gfx`), below |
| `ui.accent` | the colour the user chose |

`K`: `A B X Y L1 R1 Select Start Menu Up Down Left Right`.
`signalled()`: `Some(_)` when Saran asks the app to close (sleep, power off, Home).

### Drawing: `Gfx` (`ui.g`)

Coordinates are pixels, top-left origin, 1024×768. Colours are `0xAARRGGBB`; use the named
ones in `design::color`. Text `y` is the **baseline**.

| Call | Draws |
|---|---|
| `text(F::Bold/Semi/Med, size, s, x, y, colour, Align::Left/Center/Right)` | text; returns its width |
| `fit(font, size, s, max_w)` | `s` shortened with "…" to fit |
| `fonts.width(font, size, s)` | how wide `s` is |
| `rect(x, y, w, h, c)` | a rectangle |
| `pill(x, y, w, h, r, c)` | a rounded rectangle (r = h/2 for a capsule) |
| `circle(cx, cy, r, c)` / `ring(cx, cy, r, width, c)` | a disc / a circle outline |
| `pill_gradient(x, y, w, h, r, top, bottom)` | a rounded rectangle, top to bottom gradient |
| `line(&[(x, y), …], width, c)` | a polyline |
| `shadow(x, y, w, h, r, strength)` | a soft shadow under a shape |
| `image(&pixmap, x, y, w, h, r, alpha)` | a picture, rounded corners |
| `glyph(name, cx, cy, size, c)` | a built-in symbol (list below) |
| `arrow(cx, cy, size, c, "left"/"right"/"up"/"down")` | a chevron |

Glyphs: `up down left house playlist artist album recent heart shuffle now speaker apps games
gear sliders sun wifi drop bolt palette photo search plus moon earbuds earpods car headphones
bluetooth usb info dot tv airplay phone laptop book server gamepad remote memo sparkle check
xmark`. The fonts have no emoji or symbol glyphs (★, ↑): write words, or use a glyph.

### The design system: `saranpod_ui::design`

Every size and colour comes from here. Don't type your own: a test (`design_guard`) counts
hand-typed colours and text sizes in each file and fails if they grow.

| Name | Use |
|---|---|
| `size::CAPTION` 26 | the **smallest text anywhere** (labels, hints) |
| `size::BODY` 30 | reading text, list rows |
| `size::HEADLINE` 32 | a row's or card's main line |
| `size::TITLE3` 36 / `TITLE2` 44 / `TITLE1` 52 | section / screen / big titles |
| `color::WHITE`, `TEXT2`, `TEXT3`, `TEXT4` | text, from strongest to faintest |
| `color::BLUE GREEN RED ORANGE YELLOW PURPLE GRAY` | system colours (meaning, not decoration) |
| `color::FILL`, `FILL2` | faint fills |
| `MARGIN` 48 | the screen's side margin |
| `glass(g, x, y, w, h, r, tint)` | glass, **for controls only** (menus, sheets, the focused thing) |
| `focus(g, x, y, w, h, r)` | the focus glow; **focus never makes things grow** |
| `widget_card`, `widget_head` | a Home widget's card and header |
| `key_chip(g, x, y, h, "A")` | a button label chip |

---

## 5. Rules every app follows

**Buttons mean the same in every app.**

| Button | Does |
|---|---|
| A | open, choose, the main action |
| B | back; on the first screen, close the app |
| X | a second action (remove, reset, size) |
| Y | refresh, or bookmark / favourite |
| L1 / R1 | tabs, or page up / down |
| START | the app's own action: search, typing, settings |
| SELECT | reserved for Saran (Control Centre) |
| MENU | close the app from anywhere |

**Look** (from [design-guide.md](design-guide.md), Saran's study of Apple's guidelines):
- No text under **26 px**.
- **Glass is for controls**, never for content. Lists and text sit on the wallpaper.
- Focus is a **soft glow**. Nothing grows when focused.
- Motion is 100–150 ms and has a purpose. No idle animation loops.
- No boxes inside boxes. Space and alignment group things.
- Full width: there is no dock. Say what the buttons do with `ui.hints`.

**Behaviour:**
- **The screen never waits.** Network and disk work go on a thread (the list kit does this).
- **Draw only when something changed.** It saves battery: the Brick sleeps between frames.
- **Data goes in `/mnt/SDCARD/Saran/Data/<id>.cfg`** (`data_path`, `setting`), never in the
  app's folder: an update replaces that.
- **Errors in plain words**, with the fix when there is one ("Wi-Fi is off: turn it on in
  Control Centre").
- **Sound:** play through Saran's media service, so there is one sound at a time and the
  headphone buttons work. See `saran-podcasts.rs`.
- **Ask services the way they allow:** an open API or the user's own key. Don't pretend to
  be a desktop browser to get round a block.
- **No secrets in code.** Keys and passwords come from the user, in their `Data/<id>.cfg`.
- **Nothing that attacks** other people's networks or devices. Read-only by default.

---

## 6. What an app can and can't do

Every app in `/mnt/SDCARD/Apps` runs in a jail of its own (`sandbox/`): its own user, never
root. There is nothing to add to your code; just know what is there.

| An app has | An app doesn't have |
|---|---|
| the screen, the buttons, sound, the internet | the person's accounts, passwords and keys |
| its own folder, read-only | the rest of the SD card: music, photos, other apps' data |
| its own data at `/mnt/SDCARD/Saran/Data` (on the card: `Saran/Data/apps/<id>/`) | Home, other programs, the Wi-Fi password, the raw disks |
| Saran's look: dark or light, glass, accent, font, text size, 12-hour clock | any way to change the system's files |
| `notify::post` | other apps' notifications |

**Music.** An app may play web addresses (`radio:https://…`) and use play, pause, next and
seek. The person's library, searches, queue and what they are listening to are refused.

**Permissions.** Ask in `store/apps/<id>/app.json`, only for what the app is for:

| `"permissions"` | gives |
|---|---|
| `"bluetooth"` | the Bluetooth service; also sound to Bluetooth headphones for an app that opens the speaker itself |
| `"wifi"` | the Brick's Wi-Fi service, to scan |

The Store records them with a fingerprint of the app's folder when it installs it. If a file
in the folder changes, or the app was copied onto the card by hand, it still opens but has no
permissions. While you develop, record your copy yourself after each change:

```sh
saran-sandbox --trust /mnt/SDCARD/Apps/<id> owner bluetooth
```

**Keys.** If your app needs an API key, ask the person for it and keep it in the app's data.
Never put one in the code, the archive or a log: everything in the Store is public.

## 7. Try it on the Brick

The Brick runs SSH. Copy the binary into the app's folder (it appears in the App Library
at once):

```sh
ssh root@<brick> 'mkdir -p /mnt/SDCARD/Apps/<id>'
cat target/aarch64-unknown-linux-gnu/release/saran-<id> | \
    ssh root@<brick> 'cat > /mnt/SDCARD/Apps/<id>/saran-<id> && chmod 755 /mnt/SDCARD/Apps/<id>/saran-<id>'
```

The folder also needs `launch.sh`, `icon.png` and `config.json`; section 8 makes all three
(`target/store/<id>-<version>.tar.gz` is the finished folder; unpack it into `Apps/`).

**Test without touching the device:** write a button name to `/tmp/saranpod_cmd` on the
Brick (`echo a > /tmp/saranpod_cmd`; names: `a b x y l1 r1 start select menu up down left
right`) and Saran presses it for you. Logs are in `/mnt/UDISK/saranpod/logs/`.

---

## 8. Publish to the Store

1. `store/apps/<id>/app.json`:

   ```json
   {
     "id": "quakes",
     "name": "Earthquakes",
     "version": "1.0.0",
     "category": "Utilities",
     "developer": "Your name",
     "exec": "saran-quakes",
     "summary": "Earthquakes around the world today and this week, from the USGS.",
     "icon": { "from": "#c0392b", "to": "#4a0f0a", "text": "Q" }
   }
   ```

   `category`: Games, Music & Media, Reading, Create, Utilities, Connect or Developer. The
   icon is drawn for you: a gradient with 1–3 characters. `"draft": true` keeps it hidden.

2. `cargo run -p saranpod-tools --bin mkstore` checks the manifest, draws the icon, packs
   `target/store/<id>-<version>.tar.gz` and rewrites `store/catalog.json`.

3. Upload the archive to the `store` release and commit `store/`:
   `gh release upload store target/store/<id>-<version>.tar.gz --clobber`

**Updates:** a published version never changes. Raise `version` (1.0.0 → 1.0.1 for a fix,
1.1.0 for something new) and repeat 2–3. Users see **Update**; their `Data/` is kept.

Store apps also pass Saran's word filter: names and summaries with adult words are refused.

---

## For AI assistants

You are writing a Saran OS app. Do exactly this:

1. **Choose the model.** Data you can list → implement `saran_apps::Source` (copy
   `apps/examples/template_list.rs`). Anything else → a `Ui` loop (copy
   `apps/examples/template_screen.rs`). Put it at `apps/src/bin/saran-<id>.rs`.
2. **Read one real app first:** `apps/src/bin/saran-hn.rs` (list) or `saran-browser.rs`
   (screen). Match its style.
3. **Never hand-type colours or text sizes.** Use `saranpod_ui::design::{color, size}`. If a
   colour is missing, add a named constant to `ui/src/design.rs`. Run
   `cargo test -p saranpod-ui --test design_guard`; it must pass.
4. **Text ≥ `size::CAPTION` (26 px).** Fit long text with `g.fit(...)`; don't shrink it.
5. **Buttons:** A main action, B back/close, X second action, Y refresh/favourite, L1/R1
   tabs, START the app's own action, MENU close. Never use SELECT. Show them with `ui.hints`.
6. **Never block the draw loop.** Network and disk work on a thread (a `Source` already is
   one). Return `Err("plain words")` on failure; never `unwrap()` network results.
7. **Redraw only on change.** No loop that draws every frame while idle. Animate 100–150 ms,
   then stop.
8. **Focus is a glow, never a size change** (`design::focus`). Glass (`design::glass`) is
   for controls, not for content.
9. **No secrets, no personal data** in code, comments, commits or the Store summary. Read
   keys from `setting("<id>.cfg", "key")`.
10. **Build** with the command in section 1, from the repo root. Fix every warning you
    introduced.
11. **Publish** with section 8 only when the person asks.

Done means: it builds, `design_guard` passes, B closes it, nothing is under 26 px, and it
was tried on a Brick (or the person was told it wasn't).

---

## Where things are

| Path | What |
|---|---|
| `apps/src/lib.rs` | the app kit: `Source`, `Item`, `Para`, helpers, `run` |
| `apps/src/bin/` | the Store's apps (read them) |
| `apps/examples/` | the two templates |
| `ui/src/app.rs` | `Ui`, `K`, `signalled` |
| `ui/src/gfx.rs` | `Gfx`: text, shapes, images, glyphs |
| `ui/src/design.rs` | **the design system**: sizes, colours, glass, focus |
| `ui/src/widgets.rs` | shared pieces (lists, status bar, toasts, hints) |
| `docs/design-guide.md` | why the design is the way it is |
| `store/` | the Store's manifests and catalogue |
| `video/` | `saran-video`: full-screen video on the Brick's FFmpeg |
