use crate::gigaam::GigaAm;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::{thread, time::Duration};

pub const RATE: usize = 16_000;
pub type Transcript = Result<String, &'static str>;
const SILENCE: &str = "Не расслышал речь";

enum Job {
    WarmUp,
    Recognize(Vec<i16>, Sender<Transcript>),
}

pub struct Speech(Sender<Job>);

impl Speech {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut state = None;
            loop {
                let job = match rx.recv_timeout(Duration::from_secs(90)) {
                    Ok(job) => job,
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {
                        state = None;
                        continue;
                    }
                };
                // Load during dictation, reuse for consecutive phrases, free on idle.
                let engine = state.get_or_insert_with(GigaAm::load);
                if let Job::Recognize(samples, reply) = job {
                    let result = match engine {
                        Ok(engine) => transcribe(engine, &samples),
                        Err(message) => Err(*message),
                    };
                    // Cancellation drops the receiver, so stale text cannot be inserted.
                    let _ = reply.send(result);
                }
            }
        });
        Self(tx)
    }

    pub fn warm_up(&self) {
        let _ = self.0.send(Job::WarmUp);
    }

    pub fn recognize(&self, samples: Vec<i16>) -> Receiver<Transcript> {
        let (tx, rx) = mpsc::channel();
        let _ = self.0.send(Job::Recognize(samples, tx));
        rx
    }
}

fn prepare(samples: &[i16]) -> Result<Vec<f32>, &'static str> {
    // Measure the background level in the quietest fifth of the recording.
    // Require 80 ms above it, without trimming quiet syllables at either end.
    const FRAME: usize = RATE / 50;
    let mut energy: Vec<i64> = samples
        .as_chunks::<FRAME>()
        .0
        .iter()
        .map(|frame| frame.iter().map(|&s| i64::from(s).pow(2)).sum())
        .collect();
    if energy.len() < 4 {
        return Err(SILENCE);
    }
    let index = energy.len() / 5;
    let floor = *energy.select_nth_unstable(index).1;
    let threshold = (2 * floor).max(FRAME as i64 * 3 * 3);
    if energy.iter().filter(|&&e| e > threshold).nth(3).is_none() {
        return Err(SILENCE);
    }

    // Bring quiet input up to -18 dBFS at most, with a 30 dB gain limit.
    let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    let gain = (4096.0 / f32::from(peak)).clamp(1.0, 32.0);
    let mut pcm: Vec<f32> = samples
        .iter()
        .map(|&s| f32::from(s) * gain / 32768.0)
        .collect();
    pcm.resize(pcm.len().max(RATE / 2), 0.0);
    Ok(pcm)
}

// Bound attention memory on long recordings. Split at the quietest 120 ms
// near the end of each chunk, keeping at least one second for the next one.
fn chunk_len(pcm: &[f32]) -> usize {
    const LIMIT: usize = RATE * 30;
    const WINDOW: usize = RATE * 12 / 100;
    if pcm.len() <= LIMIT {
        return pcm.len();
    }
    let end = LIMIT.min(pcm.len() - RATE);
    let start = end - 5 * RATE;
    let (offset, _) = pcm[start..end]
        .windows(WINDOW)
        .step_by(RATE / 25)
        .enumerate()
        .map(|(i, frame)| (i * (RATE / 25), frame.iter().map(|s| s * s).sum::<f32>()))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    start + offset + WINDOW / 2
}

fn transcribe(engine: &mut GigaAm, samples: &[i16]) -> Transcript {
    let pcm = prepare(samples)?;
    let mut rest = pcm.as_slice();
    let mut text = String::new();
    while !rest.is_empty() {
        let (chunk, tail) = rest.split_at(chunk_len(rest));
        let part = engine.recognize(chunk)?;
        text.push_str(&part);
        text.push(' ');
        rest = tail;
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().any(char::is_alphanumeric) {
        Ok(text)
    } else {
        Err(SILENCE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_steady_noise_and_isolated_clicks_are_ignored() {
        let mut audio = vec![0; RATE * 2];
        assert!(prepare(&audio).is_err());
        audio[RATE] = i16::MIN;
        assert!(prepare(&audio).is_err());
        let mut seed = 42u32;
        for sample in &mut audio {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *sample = (seed >> 16) as i16 / 256;
        }
        assert!(prepare(&audio).is_err());
    }

    #[test]
    fn quiet_edges_survive_and_short_phrases_are_padded() {
        let mut audio = vec![12; RATE / 4];
        audio[RATE / 16..RATE / 8].fill(1);
        audio[0] = -9;
        let pcm = prepare(&audio).unwrap();
        assert_eq!(pcm.len(), RATE / 2);
        assert!(pcm[0] < -9.0 / 32768.0);
        assert!(pcm[audio.len() - 1] > 12.0 / 32768.0);
        assert_eq!(pcm.last(), Some(&0.0));
    }

    #[test]
    fn long_dictation_splits_during_a_pause() {
        let mut pcm = vec![0.1; RATE * 31];
        pcm[RATE * 27..RATE * 28].fill(0.0);
        assert!((RATE * 27..RATE * 28).contains(&chunk_len(&pcm)));
        assert_eq!(chunk_len(&pcm[..RATE]), RATE);
    }
}
