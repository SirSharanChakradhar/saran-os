//! The screen's own memory: what is on it now, whoever drew it.
pub const SCREEN: (usize, usize) = (1024, 768);

/// Bytes in a line of the screen's memory, and where the page being shown begins.
pub fn page() -> Option<(usize, u64)> {
    let num = |f: &str| -> Option<Vec<u64>> { std::fs::read_to_string(format!("/sys/class/graphics/fb0/{f}")).ok()?.trim().split(',').map(|v| v.parse().ok()).collect() };
    let stride = num("stride")?[0];
    Some((stride as usize, num("pan")?.get(1)? * stride))
}

/// What the screen shows, as it is in its memory (blue comes first).
pub fn screen() -> Option<Vec<u8>> {
    let (stride, at) = page()?;
    let mut b = vec![0u8; stride * SCREEN.1];
    std::os::unix::fs::FileExt::read_exact_at(&std::fs::File::open("/dev/fb0").ok()?, &mut b, at).ok()?;
    Some(b)
}

/// Home's wallpaper, left by Home for home.sh to put on the screen the moment a game ends (an
/// emulator leaves it black, and Home takes a second or two to start). Never Home itself: the
/// Brick may have been locked meanwhile.
pub const WALL: &str = "/tmp/saran-wall.raw";

/// Keep a picture (red first) the way the screen's memory has it.
pub fn keep_wall(rgba: &[u8]) {
    let b: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    let _ = std::fs::write(format!("{WALL}.new"), b).and_then(|_| std::fs::rename(format!("{WALL}.new"), WALL));
}

/// The same as a plain picture, red first and opaque; None when it is all black.
pub fn picture() -> Option<Vec<u8>> {
    let b = screen()?;
    let stride = b.len() / SCREEN.1;
    let mut out = Vec::with_capacity(SCREEN.0 * SCREEN.1 * 4);
    for row in b.chunks_exact(stride) {
        out.extend(row[..SCREEN.0 * 4].chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]));
    }
    out.chunks_exact(4).step_by(97).any(|p| p[..3] != [0, 0, 0]).then_some(out)
}
