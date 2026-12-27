//! Sounds made from noise and plain waves by the browser's own audio. `note` slides a wave from one
//! pitch to another as it fades, `puff` does the same to a band of noise, and between them they
//! make knocks, chimes, whooshes and zaps. `Hum` is a sound that goes on, turned up, down and
//! brighter as the game moves.
//!
//! A sound that cannot be made is a sound not heard: the game goes on, so nothing here fails.

use wasm_bindgen::JsValue;
use web_sys::{
    AudioBuffer, AudioContext, AudioContextState, AudioNode, AudioParam, AudioScheduledSourceNode,
    BiquadFilterNode, BiquadFilterType, GainNode, OscillatorType,
};

/// The shortest a faded sound's volume goes: an exponential fade cannot reach nothing.
const QUIET: f32 = 0.0005;
/// Seconds a hum takes to follow what it is set to.
const FOLLOW: f64 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wave {
    /// Round and plain: chimes and thuds.
    Sine,
    /// A little brighter.
    Triangle,
    /// Buzzing: engines, electricity, alarms.
    Saw,
}

/// What a hum is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Noise,
    /// Two waves this many hertz apart, so they beat against each other.
    Waves(Wave, f32),
}

pub struct Speaker {
    ctx: AudioContext,
    out: GainNode,
    noise: AudioBuffer,
}

/// A sound that goes on. It is silent until `set`.
pub struct Hum {
    ctx: AudioContext,
    volume: GainNode,
    tone: BiquadFilterNode,
    /// The pitches of its waves, and how far each is from the one set.
    pitches: Vec<(AudioParam, f32)>,
}

fn shape(wave: Wave) -> OscillatorType {
    match wave {
        Wave::Sine => OscillatorType::Sine,
        Wave::Triangle => OscillatorType::Triangle,
        Wave::Saw => OscillatorType::Sawtooth,
    }
}

impl Speaker {
    /// Everything it plays is `volume` as loud, 0 to 1. Call it inside a tap (`on_tap`), or the
    /// browser keeps it silent.
    pub fn new(volume: f32) -> Result<Speaker, JsValue> {
        let ctx = AudioContext::new()?;
        let rate = ctx.sample_rate();
        let n = (rate * 2.0) as u32;
        let noise = ctx.create_buffer(1, n, rate)?;
        // Half white, half slow wandering: weight as well as hiss. It is only heard, so any
        // random numbers will do.
        let (mut seed, mut slow) = (0x2545_F491u32, 0.0f32);
        let samples: Vec<f32> = (0..n)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let white = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
                slow = slow * 0.985 + white * 0.12;
                (white * 0.3 + slow * 0.7).clamp(-1.0, 1.0)
            })
            .collect();
        noise.copy_to_channel(&samples, 0)?;
        let out = ctx.create_gain()?;
        out.gain().set_value(volume);
        out.connect_with_audio_node(&ctx.destination())?;
        Ok(Speaker { ctx, out, noise })
    }

    /// Starts again after the phone has been locked or another app has had the sound. Call it
    /// inside a tap.
    pub fn wake(&self) {
        if self.ctx.state() != AudioContextState::Running {
            // It answers when it has; there is nothing to do if it can't.
            let _ = self.ctx.resume();
        }
    }

    /// A wave that slides from one pitch to another, hertz, as it fades out over `long` seconds,
    /// starting `after` seconds from now.
    pub fn note(&self, wave: Wave, after: f64, (from, to): (f32, f32), long: f64, loud: f32) {
        let make = || -> Result<(), JsValue> {
            let at = self.ctx.current_time() + after;
            let voice = self.ctx.create_oscillator()?;
            voice.set_type(shape(wave));
            slide(&voice.frequency(), at, from, to, long)?;
            let fade = self.fade(at, long, loud)?;
            voice.connect_with_audio_node(&fade)?;
            voice.start_with_when(at)?;
            voice.stop_with_when(at + long)
        };
        let _ = make();
    }

    /// A band of noise that slides from one pitch to another, hertz, as it fades out over `long`
    /// seconds, starting `after` seconds from now.
    pub fn puff(&self, after: f64, (from, to): (f32, f32), long: f64, loud: f32) {
        let make = || -> Result<(), JsValue> {
            let at = self.ctx.current_time() + after;
            let source = self.ctx.create_buffer_source()?;
            source.set_buffer(Some(&self.noise));
            let tone = self.ctx.create_biquad_filter()?;
            tone.set_type(BiquadFilterType::Bandpass);
            slide(&tone.frequency(), at, from, to, long)?;
            source.connect_with_audio_node(&tone)?;
            let fade = self.fade(at, long, loud)?;
            tone.connect_with_audio_node(&fade)?;
            source.start_with_when(at)?;
            let source: &AudioScheduledSourceNode = &source;
            source.stop_with_when(at + long)
        };
        let _ = make();
    }

    /// A gain that starts at `loud` at `at` and fades out over `long` seconds.
    fn fade(&self, at: f64, long: f64, loud: f32) -> Result<GainNode, JsValue> {
        let gain = self.ctx.create_gain()?;
        gain.gain().set_value_at_time(loud.max(QUIET), at)?;
        gain.gain()
            .exponential_ramp_to_value_at_time(QUIET, at + long)?;
        gain.connect_with_audio_node(&self.out)?;
        Ok(gain)
    }

    /// Starts a sound that goes on, silent until it is set.
    pub fn hum(&self, source: Source) -> Result<Hum, JsValue> {
        let tone = self.ctx.create_biquad_filter()?;
        tone.set_type(BiquadFilterType::Lowpass);
        tone.frequency().set_value(200.0);
        let volume = self.ctx.create_gain()?;
        volume.gain().set_value(0.0);
        tone.connect_with_audio_node(&volume)?;
        volume.connect_with_audio_node(&self.out)?;
        let into: &AudioNode = &tone;
        let mut pitches = Vec::new();
        match source {
            Source::Noise => {
                let noise = self.ctx.create_buffer_source()?;
                noise.set_buffer(Some(&self.noise));
                noise.set_loop(true);
                noise.connect_with_audio_node(into)?;
                noise.start()?;
            }
            Source::Waves(wave, apart) => {
                for off in [-apart / 2.0, apart / 2.0] {
                    let voice = self.ctx.create_oscillator()?;
                    voice.set_type(shape(wave));
                    voice.connect_with_audio_node(into)?;
                    voice.start()?;
                    pitches.push((voice.frequency(), off));
                }
            }
        }
        Ok(Hum {
            ctx: self.ctx.clone(),
            volume,
            tone,
            pitches,
        })
    }
}

fn slide(p: &AudioParam, at: f64, from: f32, to: f32, long: f64) -> Result<(), JsValue> {
    p.set_value_at_time(from.max(1.0), at)?;
    p.exponential_ramp_to_value_at_time(to.max(1.0), at + long)?;
    Ok(())
}

impl Hum {
    /// Eases to this loudness, this pitch in hertz (noise has none), and nothing brighter than
    /// `bright` hertz.
    pub fn set(&self, loud: f32, pitch: f32, bright: f32) {
        let now = self.ctx.current_time();
        let _ = self.volume.gain().set_target_at_time(loud, now, FOLLOW);
        let _ = self
            .tone
            .frequency()
            .set_target_at_time(bright, now, FOLLOW);
        for (param, off) in &self.pitches {
            let _ = param.set_target_at_time((pitch + off).max(1.0), now, FOLLOW);
        }
    }
}
