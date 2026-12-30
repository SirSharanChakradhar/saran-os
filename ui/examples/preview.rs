// Renders Now Playing styles + glass text + battery + music icon to PNGs (for checking on a PC).
use saranpod_ui::gfx::{self, Align, F, Fonts, Gfx};
use saranpod_ui::ipc::{Song, State};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (fonts, cover, out) = (&a[1], &a[2], &a[3]);
    let mut g = Gfx::new(Fonts::load(fonts));
    let art = gfx::decode(&std::fs::read(cover).unwrap(), 600).unwrap();
    let bg = gfx::backdrop(&art);
    let sys = saranpod_ui::sys::Sys::new();
    let mut st = State {
        song: Some(Song { id: "1".into(), title: a.get(4).cloned().unwrap_or("Good Days".into()), artist: a.get(5).cloned().unwrap_or("SZA".into()), album: a.get(6).cloned().unwrap_or("SOS".into()), cover: "c".into(), suffix: "flac".into(), duration: 241, starred: true, bits: 24, rate: 96000, kbps: 2800, plays: 124, ..Default::default() }),
        next: Some(Song { title: "Blue hour".into(), artist: "Lena Ortiz".into(), ..Default::default() }),
        index: 2, count: 12, playing: true, position: 83.0, duration: 241.0, loaded: 0.7, ..Default::default()
    };
    let words = ["Tholi velugula thalupulu theravaga", "Vidhinikamaarchaga varamulu kosaraga raa", "Idi kalakaadu nizamani okapari", "Gaganame dhigi bhuvikedhuraina", "Hrudayamu tholi parichayamuna", "Magidi magidi", "Nee kosame naa prathi kshanam"];
    saranpod_ui::nowplaying::preview_lyrics("1", words.iter().enumerate().map(|(i, w)| (i as i64 * 20000, w.to_string())).collect());
    let (badge, detail) = saranpod_ui::nowplaying::quality(st.song.as_ref().unwrap(), None);
    if std::env::var("PLAIN").is_ok() {
        // never played, not loved, on a TV
        st.route = "Living Room TV with a long name".into();
        let s = st.song.as_mut().unwrap();
        (s.starred, s.plays) = (false, 0);
    }
    let mut songs: Vec<Song> = (0..12).map(|i| Song { id: format!("q{i}"), title: ["Neeli Neeli", "Despacito (feat. Justin Bieber) [Remix]", "Rival"][i % 3].into(), artist: ["Sri Lekha, Mallikarjun", "SZA", "Ruelle"][i % 3].into(), duration: 187 + i as u32 * 9, starred: i % 2 == 0, plays: [0, 7, 151, 1][i % 4], ..Default::default() }).collect();
    songs[st.index] = st.song.clone().unwrap();
    saranpod_ui::nowplaying::preview_queue(&st, songs.clone());
    for style in 0..saranpod_ui::nowplaying::STYLES.len() {
        let np = saranpod_ui::nowplaying::Np { st: &st, art: Some(&art), bg: Some(&bg), accent: gfx::RED, badge: badge.clone(), detail: detail.clone() };
        let _ = saranpod_ui::nowplaying::draw(&mut g, &sys, style, &np);
        save(&g, &format!("{out}/np{style}.png"));
    }
    let mut ui = saranpod_ui::nowplaying::NpUi::new();
    for (name, q) in [("queue", Some(songs.clone())), ("more", None)] {
        let np = saranpod_ui::nowplaying::Np { st: &st, art: Some(&art), bg: Some(&bg), accent: gfx::RED, badge: badge.clone(), detail: detail.clone() };
        ui.preview_sheet(q);
        ui.draw(&mut g, &sys, 0, &np);
        save(&g, &format!("{out}/np_{name}.png"));
    }
    g.blit(&bg);
    g.glass_text(F::Bold, 50.0, "Widgets", 48.0, 126.0, 0xffffffff, Align::Left);
    g.glass_text(F::Bold, 120.0, "4:16", 512.0, 330.0, 0xff9be3d6, Align::Center);
    for (i, p) in [8u32, 48, 93].iter().enumerate() {
        g.battery(100.0 + i as f32 * 120.0, 470.0, *p, false, 0xffffffff);
    }
    g.battery(460.0, 470.0, 64, true, 0xffffffff);
    g.music_app_icon(600.0, 420.0, 112.0);
    g.music_app_icon(760.0, 440.0, 60.0);
    g.text(F::Semi, 29.0, "4:16", 48.0, 600.0, 0xffffffff, Align::Left);
    g.wifi(200.0, 590.0, true, 0xffffffff);
    save(&g, &format!("{out}/bits.png"));
    standby(out, fonts);
}
fn save(g: &Gfx, p: &str) {
    let mut b = g.px.data().to_vec();
    b.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    image::RgbaImage::from_raw(g.px.width(), g.px.height(), b).unwrap().save(p).unwrap();
}
// StandBy screen: cargo run --example preview -- <fonts> <cover> <out> (writes standby.png too)
#[allow(dead_code)]
fn standby(out: &str, fonts: &str) {
    let mut g = Gfx::new(Fonts::load(fonts));
    saranpod_ui::standby::draw(&mut g, None, 0xff0a84ff, &mut |_, _, _, _, _| ());
    save(&g, &format!("{out}/standby.png"));
}
