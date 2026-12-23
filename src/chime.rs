// The sound of an unlock: two short notes, worked out here instead of kept as a file.
use std::ptr::null_mut;
use std::sync::OnceLock;
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

const RATE: u32 = 22_050;

pub fn play() {
    static WAV: OnceLock<Vec<u8>> = OnceLock::new(); // Windows reads it while it plays: it has to stay
    unsafe { PlaySoundW(WAV.get_or_init(wav).as_ptr().cast(), null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
}

fn wav() -> Vec<u8> {
    let sound: Vec<u8> = (0..RATE * 7 / 10).flat_map(|i| ((at(i as f32 / RATE as f32) * 32_767.0) as i16).to_le_bytes()).collect();
    let mut out = Vec::with_capacity(44 + sound.len());
    let n = |v: u32| v.to_le_bytes();
    for part in [&b"RIFF"[..], &n(36 + sound.len() as u32), b"WAVEfmt ", &n(16), &[1, 0, 1, 0], &n(RATE), &n(RATE * 2), &[2, 0, 16, 0], b"data", &n(sound.len() as u32), &sound] {
        out.extend(part);
    }
    out
}
/// How loud at this second: E, then the B above it, each fading out
fn at(t: f32) -> f32 {
    [(659.3, 0.0), (987.8, 0.11)].iter().filter(|n| t >= n.1).map(|(hz, from)| {
        let t = t - from;
        (t * 200.0).min(1.0) * (-t * 7.0).exp() * (t * hz * std::f32::consts::TAU).sin() * 0.16
    }).sum()
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_a_quiet_sound_that_ends() {
        let w = wav();
        assert_eq!((&w[..4], u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize), (&b"RIFF"[..], w.len() - 8));
        let loud = w[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs()).max().unwrap();
        assert!((2000..12_000).contains(&loud), "{loud}");
        assert!(at(0.7).abs() < 0.01);
    }
}
