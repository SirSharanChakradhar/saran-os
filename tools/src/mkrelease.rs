//! Builds the Saran OS install package: target/saran-os-<version>.zip, to unzip onto the root
//! of the Brick's SD card. Build the device programs first (see README › Build).
//!
//!   cargo run -p saranpod-tools --bin mkrelease
//!
//! The version is the one in VERSION, what's new is docs/notes/<version>.txt (a line each).
//! For updates over the air it also makes target/saran-os-<version>.tar.gz and target/os.json,
//! signed with the key in ~/.config/claude-secrets/saran-os-signing-key ($SARAN_KEY: another
//! file). NOTHING is published: a release goes out when the .tar.gz is on GitHub under
//! v<version> and os.json is copied to store/os.json, which every Brick reads.
//! `mkrelease key` writes ota/key.pub, the half of the key that programs check with.
//! URL=http://… names another place for the package (tests).
//!
//! The zip holds SaranOS/ (install.sh, uninstall.sh and system/, everything that goes into
//! internal memory), and "Install Saran OS" and "Remove Saran OS" for the stock menu's Apps.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BINS: [&str; 11] = ["saran-play", "saranpod-sysd", "saranpod-sshd", "saranpod-media", "saranpod-paks", "saranpod-homemode", "saran-fit", "saran-sandbox", "saran-keeper", "saran-airplay", "saran-update"];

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

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn signing_key() -> ed25519_dalek::SigningKey {
    let f = std::env::var("SARAN_KEY").unwrap_or_else(|_| format!("{}/.config/claude-secrets/saran-os-signing-key", std::env::var("HOME").unwrap()));
    let t = fs::read_to_string(&f).unwrap_or_else(|e| panic!("{f}: {e}"));
    let b: Vec<u8> = (0..64).step_by(2).map(|i| u8::from_str_radix(&t.trim()[i..i + 2], 16).expect("the key is 64 hex digits")).collect();
    ed25519_dalek::SigningKey::from_bytes(&b.try_into().unwrap())
}

/// A program may hold the folders it was built in, which name the person who built it.
/// (Not just "/home/": the sandbox's own list of folders has "/home" next to "/dev".)
fn no_private_paths(dir: &Path) {
    let home = std::env::var("HOME").unwrap();
    assert!(home.len() > 5, "HOME is {home:?}");
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            no_private_paths(&p);
        } else if fs::read(&p).unwrap().windows(home.len()).any(|w| w == home.as_bytes()) {
            panic!("{} holds a path of this computer: build with tools/release.sh", p.display());
        }
    }
}

/// target/saran-os-<version>.tar.gz and its signed announcement, target/os.json.
fn over_the_air(out: &Path, version: &str) {
    let pkg = PathBuf::from(format!("target/saran-os-{version}.tar.gz"));
    let _ = fs::remove_file(&pkg);
    let ok = Command::new("tar").args(["--owner=0", "--group=0", "--sort=name", "-I", "gzip -9", "-cf"]).arg(&pkg).arg("-C").arg(out).arg("SaranOS").status().is_ok_and(|s| s.success());
    assert!(ok, "tar failed");
    announce(&pkg, version);
}

/// target/os.json for a package: what it is, signed.
fn announce(pkg: &Path, version: &str) {
    use ed25519_dalek::Signer;
    use sha2::Digest;
    let name = pkg.file_name().unwrap().to_string_lossy();
    let bytes = fs::read(pkg).unwrap();
    let notes = format!("docs/notes/{version}.txt");
    let notes: Vec<String> = fs::read_to_string(&notes).unwrap_or_else(|_| panic!("{notes}: say what's new, a line each")).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    let url = std::env::var("URL").unwrap_or_else(|_| format!("https://github.com/SirSharanChakradhar/saran-os/releases/download/v{version}"));
    let date = String::from_utf8(Command::new("date").arg("+%Y-%m-%d").output().unwrap().stdout).unwrap();
    let release = serde_json::json!({
        "version": version, "date": date.trim(), "size": bytes.len(), "sha256": hex(&sha2::Sha256::digest(&bytes)), "url": format!("{url}/{name}"), "notes": notes,
    })
    .to_string();
    let sig = signing_key().sign(format!("{}{release}", saran_ota::PURPOSE).as_bytes());
    let text = serde_json::json!({ "release": release, "signature": hex(&sig.to_bytes()) }).to_string();
    if std::env::var_os("SARAN_KEY").is_none() {
        saran_ota::read(&text).expect("ota/key.pub isn't this key's other half");
    }
    fs::write("target/os.json", text).unwrap();
    println!("{}: {:.1} MB, and target/os.json", pkg.display(), bytes.len() as f64 / 1e6);
}

fn main() {
    let arg = std::env::args().nth(1);
    if arg.as_deref() == Some("key") {
        fs::write("ota/key.pub", hex(signing_key().verifying_key().as_bytes()) + "\n").unwrap();
        return println!("ota/key.pub");
    }
    if arg.as_deref() == Some("announce") {
        // (tests: a package made by hand)
        let a: Vec<String> = std::env::args().collect();
        return announce(Path::new(&a[2]), &a[3]);
    }
    let version = arg.unwrap_or_else(|| fs::read_to_string("VERSION").unwrap().trim().to_string());
    let rel = PathBuf::from("target/aarch64-unknown-linux-gnu/release");
    let out = PathBuf::from("target/saran-os-package");
    let _ = fs::remove_dir_all(&out);
    let sys = out.join("SaranOS/system");

    // programs
    for b in BINS {
        copy(&rel.join(b), &sys.join("bin").join(b));
    }
    // the toolbox that fills the firmware's gaps (assets/busybox/README.txt)
    copy(Path::new("assets/busybox/busybox"), &sys.join("bin/busybox"));
    // Saran's defaults for every setting (docs/settings.md)
    copy_dir(Path::new("internal/defaults"), &sys.join("defaults"));
    // stand-ins for the few tools that BusyBox build lacks (pkill, nohup, bash, mountpoint)
    copy_dir(Path::new("internal/tools"), &sys.join("tools-extra"));
    for f in ["README.txt", "copyright"] {
        copy(&Path::new("assets/busybox").join(f), &sys.join("licences/busybox").join(f));
    }
    // Saran's own licence, and those of the libraries built into its programs
    for f in ["LICENSE", "THIRD-PARTY-LICENSES.txt"] {
        copy(Path::new(f), &sys.join("licences").join(f));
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
    // (every folder in assets/fonts: the default, the script fallbacks and the families
    // Settings › Appearance offers, all under the SIL Open Font License)
    let mut fams: Vec<_> = fs::read_dir("assets/fonts").unwrap().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name()).collect();
    fams.sort();
    for f in fams {
        copy_dir(&Path::new("assets/fonts").join(&f), &sys.join("fonts").join(&f));
    }
    copy_dir(Path::new("assets/wallpapers"), &sys.join("wallpapers"));
    fs::write(sys.join("VERSION"), format!("{version}\n")).unwrap();
    if std::env::var_os("SARAN_KEY").is_none() {
        no_private_paths(&sys);
    }
    // the installer and its menu entries
    for f in ["install.sh", "uninstall.sh"] {
        copy(&Path::new("install").join(f), &out.join("SaranOS").join(f));
    }
    copy_dir(Path::new("install/stock"), &out.join("Apps"));
    // the stock menu runs "cd <folder>; ./launch.sh" with no quotes: a space and nothing opens
    for e in fs::read_dir(out.join("Apps")).unwrap().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        assert!(n.chars().all(|c| c.is_ascii_alphanumeric()), "Apps/{n}: the stock menu can't open a folder with that name");
    }
    for d in ["InstallSaranOS", "RemoveSaranOS"] {
        copy(Path::new("internal/trimui-app/icon.png"), &out.join("Apps").join(d).join("icon.png"));
    }
    fs::write(
        out.join("SaranOS/README.txt"),
        format!(
            "Saran OS {version} for the TrimUI Brick\n\n\
             Install: open \"Install Saran OS\" (in the stock menu's Apps). It takes about\n\
             half a minute, then the Brick restarts into Saran. Updating keeps your settings.\n\n\
             SSH (optional): put your public key in SaranOS/authorized_keys before installing.\n\n\
             Remove: \"Remove Saran OS\" in the stock menu's Apps. To reach the stock menu,\n\
             put an empty file named saranpod-off on the SD card and restart.\n\n\
             What happened is written to SaranOS/install.log.\n"
        ),
    )
    .unwrap();

    over_the_air(&out, &version);
    let zip = PathBuf::from(format!("target/saran-os-{version}.zip"));
    let _ = fs::remove_file(&zip);
    let ok = Command::new("zip")
        .args(["-q", "-r", "-X"])
        .arg(fs::canonicalize("target").unwrap().join(zip.file_name().unwrap()))
        .args(["SaranOS", "Apps"])
        .current_dir(&out)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(ok, "zip failed (is zip installed?)");
    let size = fs::metadata(&zip).map(|m| m.len()).unwrap_or(0);
    println!("{}: {:.1} MB", zip.display(), size as f64 / 1e6);
}
