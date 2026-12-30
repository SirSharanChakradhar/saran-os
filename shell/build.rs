// The build's git commit, shown in Settings › About ("Saran 0.2.0 · abc1234").
fn main() {
    let rev = std::process::Command::new("git").args(["rev-parse", "--short", "HEAD"]).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_else(|| "dev".into());
    println!("cargo:rustc-env=SARAN_GIT={rev}");
    // Saran OS has one version, in VERSION: also what its updates are compared with
    println!("cargo:rustc-env=SARAN_VERSION={}", std::fs::read_to_string("../VERSION").expect("VERSION").trim());
    println!("cargo:rerun-if-changed=../VERSION");
    println!("cargo:rerun-if-changed=../.git/HEAD");
    println!("cargo:rerun-if-changed=../.git/refs/heads");
}
