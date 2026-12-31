//! The console icons as raw pictures (160x160 RGBA), to look at them: `cargo run -p saranpod-ui --example consoles -- <folder> <tag>...`
fn main() {
    let mut a = std::env::args().skip(1);
    let dir = a.next().expect("an output folder");
    std::fs::create_dir_all(&dir).unwrap();
    for t in a {
        let p = saranpod_ui::consoles::icon(&t);
        let px = p.pixels().iter().flat_map(|c| { let c = c.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect::<Vec<u8>>();
        std::fs::write(format!("{dir}/{t}.rgba"), px).unwrap();
    }
}
