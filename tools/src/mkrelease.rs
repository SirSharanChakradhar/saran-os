//! Builds the Saran OS install package: target/saran-os-<version>.zip, to unzip onto the root
//! of the Brick's SD card. Build the device programs first (see README › Build).
//!
//!   cargo run -p saranpod-tools --bin mkrelease -- 1.0.0
//!
//! The zip holds SaranOS/ (install.sh, uninstall.sh and system/, everything that goes into
//! internal memory), "Install Saran OS" and "Remove Saran OS" for the stock menu's Apps, and
//! "Install Saran OS" for NextUI's Tools.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BINS: [&str; 5] = ["saranpod-sysd", "saranpod-sshd", "saranpod-media", "saranpod-paks", "saranpod-homemode"];

fn copy(from: &Path, to: &Path) {
    if let Some(p) = to.parent() {
        fs::create_dir_all(p).unwrap();
    }
    fs::copy(from, to).unwrap_or_else(|e| panic!("{}: {e}", from.display()));
}

fn copy_dir(from: &Path, to: &Path) {
    for e in fs::read_dir(from).unwrap_or_else(|e| panic!("{}: {e}", from.display())).flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            copy(&p, &to.join(e.file_name()));
        }
    }
}

fn main() {
    let version = std::env::args().nth(1).unwrap_or_else(|| "dev".into());
    let rel = PathBuf::from("target/aarch64-unknown-linux-gnu/release");
    let out = PathBuf::from("target/saran-os-package");
    let _ = fs::remove_dir_all(&out);
    let sys = out.join("SaranOS/system");

    // programs
    for b in BINS {
        copy(&rel.join(b), &sys.join("bin").join(b));
    }
    for (pak, bin) in [("SaranPod.pak", "saranpod-shell"), ("SaranPod Music.pak", "saranpod-music")] {
        let src = Path::new("sd/Tools/tg5040").join(pak);
        copy(&rel.join(bin), &sys.join(pak).join(bin));
        for f in ["launch.sh", "pak.json"] {
            copy(&src.join(f), &sys.join(pak).join(f));
        }
        if src.join("res/app-icons.txt").exists() {
            copy(&src.join("res/app-icons.txt"), &sys.join(pak).join("res/app-icons.txt"));
        }
    }
    // start-up
    for f in ["boot.sh", "home.sh", "runtrimui.sh"] {
        copy(&Path::new("internal").join(f), &sys.join(f));
    }
    copy_dir(Path::new("internal/trimui-app"), &sys.join("trimui-app"));
    // the fonts Saran ships (open licences) and the wallpapers
    copy_dir(Path::new("assets/fonts/default"), &sys.join("fonts/default"));
    copy_dir(Path::new("assets/fonts/fallback"), &sys.join("fonts/fallback"));
    copy_dir(Path::new("assets/wallpapers"), &sys.join("wallpapers"));
    fs::write(sys.join("VERSION"), format!("{version}\n")).unwrap();
    // the installer and its menu entries
    for f in ["install.sh", "uninstall.sh"] {
        copy(&Path::new("install").join(f), &out.join("SaranOS").join(f));
    }
    copy_dir(Path::new("install/stock"), &out.join("Apps"));
    for d in ["Install Saran OS", "Remove Saran OS"] {
        copy(Path::new("internal/trimui-app/icon.png"), &out.join("Apps").join(d).join("icon.png"));
    }
    copy_dir(Path::new("install/nextui"), &out.join("Tools/tg5040"));
    fs::write(
        out.join("SaranOS/README.txt"),
        format!(
            "Saran OS {version} for the TrimUI Brick\n\n\
             Install: open \"Install Saran OS\" (stock menu: Apps; NextUI: Tools). It takes about\n\
             half a minute, then the Brick restarts into Saran. Updating keeps your settings.\n\n\
             SSH (optional): put your public key in SaranOS/authorized_keys before installing.\n\n\
             Remove: \"Remove Saran OS\" in the stock menu's Apps. To reach the stock menu,\n\
             put an empty file named saranpod-off on the SD card and restart.\n\n\
             What happened is written to SaranOS/install.log.\n"
        ),
    )
    .unwrap();

    let zip = PathBuf::from(format!("target/saran-os-{version}.zip"));
    let _ = fs::remove_file(&zip);
    let ok = Command::new("zip")
        .args(["-q", "-r", "-X"])
        .arg(fs::canonicalize("target").unwrap().join(zip.file_name().unwrap()))
        .args(["SaranOS", "Apps", "Tools"])
        .current_dir(&out)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(ok, "zip failed (is zip installed?)");
    let size = fs::metadata(&zip).map(|m| m.len()).unwrap_or(0);
    println!("{}: {:.1} MB", zip.display(), size as f64 / 1e6);
}
