//! The click, the clack and the rest. All are synthesised, so there are no sound files.

use rodio::buffer::SamplesBuffer;
use rodio::{DeviceSinkBuilder, MixerDeviceSink};
use std::num::NonZero;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Click,
    Clack,
    /// Two sentences linking up.
    Tick,
    /// Tidying: a few sheets filed away, then tapped level.
    File,
    /// A card set down.
    Add,
    /// A card slid away.
    Remove,
}

const RATE: u32 = 48_000;

pub struct Audio {
    send: mpsc::Sender<(Sound, f32)>,
}

impl Audio {
    /// Opens the sound device on its own thread so that neither starting up
    /// nor a slow device can hold up the window.
    pub fn start() -> Self {
        let (send, recv) = mpsc::channel::<(Sound, f32)>();
        std::thread::spawn(move || {
            let broken = Arc::new(AtomicBool::new(false));
            let mut out = open(&broken);
            while let Ok((sound, volume)) = recv.recv() {
                if out.is_none() || broken.swap(false, Ordering::Relaxed) {
                    out = open(&broken);
                }
                if let Some(o) = &out {
                    let samples: Vec<f32> = samples(sound).iter().map(|s| s * volume).collect();
                    let (one, rate) = (NonZero::new(1).unwrap(), NonZero::new(RATE).unwrap());
                    o.mixer().add(SamplesBuffer::new(one, rate, samples));
                }
            }
        });
        Self { send }
    }

    /// Hands over what would be played, with its volume, and stays silent.
    pub fn silent() -> (Self, mpsc::Receiver<(Sound, f32)>) {
        let (send, recv) = mpsc::channel();
        (Self { send }, recv)
    }

    pub fn play(&self, sound: Sound, volume: f32) {
        if volume > 0.0 {
            let _ = self.send.send((sound, volume));
        }
    }
}

fn open(broken: &Arc<AtomicBool>) -> Option<MixerDeviceSink> {
    let flag = broken.clone();
    let mut out = DeviceSinkBuilder::from_default_device()
        .ok()?
        .with_error_callback(move |_| flag.store(true, Ordering::Relaxed))
        .open_sink_or_fallback()
        .ok()?;
    out.log_on_drop(false);
    Some(out)
}

/// The next bit of noise, from -1 to 1.
fn hiss(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed as f32 / u32::MAX as f32 * 2.0 - 1.0
}

/// One sheet of paper sliding past: a breath of noise that rises in pitch, and
/// flutters, since paper never slides evenly.
fn swish(out: &mut [f32], at: f32, secs: f32, gain: f32, hz: (f32, f32), mut seed: u32) {
    let (start, len) = ((at * RATE as f32) as usize, (secs * RATE as f32) as usize);
    let (mut low, mut band, mut flutter, mut aim) = (0.0, 0.0, 0.5, 0.5);
    for (i, s) in out.iter_mut().skip(start).take(len).enumerate() {
        let t = i as f32 / len as f32;
        if i % 70 == 0 {
            // Mostly faint, with a crinkle now and then.
            aim = 0.3 + 1.1 * hiss(&mut seed).powi(4);
        }
        flutter += (aim - flutter) * 0.035;
        // Only the noise around one pitch gets through.
        let f = 2.0 * (std::f32::consts::PI * (hz.0 + (hz.1 - hz.0) * t) / RATE as f32).sin();
        low += f * band;
        band += f * (hiss(&mut seed) - low - 1.3 * band);
        // Quick to start, slower to go.
        let swell = (t / 0.35).min(1.0) * (1.0 - t).powi(2);
        *s += band * swell * flutter * gain;
    }
}

/// One knock: a burst of noise plus a few ringing tones that die away.
fn knock(out: &mut [f32], at: f32, gain: f32, tones: &[(f32, f32, f32)], noise: f32, noise_decay: f32) {
    let start = (at * RATE as f32) as usize;
    let mut seed = 0x1234_5678u32;
    let mut low = 0.0;
    for (i, s) in out.iter_mut().skip(start).enumerate() {
        let t = i as f32 / RATE as f32;
        let n = hiss(&mut seed);
        low += (n - low) * 0.45;
        let ring: f32 = tones
            .iter()
            .map(|&(hz, amp, decay)| (t * hz * std::f32::consts::TAU).sin() * amp * (-t / decay).exp())
            .sum();
        let attack = (t / 0.0004).min(1.0);
        *s += (ring + low * noise * (-t / noise_decay).exp()) * gain * attack;
    }
}

pub fn samples(sound: Sound) -> Vec<f32> {
    let secs = match sound {
        Sound::Click => 0.09,
        Sound::Clack => 0.17,
        Sound::Tick => 0.04,
        Sound::File => 0.42,
        Sound::Add => 0.07,
        Sound::Remove => 0.19,
    };
    let mut out = vec![0.0; (secs * RATE as f32) as usize];
    match sound {
        // Bright and tight, with a small seat-in just after: two parts snapping.
        Sound::Click => {
            knock(&mut out, 0.0, 0.42, &[(2350.0, 0.5, 0.006), (3900.0, 0.35, 0.004)], 0.9, 0.0025);
            knock(
                &mut out,
                0.017,
                0.62,
                &[(1480.0, 0.7, 0.011), (2900.0, 0.3, 0.006), (420.0, 0.4, 0.012)],
                0.8,
                0.003,
            );
        }
        // Lower and looser, then a second bounce: the same parts coming apart.
        Sound::Clack => {
            knock(&mut out, 0.0, 0.62, &[(760.0, 0.7, 0.020), (1240.0, 0.4, 0.012), (235.0, 0.5, 0.026)], 0.9, 0.005);
            knock(&mut out, 0.046, 0.26, &[(980.0, 0.7, 0.014), (1650.0, 0.4, 0.009)], 0.7, 0.004);
        }
        Sound::Tick => knock(&mut out, 0.0, 0.22, &[(3100.0, 0.6, 0.004), (1700.0, 0.4, 0.005)], 0.5, 0.0015),
        // Sheets going in one after another, in time with the cards gliding,
        // then the stack knocked level.
        Sound::File => {
            for (i, at) in [0.0, 0.065, 0.125, 0.18].into_iter().enumerate() {
                let up = i as f32 * 260.0;
                let gain = 0.62 + 0.05 * i as f32;
                swish(&mut out, at, 0.105, gain, (2300.0 + up, 4700.0 + up), 0x2545_F491 + i as u32 * 7919);
            }
            knock(&mut out, 0.29, 0.13, &[(210.0, 0.4, 0.014), (390.0, 0.2, 0.008)], 1.0, 0.008);
            knock(&mut out, 0.345, 0.07, &[(240.0, 0.4, 0.011), (430.0, 0.2, 0.007)], 1.0, 0.006);
        }
        // Heard after nearly every sentence, so barely there: a card put down
        // on a desk.
        Sound::Add => {
            knock(&mut out, 0.0, 0.15, &[(620.0, 0.6, 0.010), (1130.0, 0.25, 0.006)], 0.8, 0.004);
        }
        // One sheet drawn off, falling in pitch, with a faint landing.
        Sound::Remove => {
            swish(&mut out, 0.0, 0.15, 0.7, (3900.0, 1700.0), 0x1B87_3593);
            knock(&mut out, 0.115, 0.08, &[(260.0, 0.5, 0.013), (450.0, 0.2, 0.008)], 0.9, 0.007);
        }
    }
    let n = out.len();
    for (i, s) in out.iter_mut().enumerate() {
        let left = (n - i) as f32 / (0.005 * RATE as f32);
        *s = (*s * left.min(1.0)).tanh();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_audible_clean_and_distinct() {
        // Zero crossings per second: a rough stand-in for pitch.
        let pitch = |s: &[f32]| {
            let loud = &s[..s.len() / 3];
            loud.windows(2).filter(|w| w[0] * w[1] < 0.0).count() as f32 / loud.len() as f32
        };
        for s in [Sound::Click, Sound::Clack, Sound::Tick, Sound::File, Sound::Add, Sound::Remove] {
            let x = samples(s);
            let peak = x.iter().fold(0.0f32, |a, b| a.max(b.abs()));
            assert!((0.05..1.0).contains(&peak), "{s:?} {peak}");
            assert!(x.last().unwrap().abs() < 0.01 && x[0].abs() < 0.01);
        }
        // Soft paper: far quieter than a clack, and still going when that is over.
        let loud = |s: &[f32]| s.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        let file = samples(Sound::File);
        assert!(loud(&file) < 0.5 * loud(&samples(Sound::Clack)));
        // These come often, so they stay in the background too.
        for s in [Sound::Add, Sound::Remove] {
            assert!(loud(&samples(s)) < 0.5 * loud(&samples(Sound::Clack)), "{s:?}");
        }
        assert!(loud(&file[RATE as usize / 4..]) > 0.03);
        assert!(pitch(&samples(Sound::Click)) > 1.3 * pitch(&samples(Sound::Clack)));
    }
}
