# Saran Store

Apps made for Saran. The Store app on the Brick (App Library › Saran › Store) reads
`catalog.json` from this folder and installs apps onto the SD card.

## What a Saran app is

A Saran app uses the Brick's own app format: a folder `/mnt/SDCARD/Apps/<id>/`, the same
place and layout as the stock firmware's apps, so it shows up in Saran's App Library and in
the stock menu alike.

```
news/
  config.json   the stock fields (label, icon, icontop, launch, description) and a "saran"
                section: id, version, category, developer, exec
  launch.sh     starts the program (from its own folder)
  icon.png      256×256
  saran-news    the program
```

```json
{
  "label": "News",
  "icon": "",
  "icontop": "icon.png",
  "launch": "launch.sh",
  "description": "World, India, tech, science and space headlines, and the full article.",
  "saran": { "id": "news", "version": "1.0.3", "category": "Reading", "developer": "Saran", "exec": "saran-news" }
}
```

`category` is one of the App Library's groups: Games, Music & Media, Reading, Create,
Utilities, Connect or Developer. Anything else goes under Other. Each app keeps its own
data in `/mnt/SDCARD/Saran/Data`.

## How an install works

1. The Store downloads `<id>-<version>.tar.gz` from the `store` release of this repository.
2. It checks the archive's SHA-256 against `catalog.json`. A mismatch is refused.
3. It checks that every path in the archive stays inside `<id>/`.
4. It unpacks it on the card, checks that `config.json` (with the same id) and
   `launch.sh` are there, and only then swaps the new folder in. A failed or cut-off
   install leaves the old version as it was.

Removing an app (X twice in the Store, or Delete in the App Library) deletes its folder.

## Adding an app

1. Write the program. Apps in `apps/` use `saranpod_ui::app::Ui` for the window, buttons
   and Saran's look; `apps/src/lib.rs` is a ready-made reader with tabs, a list and pages.
2. Add `store/apps/<id>/app.json` (the source `mkstore` turns into config.json). Its `icon` field describes the icon
   (`from` and `to` gradient colours, and `text`).
3. Build for the Brick, then run `cargo run -p saranpod-tools --bin mkstore`. It draws the
   icons, makes the archives in `target/store/` and rewrites `catalog.json`.
4. Upload the archives to the `store` release and commit `store/`.
