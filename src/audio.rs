//! The click and the clack. Both are synthesised, so there are no sound files.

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

/// One knock: a burst of noise plus a few ringing tones that die away.
fn knock(out: &mut [f32], at: f32, gain: f32, tones: &[(f32, f32, f32)], noise: f32, noise_decay: f32) {
    let start = (at * RATE as f32) as usize;
    let mut seed = 0x1234_5678u32;
    let mut low = 0.0;
    for (i, s) in out.iter_mut().skip(start).enumerate() {
        let t = i as f32 / RATE as f32;
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let n = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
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
        for s in [Sound::Click, Sound::Clack, Sound::Tick] {
            let x = samples(s);
            let peak = x.iter().fold(0.0f32, |a, b| a.max(b.abs()));
            assert!((0.05..1.0).contains(&peak), "{s:?} {peak}");
            assert!(x.last().unwrap().abs() < 0.01 && x[0].abs() < 0.01);
        }
        assert!(pitch(&samples(Sound::Click)) > 1.3 * pitch(&samples(Sound::Clack)));
    }
}
