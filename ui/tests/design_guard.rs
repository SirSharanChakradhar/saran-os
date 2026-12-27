//! Keeps the Saran Design System the one place the look comes from.
//!
//! Counts hand-typed colours (0xAARRGGBB) and hand-typed text sizes (`text(F::…, 22.0`) in
//! every source file of every Saran program outside ui/src/design.rs. A file may never gain more than it has in
//! tests/design-baseline.txt; when a screen moves onto the design system, lower its line
//! (run with SARAN_BASELINE=write to write the current counts).
use std::collections::BTreeMap;
use std::path::Path;

fn count(src: &str) -> (usize, usize) {
    let b = src.as_bytes();
    let mut colours = 0;
    let mut i = 0;
    while i + 10 <= b.len() {
        if &b[i..i + 2] == b"0x" && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) {
            let hex = b[i + 2..].iter().take_while(|c| c.is_ascii_hexdigit()).count();
            if hex == 8 {
                colours += 1;
            }
            i += 2 + hex;
        } else {
            i += 1;
        }
    }
    let mut sizes = 0;
    for call in ["text(F::", "fit(F::"] {
        for (at, _) in src.match_indices(call) {
            let rest = &src[at + call.len()..];
            let after = rest.split_once(", ").map(|x| x.1).unwrap_or("");
            if after.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                sizes += 1;
            }
        }
    }
    (colours, sizes)
}

fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn current() -> BTreeMap<String, (usize, usize)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let mut files = vec![];
    for dir in ["ui/src", "shell/src", "music/src", "video/src", "fit/src", "apps/src"] {
        walk(&root.join(dir), &mut files);
    }
    let mut out = BTreeMap::new();
    for f in files {
        if !f.ends_with("ui/src/design.rs") {
            let name = f.strip_prefix(&root).unwrap().to_string_lossy().to_string();
            out.insert(name, count(&std::fs::read_to_string(&f).unwrap()));
        }
    }
    out
}

#[test]
fn look_comes_from_the_design_system() {
    let base_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/design-baseline.txt");
    let now = current();
    if std::env::var("SARAN_BASELINE").as_deref() == Ok("write") {
        let text: String = now.iter().map(|(f, (c, s))| format!("{f} {c} {s}\n")).collect();
        std::fs::write(&base_path, text).unwrap();
        return;
    }
    let base: BTreeMap<String, (usize, usize)> = std::fs::read_to_string(&base_path)
        .unwrap()
        .lines()
        .filter_map(|l| {
            let v: Vec<_> = l.split_whitespace().collect();
            Some((v.first()?.to_string(), (v.get(1)?.parse().ok()?, v.get(2)?.parse().ok()?)))
        })
        .collect();
    let mut bad = vec![];
    for (f, (c, s)) in &now {
        let (bc, bs) = base.get(f).copied().unwrap_or((0, 0));
        if *c > bc {
            bad.push(format!("{f}: {c} hand-typed colours (allowed {bc}) — use design::color"));
        }
        if *s > bs {
            bad.push(format!("{f}: {s} hand-typed text sizes (allowed {bs}) — use the design type scale"));
        }
    }
    assert!(bad.is_empty(), "Saran's look must come from ui/src/design.rs:\n{}", bad.join("\n"));
}
