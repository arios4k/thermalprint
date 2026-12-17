//! Voice typing for the AI chat: record from the microphone, then turn the words into text
//! with the person's own AI service, so they can read and change the text before sending.
//!
//! Recording uses CoreAudio on macOS and WASAPI on Windows (through cpal), and PulseAudio's
//! protocol on Linux, which PipeWire also speaks; it needs no system audio library to build.
//! Nothing is recorded until the person presses the microphone button, and the recording is
//! kept only in memory until it has been sent for transcription.

use super::provider::{self, Endpoint};
use super::{Kind, Provider};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The sample rate sent for transcription: what speech models work at internally.
pub const RATE: u32 = 16_000;
/// A recording stops by itself after this long.
pub const MAX_SECONDS: u64 = 180;
/// OpenAI's default transcription model.
pub const OPENAI_SPEECH_MODEL: &str = "gpt-transcribe";

/// How a provider turns speech into text, if it can.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Speech {
    /// `POST {base}/audio/transcriptions` (OpenAI and compatible services such as Groq or a
    /// local Whisper server), with this model.
    Transcriptions(String),
    /// Grok: `POST {base}/stt`.
    Grok,
    /// Gemini: the chat model listens to the recording and writes it down.
    Gemini(String),
}

/// How `provider` can turn speech into text, or `None` when it can't (Claude and AI command
/// line tools have no speech-to-text service).
pub fn speech(provider: &Provider) -> Option<Speech> {
    match provider.kind {
        Kind::OpenAi => Some(Speech::Transcriptions(
            Some(provider.speech_model.trim())
                .filter(|m| !m.is_empty())
                .unwrap_or(OPENAI_SPEECH_MODEL)
                .to_owned(),
        )),
        Kind::Compatible => Some(provider.speech_model.trim())
            .filter(|m| !m.is_empty())
            .map(|m| Speech::Transcriptions(m.to_owned())),
        Kind::Grok => Some(Speech::Grok),
        Kind::Gemini => Some(Speech::Gemini(provider.endpoint().model)),
        Kind::Claude | Kind::CommandLine => None,
    }
}

/// The connected AI that writes down dictation: the one the chat uses when it can, otherwise
/// the first other connected AI that can.
pub fn speech_provider<'a>(providers: &'a [Provider], chat: Option<&str>) -> Option<&'a Provider> {
    let usable = |p: &&Provider| p.ready() && speech(p).is_some();
    providers
        .iter()
        .filter(usable)
        .find(|p| Some(p.id.as_str()) == chat)
        .or_else(|| providers.iter().find(usable))
}

/// A recording in progress.
pub struct Recording {
    stop: Arc<AtomicBool>,
    /// The loudest recent sample, as f32 bits, for the level meter.
    level: Arc<AtomicU32>,
    started: Instant,
    worker: JoinHandle<Result<Vec<i16>>>,
}

impl Recording {
    /// Start recording from the default microphone. Fails when there is no microphone or the
    /// system refuses access.
    pub fn start() -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let level = Arc::new(AtomicU32::new(0));
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
        let worker = {
            let stop = stop.clone();
            let level = level.clone();
            std::thread::Builder::new()
                .name("voice".into())
                .spawn(move || capture::record(&stop, &level, &ready_tx))
                .context("Could not start recording")?
        };
        match ready_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => Ok(Self {
                stop,
                level,
                started: Instant::now(),
                worker,
            }),
            Ok(Err(error)) => {
                let _ = worker.join();
                Err(error)
            }
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                bail!("{}", crate::i18n::tr("The microphone did not respond."))
            }
        }
    }

    /// How loud the microphone is now, from 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed)).clamp(0., 1.)
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// The recording stopped by itself (time limit or the microphone went away).
    pub fn finished(&self) -> bool {
        self.worker.is_finished()
    }

    /// Stop and return the recording as a 16 kHz mono WAV file.
    pub fn finish(self) -> Result<Vec<u8>> {
        self.stop.store(true, Ordering::Relaxed);
        let samples = self
            .worker
            .join()
            .map_err(|_| anyhow!("Recording stopped unexpectedly"))??;
        if samples.len() < (RATE / 3) as usize {
            bail!(
                "{}",
                crate::i18n::tr(
                    "The recording is too short. Speak a little longer before pressing Done."
                )
            );
        }
        if samples.iter().all(|s| s.unsigned_abs() < 40) {
            bail!("{}", no_sound());
        }
        Ok(wav(&samples))
    }

    /// Stop and throw the recording away.
    pub fn cancel(self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Why a silent recording is silent, in the words of this system's settings.
fn no_sound() -> &'static str {
    #[cfg(target_os = "macos")]
    return crate::i18n::tr(
        "No sound was recorded. Check that ThermalPrint may use the microphone in System Settings → Privacy & Security → Microphone, and that the right microphone is chosen in System Settings → Sound.",
    );
    #[cfg(windows)]
    return crate::i18n::tr(
        "No sound was recorded. Check that ThermalPrint may use the microphone in Settings → Privacy & security → Microphone, and that the right microphone is chosen in Settings → System → Sound.",
    );
    #[cfg(not(any(target_os = "macos", windows)))]
    crate::i18n::tr(
        "No sound was recorded. Check that the microphone is on and chosen as the input in your system's sound settings.",
    )
}

/// Mix to mono and resample to [`RATE`] with linear interpolation, which is plenty for
/// speech.
pub fn to_speech_rate(samples: &[f32], channels: usize, rate: u32) -> Vec<i16> {
    let channels = channels.max(1);
    let mono: Vec<f32> = samples
        .chunks(channels)
        .map(|frame| frame.iter().sum::<f32>() / frame.len() as f32)
        .collect();
    if mono.is_empty() || rate == 0 {
        return Vec::new();
    }
    let step = rate as f64 / RATE as f64;
    let count = (mono.len() as f64 / step).floor() as usize;
    (0..count)
        .map(|i| {
            let position = i as f64 * step;
            let index = position as usize;
            let fraction = (position - index as f64) as f32;
            let a = mono[index];
            let b = mono.get(index + 1).copied().unwrap_or(a);
            ((a + (b - a) * fraction).clamp(-1., 1.) * i16::MAX as f32) as i16
        })
        .collect()
}

/// A 16-bit mono WAV file at [`RATE`].
pub fn wav(samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

fn multipart(fields: &[(&str, &str)], wav: &[u8]) -> (String, Vec<u8>) {
    let boundary = format!(
        "thermalprint-{:x}",
        chrono::Local::now()
            .timestamp_nanos_opt()
            .unwrap_or_default()
    );
    let mut body = Vec::with_capacity(wav.len() + 512);
    for (name, value) in fields {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    // The file goes last: Grok requires it.
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"dictation.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes(),
    );
    body.extend_from_slice(wav);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn send(endpoint: &Endpoint, path: &str, content_type: &str, body: &[u8]) -> Result<Value> {
    let request = provider::agent()
        .post(&provider::url(&endpoint.base_url, path))
        .header("Content-Type", content_type);
    let mut response = provider::with_auth(endpoint, request)
        .send(body)
        .map_err(|e| provider::unreachable(endpoint, e))?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    if status != 200 {
        return Err(provider::failure(status, &text));
    }
    serde_json::from_str(&text).context("The AI service sent an unreadable answer")
}

/// Turn a WAV recording into text with `provider`'s speech service.
pub fn transcribe(provider: &Provider, wav: &[u8]) -> Result<String> {
    let endpoint = provider.endpoint();
    let speech = speech(provider)
        .ok_or_else(|| anyhow!("{} cannot turn speech into text", provider.name))?;
    let text = match speech {
        Speech::Transcriptions(model) => {
            let (content_type, body) =
                multipart(&[("model", &model), ("response_format", "json")], wav);
            send(&endpoint, "audio/transcriptions", &content_type, &body)?
                .get("text")
                .and_then(Value::as_str)
                .map(str::to_owned)
        }
        Speech::Grok => {
            let (content_type, body) = multipart(&[], wav);
            send(&endpoint, "stt", &content_type, &body)?
                .get("text")
                .and_then(Value::as_str)
                .map(str::to_owned)
        }
        Speech::Gemini(model) => {
            use base64::Engine as _;
            let request = json!({
                "model": model,
                "messages": [{"role": "user", "content": [
                    {"type": "text", "text": "Write down exactly what is said in this recording, in the language it is spoken. Reply with only the spoken words, without quotes or comments. If nothing is said, reply with nothing."},
                    {"type": "input_audio", "input_audio": {"data": base64::engine::general_purpose::STANDARD.encode(wav), "format": "wav"}}
                ]}]
            });
            send(
                &endpoint,
                "chat/completions",
                "application/json",
                request.to_string().as_bytes(),
            )?
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .map(str::to_owned)
        }
    };
    let text = text.unwrap_or_default().trim().to_owned();
    if text.is_empty() {
        bail!(
            "{}",
            crate::i18n::tr(
                "No words were recognized. Try again a little closer to the microphone."
            )
        );
    }
    Ok(text)
}

/// Put dictated text at the end of what is already typed.
pub fn append(input: &mut String, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    if !input.trim().is_empty() && !input.ends_with([' ', '\n']) {
        input.push(' ');
    }
    input.push_str(text);
}

fn store_level(level: &AtomicU32, peak: f32) {
    level.store(peak.clamp(0., 1.).to_bits(), Ordering::Relaxed);
}

#[cfg(any(windows, target_os = "macos"))]
mod capture {
    use super::{MAX_SECONDS, store_level, to_speech_rate};
    use anyhow::{Result, anyhow};
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};

    pub fn record(
        stop: &AtomicBool,
        level: &Arc<AtomicU32>,
        ready: &mpsc::Sender<Result<()>>,
    ) -> Result<Vec<i16>> {
        let opened = (|| -> Result<_> {
            let host = cpal::default_host();
            let device = host
                .default_input_device()
                .ok_or_else(|| anyhow!("{}", crate::i18n::tr("No microphone was found. Connect one, or choose it as the input in your system's sound settings.")))?;
            let config = device.default_input_config().map_err(|e| {
                anyhow!(
                    "{} ({e})",
                    crate::i18n::tr("The microphone could not be opened.")
                )
            })?;
            let channels = config.channels() as usize;
            let rate = config.sample_rate();
            let buffer = Arc::new(Mutex::new(Vec::<f32>::new()));
            let format = config.sample_format();
            let stream_config: cpal::StreamConfig = config.into();
            let stream = build(
                &device,
                stream_config,
                format,
                buffer.clone(),
                level.clone(),
            )?;
            stream.play().map_err(|e| {
                anyhow!(
                    "{} ({e})",
                    crate::i18n::tr("The microphone could not be opened.")
                )
            })?;
            Ok((stream, buffer, channels, rate))
        })();
        let (stream, buffer, channels, rate) = match opened {
            Ok(opened) => {
                let _ = ready.send(Ok(()));
                opened
            }
            Err(error) => {
                let _ = ready.send(Err(anyhow!("{error:#}")));
                return Err(error);
            }
        };
        let started = Instant::now();
        while !stop.load(Ordering::Relaxed) && started.elapsed() < Duration::from_secs(MAX_SECONDS)
        {
            std::thread::sleep(Duration::from_millis(30));
        }
        drop(stream);
        let samples = std::mem::take(&mut *buffer.lock().map_err(|_| anyhow!("Recording failed"))?);
        Ok(to_speech_rate(&samples, channels, rate))
    }

    fn build(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        format: cpal::SampleFormat,
        buffer: Arc<Mutex<Vec<f32>>>,
        level: Arc<AtomicU32>,
    ) -> Result<cpal::Stream> {
        fn push<T: Copy>(
            data: &[T],
            buffer: &Mutex<Vec<f32>>,
            level: &AtomicU32,
            convert: impl Fn(T) -> f32,
        ) {
            let mut peak = 0f32;
            if let Ok(mut buffer) = buffer.lock() {
                buffer.extend(data.iter().map(|&s| {
                    let v = convert(s);
                    peak = peak.max(v.abs());
                    v
                }));
            }
            store_level(level, peak);
        }
        let error = |e: cpal::Error| eprintln!("Microphone: {e}");
        let stream = match format {
            cpal::SampleFormat::F32 => device.build_input_stream(
                config,
                move |d: &[f32], _: &_| push(d, &buffer, &level, |s| s),
                error,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_input_stream(
                config,
                move |d: &[i16], _: &_| push(d, &buffer, &level, |s| s as f32 / i16::MAX as f32),
                error,
                None,
            ),
            cpal::SampleFormat::I32 => device.build_input_stream(
                config,
                move |d: &[i32], _: &_| push(d, &buffer, &level, |s| s as f32 / i32::MAX as f32),
                error,
                None,
            ),
            cpal::SampleFormat::U16 => device.build_input_stream(
                config,
                move |d: &[u16], _: &_| push(d, &buffer, &level, |s| (s as f32 - 32768.) / 32768.),
                error,
                None,
            ),
            other => {
                return Err(anyhow!(
                    "{} ({other})",
                    crate::i18n::tr("The microphone could not be opened.")
                ));
            }
        };
        stream.map_err(|e| {
            anyhow!(
                "{} ({e})",
                crate::i18n::tr("The microphone could not be opened.")
            )
        })
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod capture {
    //! PulseAudio's native protocol, which PipeWire (pipewire-pulse) also serves. The server
    //! does the mixing and resampling, so the stream arrives as 16 kHz mono already.

    use super::{MAX_SECONDS, RATE, store_level};
    use anyhow::{Context, Result, anyhow, bail};
    use pulseaudio::protocol;
    use std::io::{BufReader, Read};
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    /// Where the sound server listens: the usual environment variables, then the standard
    /// place for this user (inside a Snap, `XDG_RUNTIME_DIR` points elsewhere).
    fn socket() -> Option<PathBuf> {
        use std::os::unix::fs::MetadataExt;
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(server) = std::env::var("PULSE_SERVER") {
            for part in server.split_whitespace() {
                if let Some(path) = part.strip_prefix("unix:") {
                    candidates.push(path.into());
                }
            }
        }
        if let Ok(dir) = std::env::var("PULSE_RUNTIME_PATH") {
            candidates.push(PathBuf::from(dir).join("native"));
        }
        if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
            candidates.push(PathBuf::from(dir).join("pulse/native"));
        }
        if let Ok(meta) = std::fs::metadata("/proc/self") {
            candidates.push(PathBuf::from(format!(
                "/run/user/{}/pulse/native",
                meta.uid()
            )));
        }
        candidates.into_iter().find(|p| p.exists())
    }

    fn cookie() -> Vec<u8> {
        let mut paths: Vec<PathBuf> = Vec::new();
        if let Ok(path) = std::env::var("PULSE_COOKIE") {
            paths.push(path.into());
        }
        // Inside a Snap, HOME is the Snap's own folder; SNAP_REAL_HOME is the person's.
        for home in ["SNAP_REAL_HOME", "HOME"] {
            if let Ok(home) = std::env::var(home) {
                paths.push(PathBuf::from(&home).join(".config/pulse/cookie"));
                paths.push(PathBuf::from(home).join(".pulse-cookie"));
            }
        }
        paths
            .iter()
            .find_map(|p| std::fs::read(p).ok())
            .unwrap_or_default()
    }

    fn open() -> Result<(BufReader<UnixStream>, u16, u32)> {
        let path = socket().ok_or_else(|| {
            anyhow!(
                "{}",
                crate::i18n::tr(
                    "The sound system could not be reached. Voice typing needs PipeWire or PulseAudio, which most Linux desktops use. In the Snap, also run: sudo snap connect thermalprint:audio-record"
                )
            )
        })?;
        let stream = UnixStream::connect(&path).with_context(|| {
            format!(
                "Could not connect to the sound system at {}",
                path.display()
            )
        })?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut sock = BufReader::new(stream);
        let auth = protocol::AuthParams {
            version: protocol::MAX_VERSION,
            supports_shm: false,
            supports_memfd: false,
            cookie: cookie(),
        };
        protocol::write_command_message(
            sock.get_mut(),
            0,
            &protocol::Command::Auth(auth),
            protocol::MAX_VERSION,
        )?;
        let (_, reply) =
            protocol::read_reply_message::<protocol::AuthReply>(&mut sock, protocol::MAX_VERSION)
                .context("The sound system refused the connection")?;
        let version = protocol::MAX_VERSION.min(reply.version);
        let mut props = protocol::Props::new();
        props.set(protocol::Prop::ApplicationName, c"ThermalPrint");
        protocol::write_command_message(
            sock.get_mut(),
            1,
            &protocol::Command::SetClientName(props),
            version,
        )?;
        let _ = protocol::read_reply_message::<protocol::SetClientNameReply>(&mut sock, version)?;
        let mut stream_props = protocol::Props::new();
        stream_props.set(protocol::Prop::MediaName, c"Voice typing");
        let params = protocol::RecordStreamParams {
            sample_spec: protocol::SampleSpec {
                format: protocol::SampleFormat::S16Le,
                channels: 1,
                sample_rate: RATE,
            },
            channel_map: protocol::ChannelMap::mono(),
            source_name: Some(protocol::DEFAULT_SOURCE.to_owned()),
            buffer_attr: protocol::stream::BufferAttr {
                // About 100 ms per packet, so the level meter moves smoothly.
                fragment_size: RATE / 10 * 2,
                ..Default::default()
            },
            props: stream_props,
            ..Default::default()
        };
        protocol::write_command_message(
            sock.get_mut(),
            2,
            &protocol::Command::CreateRecordStream(params),
            version,
        )?;
        let (_, reply) = protocol::read_reply_message::<protocol::CreateRecordStreamReply>(&mut sock, version).map_err(|e| {
            anyhow!(
                "{} ({e})",
                crate::i18n::tr("No microphone was found. Connect one, or choose it as the input in your system's sound settings.")
            )
        })?;
        if reply.sample_spec.format != protocol::SampleFormat::S16Le
            || reply.sample_spec.channels != 1
        {
            bail!("The sound system offered an unexpected recording format");
        }
        Ok((sock, version, reply.channel))
    }

    pub fn record(
        stop: &AtomicBool,
        level: &AtomicU32,
        ready: &mpsc::Sender<Result<()>>,
    ) -> Result<Vec<i16>> {
        let (mut sock, version, channel) = match open() {
            Ok(opened) => {
                let _ = ready.send(Ok(()));
                opened
            }
            Err(error) => {
                let _ = ready.send(Err(anyhow!("{error:#}")));
                return Err(error);
            }
        };
        let mut samples: Vec<i16> = Vec::new();
        let mut buf = Vec::new();
        let started = Instant::now();
        let limit = Duration::from_secs(MAX_SECONDS);
        while !stop.load(Ordering::Relaxed) && started.elapsed() < limit {
            let descriptor = match protocol::read_descriptor(&mut sock) {
                Ok(d) => d,
                Err(protocol::ProtocolError::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(anyhow!("The microphone stopped: {e}")),
            };
            if descriptor.channel == u32::MAX {
                // A message from the server, such as the microphone being unplugged.
                let _ = protocol::Command::read_tag_prefixed(&mut sock, version)?;
                continue;
            }
            buf.resize(descriptor.length as usize, 0);
            sock.read_exact(&mut buf)?;
            if descriptor.channel != channel {
                continue;
            }
            let mut peak = 0f32;
            for pair in buf.as_chunks::<2>().0 {
                let s = i16::from_le_bytes(*pair);
                peak = peak.max((s as f32 / i16::MAX as f32).abs());
                samples.push(s);
            }
            store_level(level, peak);
        }
        let _ = protocol::write_command_message(
            sock.get_mut(),
            3,
            &protocol::Command::DeleteRecordStream(channel),
            version,
        );
        Ok(samples)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records 4 seconds from the real default microphone. Run it on a computer with
    /// one, while talking: `cargo test --release records_from_the_microphone -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a microphone and someone talking"]
    fn records_from_the_microphone() {
        let recording = Recording::start().expect("the microphone should start");
        let mut loudest = 0f32;
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            loudest = loudest.max(recording.level());
        }
        let wav = recording.finish().expect("the recording should have sound");
        println!(
            "loudest level {loudest:.2}, {} bytes of 16 kHz mono WAV",
            wav.len()
        );
        assert!(wav.len() > 44 + 3 * RATE as usize * 2);
    }

    #[test]
    fn resamples_and_mixes_to_mono() {
        // One second of stereo at 48 kHz becomes one second of mono at 16 kHz.
        let stereo: Vec<f32> = (0..48_000).flat_map(|_| [0.5, 0.0]).collect();
        let out = to_speech_rate(&stereo, 2, 48_000);
        assert_eq!(out.len(), 16_000);
        assert!(out.iter().all(|&s| (s - i16::MAX / 4).abs() < 2));
    }

    #[test]
    fn writes_a_wav_header() {
        let file = wav(&[0, 1, -1]);
        assert_eq!(&file[0..4], b"RIFF");
        assert_eq!(&file[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(file[24..28].try_into().unwrap()), RATE);
        assert_eq!(u32::from_le_bytes(file[40..44].try_into().unwrap()), 6);
        assert_eq!(file.len(), 50);
    }

    #[test]
    fn picks_who_writes_down_dictation() {
        let mut claude = Provider::new(Kind::Claude);
        claude.id = "c".into();
        claude.verified = true;
        let mut gemini = Provider::new(Kind::Gemini);
        gemini.id = "g".into();
        gemini.verified = true;
        let mut local = Provider::new(Kind::Compatible);
        local.id = "l".into();
        local.model = "llama".into();
        local.verified = true;
        assert_eq!(speech(&claude), None);
        assert_eq!(
            speech(&local),
            None,
            "a compatible service needs a speech model"
        );
        local.speech_model = "whisper-large-v3".into();
        assert_eq!(
            speech(&local),
            Some(Speech::Transcriptions("whisper-large-v3".into()))
        );
        assert_eq!(
            speech(&Provider::new(Kind::OpenAi)),
            Some(Speech::Transcriptions(OPENAI_SPEECH_MODEL.into()))
        );
        for p in [&claude, &gemini, &local] {
            super::super::keys::save(&p.id, "test-key");
        }
        let all = vec![claude, gemini, local];
        // Claude can't, so the first connected AI that can does it.
        assert_eq!(
            speech_provider(&all, Some("c")).map(|p| p.id.as_str()),
            Some("g")
        );
        assert_eq!(
            speech_provider(&all, Some("l")).map(|p| p.id.as_str()),
            Some("l")
        );
        assert!(speech_provider(&all[..1], Some("c")).is_none());
    }

    #[test]
    fn multipart_puts_the_file_last() {
        let (kind, body) = multipart(&[("model", "m")], b"WAV");
        let boundary = kind.split("boundary=").nth(1).unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(text.find("name=\"model\"").unwrap() < text.find("name=\"file\"").unwrap());
        assert!(text.ends_with(&format!("\r\n--{boundary}--\r\n")));
    }

    #[test]
    fn appends_dictation_after_typed_text() {
        let mut input = String::from("Make a label");
        append(&mut input, " for aisle B ");
        assert_eq!(input, "Make a label for aisle B");
        let mut empty = String::new();
        append(&mut empty, "Hello");
        assert_eq!(empty, "Hello");
    }
}
