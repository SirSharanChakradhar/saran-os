//! Test: decode the first frames of a video and report the speed (no screen, no sound).
fn main() {
    let url = std::env::args().nth(1).expect("url");
    let audio = std::env::args().nth(2);
    let t = std::time::Instant::now();
    let v = match saran_video::Video::open(&url, audio.as_deref(), 1024, 768, 0.0) {
        Ok(v) => v,
        Err(e) => return println!("open failed: {e}"),
    };
    println!("opened in {:.1}s: {}x{}, {:.0}s long, sound {}", t.elapsed().as_secs_f32(), v.w, v.h, v.duration, v.has_audio());
    let t = std::time::Instant::now();
    let mut buf = vec![0u8; (v.w * v.h * 4) as usize];
    let mut sound = vec![0i16; 4096];
    let (mut n, mut last) = (0, 0.0);
    while n < 300 && !v.finished() {
        if let Some(p) = v.peek() {
            v.take(Some((&mut buf, (v.w * 4) as usize)));
            last = p;
            n += 1;
        } else {
            v.audio(&mut sound); // keep the sound queue moving so the decoder isn't blocked
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        v.audio(&mut sound);
    }
    let s = t.elapsed().as_secs_f32();
    println!("{n} frames in {s:.1}s = {:.0} fps (video time reached {last:.1}s)", n as f32 / s);
}
