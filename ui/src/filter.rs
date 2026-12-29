//! Colour Filters (Settings › Display), as on iPhone: the whole picture through one 3×3 colour
//! matrix just before it goes to the screen. Costs nothing while off. Saran's own screens and
//! apps only: a game or another program draws to the screen itself.

use std::sync::Mutex;

/// (config key, shown as)
pub const KINDS: [(&str, &str); 6] = [("off", "Off"), ("grey", "Greyscale"), ("protan", "Red/Green · Protanopia"), ("deutan", "Green/Red · Deuteranopia"), ("tritan", "Blue/Yellow · Tritanopia"), ("tint", "Colour Tint")];
pub const STRENGTH_MAX: i32 = 10;
/// The tint's colour, in steps round the colour wheel.
pub const HUE_MAX: i32 = 11;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Filter {
    pub kind: usize,
    pub strength: i32,
    pub hue: i32,
}

type M = [[f32; 3]; 3];
const ID: M = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const LUMA: [f32; 3] = [0.299, 0.587, 0.114];

struct State {
    filter: Filter,
    m: [[i32; 3]; 3], // the matrix, 256 = 1
    out: Vec<u8>,
}

static NOW: Mutex<Option<State>> = Mutex::new(None);

fn mul(a: M, b: M) -> M {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

/// What the filter does to a colour. For the three kinds of colour blindness: the part of a
/// colour that eye can't see is worked out and moved into the colours it can. Greys stay grey.
fn matrix(f: Filter) -> M {
    let k = f.strength.clamp(0, STRENGTH_MAX) as f32 / STRENGTH_MAX as f32;
    let shift = |seen: M, moved: M| {
        let lost: M = std::array::from_fn(|r| std::array::from_fn(|c| ID[r][c] - seen[r][c]));
        let add = mul(moved, lost);
        std::array::from_fn(|r| std::array::from_fn(|c| ID[r][c] + k * add[r][c]))
    };
    let blend = |to: M| -> M { std::array::from_fn(|r| std::array::from_fn(|c| ID[r][c] + k * (to[r][c] - ID[r][c]))) };
    match KINDS[f.kind.min(KINDS.len() - 1)].0 {
        "grey" => blend([LUMA; 3]),
        "protan" => shift([[0.567, 0.433, 0.0], [0.558, 0.442, 0.0], [0.0, 0.242, 0.758]], [[0.0, 0.0, 0.0], [0.7, 1.0, 0.0], [0.7, 0.0, 1.0]]),
        "deutan" => shift([[0.625, 0.375, 0.0], [0.7, 0.3, 0.0], [0.0, 0.3, 0.7]], [[1.0, 0.7, 0.0], [0.0, 0.0, 0.0], [0.0, 0.7, 1.0]]),
        "tritan" => shift([[0.95, 0.05, 0.0], [0.0, 0.433, 0.567], [0.0, 0.475, 0.525]], [[1.0, 0.0, 0.7], [0.0, 1.0, 0.7], [0.0, 0.0, 0.0]]),
        "tint" => {
            let h = f.hue.clamp(0, HUE_MAX) as f32 / 2.0; // 0..6 round the wheel
            let c = [((h - 3.0).abs() - 1.0).clamp(0.0, 1.0), (2.0 - (h - 2.0).abs()).clamp(0.0, 1.0), (2.0 - (h - 4.0).abs()).clamp(0.0, 1.0)];
            blend(std::array::from_fn(|r| LUMA.map(|l| l * (0.25 + 0.75 * c[r]))))
        }
        _ => ID,
    }
}

fn state(f: Filter) -> State {
    State { filter: f, m: matrix(f).map(|r| r.map(|v| (v * 256.0).round() as i32)), out: Vec::new() }
}

fn load() -> Filter {
    let t = crate::conf::value(crate::conf::FILTER).unwrap_or_default();
    let mut w = t.split_whitespace();
    let kind = w.next().and_then(|k| KINDS.iter().position(|x| x.0 == k)).unwrap_or(0);
    let mut n = |d: i32, max: i32| w.next().and_then(|v| v.parse().ok()).unwrap_or(d).clamp(0, max);
    Filter { kind, strength: n(6, STRENGTH_MAX), hue: n(1, HUE_MAX) }
}

pub fn get() -> Filter {
    NOW.lock().unwrap().get_or_insert_with(|| state(load())).filter
}

pub fn set(f: Filter) {
    let f = Filter { kind: f.kind.min(KINDS.len() - 1), strength: f.strength.clamp(0, STRENGTH_MAX), hue: f.hue.clamp(0, HUE_MAX) };
    *NOW.lock().unwrap() = Some(state(f));
    let _ = crate::conf::write(crate::conf::FILTER, &format!("{} {} {}", KINDS[f.kind].0, f.strength, f.hue));
}

fn run(m: &[[i32; 3]; 3], src: &[u8], out: &mut [u8]) {
    let [[a, b, c], [d, e, f], [g, h, i]] = *m;
    for (s, o) in src.chunks_exact(4).zip(out.chunks_exact_mut(4)) {
        let (r, gr, bl) = (s[0] as i32, s[1] as i32, s[2] as i32);
        o[0] = ((a * r + b * gr + c * bl + 128) >> 8).clamp(0, 255) as u8;
        o[1] = ((d * r + e * gr + f * bl + 128) >> 8).clamp(0, 255) as u8;
        o[2] = ((g * r + h * gr + i * bl + 128) >> 8).clamp(0, 255) as u8;
        o[3] = s[3];
    }
}

/// Hand the finished picture (RGBA) to `show`, through the filter if one is on.
pub fn through<T>(px: &[u8], show: impl FnOnce(&[u8]) -> T) -> T {
    crate::mode::tick();
    let mut now = NOW.lock().unwrap();
    let st = now.get_or_insert_with(|| state(load()));
    if st.filter.kind == 0 || st.filter.strength == 0 {
        drop(now);
        return show(px);
    }
    st.out.resize(px.len(), 255);
    run(&st.m, px, &mut st.out);
    show(&st.out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters() {
        let go = |kind: usize, p: [u8; 4]| {
            let mut o = [0; 4];
            run(&state(Filter { kind, strength: STRENGTH_MAX, hue: 0 }).m, &p, &mut o);
            o
        };
        // greys (text, black, white) don't change in any colour-blind filter
        for kind in 1..5 {
            for v in [0u8, 90, 255] {
                assert!(go(kind, [v, v, v, 255])[..3].iter().all(|x| x.abs_diff(v) <= 1), "{kind} {v}");
            }
        }
        let g = go(1, [200, 30, 90, 255]);
        assert!(g[0] == g[1] && g[1] == g[2]);
        // each one changes the colours it is for
        for (kind, p) in [(2, [255, 0, 0, 255]), (3, [0, 255, 0, 255]), (4, [0, 0, 255, 255])] {
            assert_ne!(go(kind, p), p);
        }
        let red = go(5, [200, 200, 200, 255]);
        assert!(red[0] > 2 * red[1]);
    }
}
