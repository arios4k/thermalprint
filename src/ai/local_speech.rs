//! Speech recognition on this computer, so voice typing works with every AI, needs no key
//! and keeps the recording on the computer.
//!
//! It runs whisper.cpp with OpenAI's multilingual Whisper "base" model, which recognizes
//! about 100 languages and picks the one spoken. The model isn't shipped with the app: it is
//! downloaded once, the first time someone dictates, after they agree to it, and kept in the
//! app's data folder. The download is checked against a known SHA-256 before it is used.

use anyhow::{Context, Result, anyhow, bail};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};

/// Where the model comes from: the whisper.cpp project's own model repository.
pub const MODEL_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin";
const MODEL_FILE: &str = "ggml-base-q5_1.bin";
/// The model's size in bytes, for the progress bar before the server says it.
pub const MODEL_BYTES: u64 = 59_707_625;
/// The model's SHA-256, so a damaged or swapped download is never loaded.
const MODEL_SHA256: &str = "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898";

/// The model's size for people, in megabytes as file managers count them (MiB).
pub fn model_megabytes() -> u64 {
    megabytes(MODEL_BYTES)
}

/// `bytes` in megabytes as file managers count them (MiB), rounded.
pub fn megabytes(bytes: u64) -> u64 {
    (bytes + (1 << 19)) >> 20
}

fn models_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("org", "ThermalPrint", "ThermalPrint")
        .map(|dirs| dirs.data_dir().join("speech"))
}

/// Where the model is kept once downloaded.
pub fn model_path() -> Option<PathBuf> {
    models_dir().map(|dir| dir.join(MODEL_FILE))
}

/// Whether the model has been downloaded.
pub fn installed() -> bool {
    model_path().is_some_and(|path| {
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == MODEL_BYTES)
    })
}

/// Delete the downloaded model, to free the space.
pub fn remove() -> Result<()> {
    *loaded().lock().unwrap_or_else(|e| e.into_inner()) = None;
    if let Some(path) = model_path()
        && path.exists()
    {
        std::fs::remove_file(&path)
            .with_context(|| format!("Could not delete {}", path.display()))?;
    }
    Ok(())
}

/// A model download in progress.
pub struct Download {
    done: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    result: mpsc::Receiver<Result<(), String>>,
}

impl Download {
    /// Start downloading the model in the background; `repaint` is called as it goes.
    pub fn start(repaint: impl Fn() + Send + 'static) -> Self {
        let done = Arc::new(AtomicU64::new(0));
        let total = Arc::new(AtomicU64::new(MODEL_BYTES));
        let cancel = Arc::new(AtomicBool::new(false));
        let (sender, result) = mpsc::channel();
        let (d, t, c) = (done.clone(), total.clone(), cancel.clone());
        std::thread::spawn(move || {
            let outcome = download(&d, &t, &c, &repaint).map_err(|e| format!("{e:#}"));
            let _ = sender.send(outcome);
            repaint();
        });
        Self {
            done,
            total,
            cancel,
            result,
        }
    }

    /// Bytes received so far and the whole size.
    pub fn progress(&self) -> (u64, u64) {
        (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed).max(1),
        )
    }

    /// `Some` once the download has finished, failed or been cancelled.
    pub fn finished(&self) -> Option<Result<(), String>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("The download stopped.".into())),
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn download(
    done: &AtomicU64,
    total: &AtomicU64,
    cancel: &AtomicBool,
    repaint: &dyn Fn(),
) -> Result<()> {
    let dir = models_dir().ok_or_else(|| anyhow!("This computer has no folder for app data"))?;
    std::fs::create_dir_all(&dir).with_context(|| format!("Could not create {}", dir.display()))?;
    let mut response = super::provider::agent()
        .get(MODEL_URL)
        .call()
        .map_err(|e| {
            anyhow!(crate::i18n::trf!(
                "Could not reach the download server: {error}",
                error = e
            ))
        })?;
    let status = response.status().as_u16();
    if status != 200 {
        bail!(crate::i18n::trf!(
            "The download server answered with error {status}.",
            status = status
        ));
    }
    if let Some(length) = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
    {
        total.store(length, Ordering::Relaxed);
    }
    let partial = dir.join(format!("{MODEL_FILE}.part"));
    let result = (|| -> Result<()> {
        let mut file = std::fs::File::create(&partial)
            .with_context(|| format!("Could not write {}", partial.display()))?;
        let mut body = response
            .body_mut()
            .with_config()
            .limit(MODEL_BYTES * 2)
            .reader();
        let mut hash = Sha256::new();
        let mut buffer = vec![0u8; 256 * 1024];
        let mut received = 0u64;
        let mut last_paint = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                bail!("{}", crate::i18n::tr("The download was cancelled."));
            }
            let n = body
                .read(&mut buffer)
                .context("The download was interrupted")?;
            if n == 0 {
                break;
            }
            file.write_all(&buffer[..n])
                .context("Could not save the download; is the disk full?")?;
            hash.update(&buffer[..n]);
            received += n as u64;
            done.store(received, Ordering::Relaxed);
            if received - last_paint > 512 * 1024 {
                last_paint = received;
                repaint();
            }
        }
        file.sync_all().ok();
        let digest = format!("{:x}", hash.finalize());
        if received != MODEL_BYTES || digest != MODEL_SHA256 {
            bail!(
                "{}",
                crate::i18n::tr("The downloaded speech model is damaged. Please try again.")
            );
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            let path = dir.join(MODEL_FILE);
            std::fs::rename(&partial, &path)
                .with_context(|| format!("Could not save {}", path.display()))?;
            Ok(())
        }
        Err(error) => {
            let _ = std::fs::remove_file(&partial);
            Err(error)
        }
    }
}

fn loaded() -> &'static Mutex<Option<whisper_rs::WhisperContext>> {
    static CONTEXT: OnceLock<Mutex<Option<whisper_rs::WhisperContext>>> = OnceLock::new();
    CONTEXT.get_or_init(|| Mutex::new(None))
}

/// Turn a 16 kHz mono WAV recording (as `voice::wav` makes) into text on this computer.
pub fn transcribe(wav: &[u8]) -> Result<String> {
    let samples = samples(wav)?;
    let mut guard = loaded().lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let path = model_path().filter(|_| installed()).ok_or_else(|| {
            anyhow!(
                "{}",
                crate::i18n::tr("The speech model isn't downloaded yet.")
            )
        })?;
        // whisper.cpp writes its progress to the terminal; keep it quiet.
        whisper_rs::install_logging_hooks();
        let context = whisper_rs::WhisperContext::new_with_params(
            &path,
            whisper_rs::WhisperContextParameters::default(),
        )
        .map_err(|e| anyhow!("Could not load the speech model: {e}"))?;
        *guard = Some(context);
    }
    let context = guard.as_ref().expect("loaded above");
    let mut state = context
        .create_state()
        .map_err(|e| anyhow!("Could not start speech recognition: {e}"))?;
    let mut params =
        whisper_rs::FullParams::new(whisper_rs::SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some("auto"));
    params.set_translate(false);
    params.set_no_context(true);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    params.set_suppress_blank(true);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    params.set_n_threads(threads as i32);
    state
        .full(params, &samples)
        .map_err(|e| anyhow!("Speech recognition failed: {e}"))?;
    let mut text = String::new();
    for segment in state.as_iter() {
        if let Ok(words) = segment.to_str_lossy() {
            text.push_str(&words);
        }
    }
    Ok(clean(&text))
}

/// The samples of a 16-bit mono WAV, as whisper wants them: floats from -1 to 1, with at
/// least a second of audio (whisper refuses shorter input).
fn samples(wav: &[u8]) -> Result<Vec<f32>> {
    let data = wav
        .windows(4)
        .position(|w| w == b"data")
        .map(|at| at + 8)
        .filter(|&at| at <= wav.len())
        .ok_or_else(|| anyhow!("The recording is not a WAV file"))?;
    let mut samples: Vec<f32> = wav[data..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.)
        .collect();
    let second = super::voice::RATE as usize;
    if samples.len() < second + second / 10 {
        samples.resize(second + second / 10, 0.);
    }
    Ok(samples)
}

/// Whisper marks silence and noises with bracketed notes such as "[BLANK_AUDIO]" or
/// "(music)"; those aren't words the person said.
fn clean(text: &str) -> String {
    let mut out = String::new();
    let mut closing: Option<char> = None;
    for c in text.chars() {
        match (closing, c) {
            (None, '[') => closing = Some(']'),
            (None, '(') => closing = Some(')'),
            (None, '*') => closing = Some('*'),
            (Some(end), c) if c == end => closing = None,
            (None, c) => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_notes_are_not_words() {
        assert_eq!(clean(" [BLANK_AUDIO]"), "");
        assert_eq!(
            clean(" Make a  label (music) for jars."),
            "Make a label for jars."
        );
        assert_eq!(clean("*coughs* Hello"), "Hello");
    }

    #[test]
    fn wav_samples_become_floats_of_at_least_a_second() {
        let wav = super::super::voice::wav(&[i16::MAX, i16::MIN, 0]);
        let samples = samples(&wav).unwrap();
        assert!(samples.len() >= 16_000);
        assert!((samples[0] - 1.).abs() < 0.001);
        assert_eq!(samples[1], -1.);
        assert_eq!(samples[2], 0.);
    }

    #[test]
    fn the_model_lives_in_the_app_data_folder() {
        let path = model_path().unwrap();
        assert!(path.ends_with("speech/ggml-base-q5_1.bin"));
        assert_eq!(model_megabytes(), 57);
    }

    /// Run with a downloaded model and THERMALPRINT_SPEECH_WAV pointing at a 16 kHz mono WAV.
    #[test]
    #[ignore]
    fn recognizes_a_recording() {
        let path = std::env::var("THERMALPRINT_SPEECH_WAV").expect("set THERMALPRINT_SPEECH_WAV");
        let wav = std::fs::read(path).unwrap();
        let text = transcribe(&wav).unwrap();
        println!("{text}");
        assert!(!text.is_empty());
    }
}
