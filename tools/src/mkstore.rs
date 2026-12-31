//! mkstore: build the Saran Store from store/apps/<id>/app.json (run on the PC).
//!
//!   cargo run -p saranpod-tools --bin mkstore -- <device release dir>
//!
//! For each app: draws its icon (store/icons/<id>.png), makes target/store/<id>-<version>.tar.gz
//! holding `<id>/` (config.json, launch.sh, icon.png and the program from the release dir),
//! and writes store/catalog.json with each archive's size and SHA-256. Upload the archives to
//! the `store` release of saran-os; the catalog and icons are served from the repository.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
use tiny_skia::{Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, SpreadMode, Transform};

const REPO: &str = "SirSharanChakradhar/saran-os";
const SIZE: u32 = 256;

fn hex(s: &str) -> Color {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0x808080);
    Color::from_rgba8((v >> 16) as u8, (v >> 8) as u8, v as u8, 255)
}

/// A rounded square with a top-to-bottom gradient and big centred text.
fn icon(spec: &Value, font: &fontdue::Font) -> Pixmap {
    let s = SIZE as f32;
    let mut px = Pixmap::new(SIZE, SIZE).unwrap();
    let r = s * 0.225;
    let mut pb = PathBuilder::new();
    pb.move_to(r, 0.0);
    pb.line_to(s - r, 0.0);
    pb.quad_to(s, 0.0, s, r);
    pb.line_to(s, s - r);
    pb.quad_to(s, s, s - r, s);
    pb.line_to(r, s);
    pb.quad_to(0.0, s, 0.0, s - r);
    pb.line_to(0.0, r);
    pb.quad_to(0.0, 0.0, r, 0.0);
    pb.close();
    let path = pb.finish().unwrap();
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.shader = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(0.0, s),
        vec![GradientStop::new(0.0, hex(spec["from"].as_str().unwrap_or("#666666"))), GradientStop::new(1.0, hex(spec["to"].as_str().unwrap_or("#222222")))],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    px.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    // a thin light rim at the top, like Saran's glass
    let mut rim = Paint::default();
    rim.anti_alias = true;
    rim.set_color_rgba8(255, 255, 255, 40);
    let stroke = tiny_skia::Stroke { width: 3.0, ..Default::default() };
    px.stroke_path(&path, &rim, &stroke, Transform::identity(), None);

    // a voice: upright bars, their heights in parts of the icon
    if let Some(bars) = spec["bars"].as_array() {
        let (w, n) = (s * 0.075, bars.len() as f32);
        let mut white = Paint { anti_alias: true, ..Default::default() };
        white.set_color_rgba8(255, 255, 255, 255);
        for (i, h) in bars.iter().enumerate() {
            let (cx, h) = (s / 2.0 + (i as f32 - (n - 1.0) / 2.0) * s * 0.135, s * h.as_f64().unwrap_or(0.2) as f32);
            let mut pb = PathBuilder::new();
            pb.move_to(cx, (s - h + w) / 2.0);
            pb.line_to(cx, (s + h - w) / 2.0);
            let st = tiny_skia::Stroke { width: w, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
            px.stroke_path(&pb.finish().unwrap(), &white, &st, Transform::identity(), None);
        }
        return px;
    }

    // text, scaled to fit
    let text = spec["text"].as_str().unwrap_or("?");
    let mut size = s * 0.46;
    let width = |size: f32| text.chars().map(|c| font.metrics(c, size).advance_width).sum::<f32>();
    while width(size) > s * 0.74 {
        size -= 2.0;
    }
    let mut x = (s - width(size)) / 2.0;
    let lm = font.horizontal_line_metrics(size).unwrap();
    let base = s / 2.0 + (lm.ascent * 0.72) / 2.0;
    let data = px.data_mut();
    for c in text.chars() {
        let (m, bm) = font.rasterize(c, size);
        let gx = (x + m.xmin as f32).round() as i32;
        let gy = (base - m.height as f32 - m.ymin as f32).round() as i32;
        for yy in 0..m.height {
            for xx in 0..m.width {
                let a = bm[yy * m.width + xx] as u32;
                let (px_x, px_y) = (gx + xx as i32, gy + yy as i32);
                if a == 0 || px_x < 0 || px_y < 0 || px_x >= SIZE as i32 || px_y >= SIZE as i32 {
                    continue;
                }
                let i = (px_y as usize * SIZE as usize + px_x as usize) * 4;
                // white over premultiplied pixels
                for k in 0..3 {
                    data[i + k] = ((255 * a + data[i + k] as u32 * (255 - a)) / 255) as u8;
                }
                data[i + 3] = ((255 * a + data[i + 3] as u32 * (255 - a)) / 255) as u8;
            }
        }
        x += m.advance_width;
    }
    px
}

/// Save as PNG (tiny-skia keeps premultiplied pixels; PNG wants straight alpha).
fn save(px: &Pixmap, path: &str) {
    let mut rgba = Vec::with_capacity(px.data().len());
    for p in px.data().chunks_exact(4) {
        let a = p[3] as u32;
        let un = |c: u8| if a == 0 { 0 } else { ((c as u32 * 255 + a / 2) / a).min(255) as u8 };
        rgba.extend_from_slice(&[un(p[0]), un(p[1]), un(p[2]), p[3]]);
    }
    image::RgbaImage::from_raw(px.width(), px.height(), rgba).unwrap().save(path).unwrap();
}

fn main() {
    let rel = std::env::args().nth(1).unwrap_or_else(|| "target/aarch64-unknown-linux-gnu/release".into());
    let font = fontdue::Font::from_bytes(std::fs::read("assets/fonts/bold.otf").expect("assets/fonts/bold.otf"), Default::default()).expect("font");
    let out = Path::new("target/store");
    std::fs::create_dir_all(out).unwrap();
    std::fs::create_dir_all("store/icons").unwrap();
    let mut ids: Vec<String> = std::fs::read_dir("store/apps").unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    ids.sort();
    let mut apps = vec![];
    for id in ids {
        let man: Value = serde_json::from_str(&std::fs::read_to_string(format!("store/apps/{id}/app.json")).unwrap()).unwrap();
        assert_eq!(man["id"].as_str(), Some(id.as_str()), "app.json id must match its folder");
        // a draft (not tested yet) stays out of the Store
        if man["draft"].as_bool() == Some(true) {
            println!("{id}: draft, left out");
            continue;
        }
        let ver = man["version"].as_str().unwrap();
        // an add-on: no program, but files for an app of Saran OS, which "opens" names
        let addon = man["opens"].as_str();
        let exec = man["exec"].as_str().unwrap_or("");
        let folder = man["folder"].as_str().unwrap_or("");
        // its files are made apart (fit/make-voice.sh); without them the published one stays
        if addon.is_some() && !Path::new(folder).is_dir() {
            println!("{id}: no {folder}, the published one is kept");
            let old: Value = std::fs::read_to_string("store/catalog.json").ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
            apps.extend(old["apps"].as_array().into_iter().flatten().find(|o| o["id"] == id.as_str()).cloned());
            continue;
        }
        // the rules every app follows (see apps/README.md)
        const CATS: [&str; 7] = ["Games", "Music & Media", "Reading", "Create", "Utilities", "Connect", "Developer"];
        let problems: Vec<String> = [
            (!id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')).then(|| "id: lowercase letters, digits and - only".to_string()),
            (ver.split('.').count() != 3 || !ver.split('.').all(|p| p.parse::<u32>().is_ok())).then(|| format!("version {ver}: use 1.2.3")),
            (!CATS.contains(&man["category"].as_str().unwrap_or(""))).then(|| format!("category: one of {}", CATS.join(", "))),
            man["name"].as_str().filter(|n| !n.is_empty() && n.chars().count() <= 20).is_none().then(|| "name: 1 to 20 characters".to_string()),
            man["summary"].as_str().filter(|s| s.len() >= 20 && s.len() <= 240).is_none().then(|| "summary: 20 to 240 characters".to_string()),
            (man["icon"]["text"].as_str().is_none() && man["icon"]["bars"].is_null()).then(|| "icon: needs from, to, and text or bars".to_string()),
            (addon.is_none() && (exec.is_empty() || !Path::new(&format!("{rel}/{exec}")).exists())).then(|| format!("{rel}/{exec} isn't built")),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !problems.is_empty() {
            eprintln!("store/apps/{id}/app.json:\n  {}", problems.join("\n  "));
            std::process::exit(1);
        }
        let png = icon(&man["icon"], &font);
        save(&png, &format!("store/icons/{id}.png"));
        // the app folder
        let stage = out.join("stage");
        let _ = std::fs::remove_dir_all(&stage);
        let dir = stage.join(&id);
        std::fs::create_dir_all(&dir).unwrap();
        // the stock firmware's app format, with Saran's details in "saran"
        let mut cfg = json!({
            "label": man["name"], "icon": "", "icontop": "icon.png", "launch": "launch.sh", "description": man["summary"],
            "saran": { "id": id, "version": ver, "category": man["category"], "developer": man["developer"], "exec": exec }
        });
        if let Some(a) = addon {
            cfg["saran"]["opens"] = json!(a);
        }
        std::fs::write(dir.join("config.json"), serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
        let run = match addon {
            Some(_) => "# files for an app of Saran OS: there is nothing to run here\nexit 0\n".to_string(),
            None => format!("cd \"$(dirname \"$0\")\"\nexec ./{exec} \"$@\"\n"),
        };
        std::fs::write(dir.join("launch.sh"), format!("#!/bin/sh\n# {} for Saran\n{run}", man["name"].as_str().unwrap())).unwrap();
        save(&png, &dir.join("icon.png").to_string_lossy());
        if addon.is_some() {
            let st = std::process::Command::new("cp").args(["-r", &format!("{folder}/.")]).arg(&dir).status().unwrap();
            assert!(st.success(), "copying {folder}");
        } else {
            std::fs::copy(format!("{rel}/{exec}"), dir.join(exec)).expect("program not built");
        }
        // runnable wherever it is unpacked (the SD card's FAT doesn't care; other places do)
        {
            use std::os::unix::fs::PermissionsExt;
            for f in [Some(dir.join("launch.sh")), addon.is_none().then(|| dir.join(exec))].into_iter().flatten() {
                std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        let arc = out.join(format!("{id}-{ver}.tar.gz"));
        let st = std::process::Command::new("tar")
            .args(["--owner=0", "--group=0", "--numeric-owner", "--mode=u+rwX,go+rX", "--sort=name", "--mtime=@0", "-czf"])
            .arg(&arc)
            .arg("-C")
            .arg(&stage)
            .arg(&id)
            .status()
            .unwrap();
        assert!(st.success());
        let bytes = std::fs::read(&arc).unwrap();
        let sum: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        println!("{id} {ver}: {} bytes, {sum}", bytes.len());
        apps.push(json!({
            "id": id,
            "name": man["name"],
            "version": ver,
            "category": man["category"],
            "developer": man["developer"],
            "permissions": man.get("permissions").cloned().unwrap_or_else(|| json!([])),
            "summary": man["summary"],
            "size": bytes.len(),
            "url": format!("https://github.com/{REPO}/releases/download/store/{id}-{ver}.tar.gz"),
            "sha256": sum,
            "icon": format!("https://raw.githubusercontent.com/{REPO}/master/store/icons/{id}.png"),
        }));
        let _ = std::fs::remove_dir_all(&stage);
    }
    // a published version never changes: a different archive under the same version would
    // swap people's apps without an Update (and break the checksum of the uploaded one)
    let old: Value = std::fs::read_to_string("store/catalog.json").ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    // ...so an app whose archive differs under the same version keeps its published entry
    // (and archive) until its version is raised
    for a in apps.iter_mut() {
        let published = old["apps"].as_array().into_iter().flatten().find(|o| o["id"] == a["id"] && o["version"] == a["version"]);
        if let Some(o) = published.filter(|o| o["sha256"] != a["sha256"]) {
            println!("{} {}: changed, but the version is the same, so the published one is kept (raise \"version\" to publish it)", a["id"].as_str().unwrap_or(""), a["version"].as_str().unwrap_or(""));
            *a = o.clone();
        }
    }
    std::fs::write("store/catalog.json", serde_json::to_string_pretty(&json!({ "store": 1, "apps": apps })).unwrap() + "\n").unwrap();
    println!("store/catalog.json: {} apps", apps.len());
}
