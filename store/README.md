# Saran Store

Apps made for Saran. The Store app on the Brick (App Library › Saran › Store) reads
`catalog.json` from this folder and installs apps onto the SD card.

## What a Saran app is

A folder named `<id>.app` in `/mnt/SDCARD/Saran/Apps/`:

```
hn.app/
  app.json    id, name, version, category, developer, summary, exec
  launch.sh   starts the program (from its own folder)
  icon.png    256×256
  saran-hn    the program
```

`category` is one of the App Library's groups: Games, Music & Media, Reading, Create,
Utilities, Connect or Developer. Anything else goes under Other.

## How an install works

1. The Store downloads `<id>-<version>.tar.gz` from the `store` release of this repository.
2. It checks the archive's SHA-256 against `catalog.json`. A mismatch is refused.
3. It checks that every path in the archive stays inside `<id>.app/`.
4. It unpacks next to the installed apps, checks that `app.json` (with the same id) and
   `launch.sh` are there, and only then swaps the new folder in. A failed or cut-off
   install leaves the old version as it was.

Removing an app (X twice in the Store, or Delete in the App Library) deletes its folder.

## Adding an app

1. Write the program. Apps in `apps/` use `saranpod_ui::app::Ui` for the window, buttons
   and Saran's look; `apps/src/lib.rs` is a ready-made reader with tabs, a list and pages.
2. Add `store/apps/<id>/app.json`. Its `icon` field describes the icon
   (`from` and `to` gradient colours, and `text`).
3. Build for the Brick, then run `cargo run -p saranpod-tools --bin mkstore`. It draws the
   icons, makes the archives in `target/store/` and rewrites `catalog.json`.
4. Upload the archives to the `store` release and commit `store/`.
