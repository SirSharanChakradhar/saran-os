# Making a Saran app

The full guide, with the API reference and rules for AI assistants, is the
[Saran SDK](../docs/sdk.md).

Saran apps are small Rust programs that share Saran's look: glass cards, the status bar,
button hints and the same buttons everywhere. You write what is new; the kit draws the rest.
An app goes from idea to the Store in four steps.

## 1. Pick a starting point

| Your app is… | Copy | You write |
|---|---|---|
| A list of things you can open (news, repos, networks, results) | `examples/template_list.rs` | four functions: name, tabs, list, page |
| Its own screen (a game, a tool, a dashboard) | `examples/template_screen.rs` | the drawing and the buttons |

Copy it to `src/bin/saran-<id>.rs`. The `id` is short, lowercase, and the same everywhere
(`saran-news.rs`, `store/apps/news/`, `news.app`).

Real apps to read: `saran-hn.rs` (about 100 lines), `saran-lobsters.rs`, `saran-news.rs`,
`saran-wifi.rs`, and `saran-browser.rs` (its own screen).

### Lists inside lists

When A on an item should open another list (a show's episodes, a folder's files), return
true from `opens_list` and give the items in `sublist`; B goes back. A on one of those calls
`open` (play it, …) or shows its `page`. If `open` changed what the lists show (subscribed,
deleted), return true from `changes_lists` and they reload. `saran-podcasts.rs` is the example.

### Video

`video/` (crate `saran-video`) plays video full screen on the Brick's own FFmpeg 6.1
(`libavcodec.so.60` and friends in `/usr/lib`), so apps don't ship a decoder. Call
`saran_video::player::play(ui, title, &|| Ok((video_url, Some(sound_url))))` from your
`Source::open`; it returns when the video ends or the user presses B. `saran-videos.rs` is
the example. To build it, copy the five FFmpeg libraries from the Brick's `/usr/lib` into
`build/linklib` (with `libavcodec.so` → `libavcodec.so.60` links and so on); the headers are
in `video/csrc/include`. It is a separate crate so the other apps build without FFmpeg.

## 2. Follow Saran's style

**Buttons mean the same thing in every app:**

| Button | Does |
|---|---|
| A | open, choose, the main action |
| B | back; on the first screen, close the app |
| X | a second action (remove, reset, links) |
| Y | refresh, or bookmark |
| L1 / R1 | tabs, or a page up / down |
| START | settings, or typing (an address, a search) |
| MENU | close the app from anywhere |

**Looks:** use the kit, not your own colours. `ui.backdrop` draws the wallpaper and status
bar, `ui.title` the big title, `ui.g.glass` a card, `wd::list` a list, `ui.hints` the
button pills, and `ui.accent` is the colour the user chose. Text is white (`wd::FG`) or grey
(`wd::DIM`). The fonts have no symbol glyphs such as ★ or ↑: write words.

**Behaviour:**
- Never make the screen wait. Network and file work go on a thread (the list kit does this
  for you).
- Draw only when something changed: it saves battery.
- Settings and saved data go in `/mnt/SDCARD/Saran/Data/<id>.cfg` (`saran_apps::setting`
  reads it). Never inside the app's own folder: an update replaces it.
- Say what went wrong in plain words ("Can't reach the internet", "Wi-Fi is off"), and say
  how to fix it when you can.
- Ask services for data the way they allow. Use an open API, or the user's own key. Don't
  disguise the app as a desktop browser to get round a block.
- Read-only by default. Nothing that attacks other people's networks or devices.

## 3. Try it on the Brick

```sh
export PATH=$HOME/.local/share/uv/tools/cargo-zigbuild/bin:$PATH
RUSTFLAGS="-L $PWD/build/linklib" cargo zigbuild --release \
    --target aarch64-unknown-linux-gnu.2.28 -p saran-apps --bin saran-<id>
```

Copy `target/aarch64-unknown-linux-gnu/release/saran-<id>` into `/mnt/SDCARD/Apps/<id>/`
on the Brick, with a `launch.sh`, an `icon.png` and a `config.json` (the next step makes all
three; `target/store/<id>-<version>.tar.gz` holds the finished folder). It shows up in the App
Library at once, and in the stock menu's Apps too.

## 4. Put it in the Store

1. Add `store/apps/<id>/app.json`:

   ```json
   {
     "id": "news",
     "name": "News",
     "version": "1.0.0",
     "category": "Reading",
     "developer": "Your name",
     "exec": "saran-news",
     "summary": "One or two sentences: what it does and anything it needs.",
     "icon": { "from": "#5b6b80", "to": "#1f2833", "text": "N" }
   }
   ```

   `category` is one of Games, Music & Media, Reading, Create, Utilities, Connect,
   Developer. The icon is drawn for you: a gradient from `from` to `to`, with `text`
   (one to three characters) in the middle. Add `"draft": true` to keep an app out of the
   Store while it isn't tested yet.

2. Run `cargo run -p saranpod-tools --bin mkstore`. It checks the manifest, draws the icon,
   packs `target/store/<id>-<version>.tar.gz` and rewrites `store/catalog.json`.

3. Upload the archive to the `store` release and commit `store/`:

   ```sh
   gh release upload store target/store/<id>-<version>.tar.gz --clobber
   ```

## Updating an app

A published version never changes: if an app's archive differs from what the Store has
for the same version (a rebuild of the shared kit is enough), `mkstore` keeps the published
one and says so. To publish the change, raise `version` in its app.json (1.0.0 → 1.0.1 for a fix, 1.1.0 for something new), then
run steps 2 and 3. The Store shows **Update** to everyone who has the old version. Settings
in `Saran/Data` are kept.
