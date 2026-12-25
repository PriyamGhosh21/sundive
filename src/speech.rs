//! Saying replies aloud, with a natural voice run by Piper (MIT) where one is installed, or a
//! voice built into Windows. Either way it is made on this PC and nothing is sent anywhere.
//! One thread speaks, one sentence after another.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use windows::Media::SpeechSynthesis::{SpeechSynthesizer, VoiceGender};
use windows::Storage::Streams::DataReader;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::core::{HSTRING, PCWSTR};

/// The longest thing read out; the card has the rest.
const MOST_CHARS: usize = 220;
/// A loaded voice takes about 100 MB, so it goes when the talking has stopped.
const UNLOAD_AFTER: Duration = Duration::from_secs(60);
/// Short phrases are said over and over, so their sound is kept.
const KEPT_CHARS: usize = 24;
const NO_WINDOW: u32 = 0x0800_0000;

/// The voice picked in Settings; empty picks one.
static CHOSEN: Mutex<String> = Mutex::new(String::new());

/// A voice that can be picked: `piper:<file name>` or `windows:<display name>`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Voice {
    pub id: String,
    pub label: String,
}

pub fn choose(id: &str) {
    let mut chosen = CHOSEN.lock().unwrap_or_else(|p| p.into_inner());
    if *chosen != id {
        *chosen = id.to_string();
    }
}

fn folder() -> PathBuf {
    crate::store::default_data_dir().join("speech")
}

/// The natural voices that are installed, by file name.
fn natural() -> Vec<String> {
    if !folder().join("piper").join("piper.exe").is_file() {
        return Vec::new();
    }
    let mut names: Vec<String> = std::fs::read_dir(folder().join("voices"))
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let onnx = path.extension()? == "onnx" && path.with_extension("onnx.json").is_file();
            onnx.then(|| path.file_stem()?.to_str().map(str::to_string)).flatten()
        })
        .collect();
    names.sort();
    names
}

/// "en_US-amy-medium" as "Amy · natural (US)".
fn natural_label(file: &str) -> String {
    let mut parts = file.split('-');
    let region = parts.next().and_then(|l| l.split('_').nth(1)).unwrap_or_default();
    let mut name: String = parts.next().unwrap_or(file).replace('_', " ");
    if let Some(first) = name.get(..1) {
        name = first.to_uppercase() + &name[1..];
    }
    if region.is_empty() { format!("{name} · natural") } else { format!("{name} · natural ({region})") }
}

fn windows_voices() -> windows::core::Result<Vec<Voice>> {
    let mut found = Vec::new();
    for voice in SpeechSynthesizer::AllVoices()? {
        let name = voice.DisplayName()?.to_string();
        let gender = if voice.Gender()? == VoiceGender::Female { "female" } else { "male" };
        let short = name.strip_prefix("Microsoft ").unwrap_or(&name);
        let label = format!("{short} · Windows, {gender} ({})", voice.Language()?);
        found.push(Voice { id: format!("windows:{name}"), label });
    }
    Ok(found)
}

/// Every voice on this PC, looked up once.
pub fn voices() -> Vec<Voice> {
    static VOICES: OnceLock<Vec<Voice>> = OnceLock::new();
    VOICES
        .get_or_init(|| {
            let mut all: Vec<Voice> =
                natural().iter().map(|file| Voice { id: format!("piper:{file}"), label: natural_label(file) }).collect();
            all.extend(windows_voices().unwrap_or_default());
            all
        })
        .clone()
}

/// The voice to use now: the chosen one if it is still installed, else a natural one, else a
/// female Windows one.
fn current() -> String {
    let chosen = CHOSEN.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let all = voices();
    all.iter()
        .find(|v| v.id == chosen)
        .or_else(|| all.iter().find(|v| v.id.starts_with("piper:")))
        .or_else(|| all.iter().find(|v| v.label.contains("female")))
        .map(|v| v.id.clone())
        .unwrap_or_default()
}

/// Piper left running, so that only the first sentence waits for the voice to load.
struct Piper {
    file: String,
    child: Child,
    text: ChildStdin,
    made: Receiver<String>,
    out: PathBuf,
}

impl Piper {
    fn start(file: &str) -> Option<Piper> {
        use std::os::windows::process::CommandExt;
        let out = std::env::temp_dir().join(format!("dayglass-voice-{}", std::process::id()));
        std::fs::create_dir_all(&out).ok()?;
        let mut child = Command::new(folder().join("piper").join("piper.exe"))
            .arg("--model")
            .arg(folder().join("voices").join(format!("{file}.onnx")))
            .arg("--output_dir")
            .arg(&out)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(NO_WINDOW)
            .spawn()
            .ok()?;
        let (text, lines) = (child.stdin.take()?, BufReader::new(child.stdout.take()?));
        let (send, made) = channel();
        thread::spawn(move || {
            for line in lines.lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        Some(Piper { file: file.to_string(), child, text, made, out })
    }

    /// The words as a WAV file.
    fn say(&mut self, words: &str) -> Option<Vec<u8>> {
        writeln!(self.text, "{words}").ok()?;
        self.text.flush().ok()?;
        let path = PathBuf::from(self.made.recv_timeout(Duration::from_secs(15)).ok()?.trim());
        let wav = std::fs::read(&path).ok();
        let _ = std::fs::remove_file(path);
        wav
    }
}

impl Drop for Piper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.out);
    }
}

#[derive(Default)]
struct Maker {
    piper: Option<Piper>,
    kept: HashMap<(String, String), Vec<u8>>,
}

impl Maker {
    fn sound(&mut self, words: &str) -> Option<Vec<u8>> {
        let voice = current();
        let key = (voice.clone(), words.to_string());
        if let Some(wav) = self.kept.get(&key) {
            return Some(wav.clone());
        }
        let wav = voice.strip_prefix("piper:").and_then(|file| self.natural(file, words)).or_else(|| {
            voiced(words, voice.strip_prefix("windows:").unwrap_or_default()).ok()
        })?;
        if words.len() <= KEPT_CHARS && self.kept.len() < 32 {
            self.kept.insert(key, wav.clone());
        }
        Some(wav)
    }

    fn natural(&mut self, file: &str, words: &str) -> Option<Vec<u8>> {
        if self.piper.as_ref().is_none_or(|p| p.file != file) {
            self.piper = Piper::start(file);
        }
        let wav = self.piper.as_mut()?.say(words);
        if wav.is_none() {
            self.piper = None;
        }
        wav
    }
}

enum Order {
    /// Words, and who to tell once they have been spoken or dropped.
    Say(String, Option<Sender<()>>),
    Hush,
}

fn orders() -> &'static Sender<Order> {
    static ORDERS: OnceLock<Sender<Order>> = OnceLock::new();
    ORDERS.get_or_init(|| {
        let (send, receive) = channel();
        thread::spawn(move || speaker(receive));
        send
    })
}

/// Speaks after anything already being said.
pub fn say(text: &str) {
    let _ = orders().send(Order::Say(text.to_string(), None));
}

/// Speaks, and returns once it has been heard or hushed.
pub fn say_and_wait(text: &str) {
    let (done, finished) = channel();
    if orders().send(Order::Say(text.to_string(), Some(done))).is_ok() {
        let _ = finished.recv_timeout(Duration::from_secs(40));
    }
}

/// Stops talking and forgets what was waiting to be said.
pub fn hush() {
    let _ = orders().send(Order::Hush);
}

/// Text as it should be read out: no code marks, and not at length.
pub fn spoken(text: &str) -> String {
    let plain: String = text.chars().filter(|c| !matches!(c, '`' | '*' | '"' | '#')).collect();
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if plain.chars().count() <= MOST_CHARS {
        return plain;
    }
    let cut: String = plain.chars().take(MOST_CHARS).collect();
    cut.rsplit_once(' ').map_or(cut.clone(), |(whole, _)| whole.to_string())
}

/// The words as a WAV file, in the named Windows voice or the system's own.
fn voiced(text: &str, name: &str) -> windows::core::Result<Vec<u8>> {
    let synth = SpeechSynthesizer::new()?;
    for voice in SpeechSynthesizer::AllVoices()? {
        if voice.DisplayName()?.to_string() == name {
            synth.SetVoice(&voice)?;
            break;
        }
    }
    let stream = synth.SynthesizeTextToStreamAsync(&HSTRING::from(text))?.join()?;
    let size = stream.Size()? as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.join()?;
    let mut wav = vec![0; size as usize];
    reader.ReadBytes(&mut wav)?;
    Ok(wav)
}

/// How long a WAV file plays.
fn length(wav: &[u8]) -> Duration {
    let rate = wav.get(28..32).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if rate == 0 {
        return Duration::ZERO;
    }
    Duration::from_secs_f64(wav.len().saturating_sub(44) as f64 / f64::from(rate))
}

fn silence() {
    // SAFETY: a null sound stops whatever is playing.
    let _ = unsafe { PlaySoundW(PCWSTR::null(), None, SND_NODEFAULT) };
}

fn speaker(orders: Receiver<Order>) {
    // SAFETY: once, on this thread, before any speech call.
    let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
    let mut waiting = VecDeque::new();
    let mut maker = Maker::default();
    loop {
        let order = match waiting.pop_front() {
            Some(order) => order,
            None => match orders.recv_timeout(UNLOAD_AFTER) {
                Ok(order) => order,
                Err(RecvTimeoutError::Timeout) => {
                    maker.piper = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };
        let Order::Say(text, done) = order else {
            waiting.clear();
            continue;
        };
        let words = spoken(&text);
        if let Some(wav) = (!words.is_empty()).then(|| maker.sound(&words)).flatten() {
            // SAFETY: `wav` is a whole WAV file that outlives the playing, which is stopped below.
            let playing = unsafe {
                PlaySoundW(PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT).as_bool()
            };
            let until = Instant::now() + if playing { length(&wav) } else { Duration::ZERO };
            loop {
                match orders.recv_timeout(until.saturating_duration_since(Instant::now())) {
                    Ok(Order::Hush) => {
                        // Dropping the others' senders lets whoever waits for them go on.
                        waiting.clear();
                        break;
                    }
                    Ok(more) => waiting.push_back(more),
                    Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
                }
            }
            silence();
        }
        if let Some(done) = done {
            let _ = done.send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_answers_are_cut_at_a_word_and_marks_are_not_read() {
        assert_eq!(spoken("Ran `press win`\n  \"ok\""), "Ran press win ok");
        let long = spoken(&"word ".repeat(100));
        assert!(long.len() <= MOST_CHARS && long.ends_with("word"));
    }

    #[test]
    #[ignore = "needs a Windows voice"]
    fn windows_makes_the_words_into_sound() {
        let wav = voiced("Done. Anything else?", "").unwrap();
        println!("{} bytes, {:?}", wav.len(), length(&wav));
        assert_eq!(&wav[..4], b"RIFF");
        assert!(length(&wav) > Duration::from_millis(500) && length(&wav) < Duration::from_secs(5));
    }

    #[test]
    fn a_voice_file_gets_a_readable_name() {
        assert_eq!(natural_label("en_US-amy-medium"), "Amy · natural (US)");
        assert_eq!(natural_label("en_GB-northern_english_male-medium"), "Northern english male · natural (GB)");
    }

    #[test]
    #[ignore = "needs Piper and a voice installed"]
    fn a_natural_voice_stays_loaded_between_sentences() {
        choose("");
        for v in voices() {
            println!("{} = {}", v.id, v.label);
        }
        let mut maker = Maker::default();
        for words in ["Yes?", "Opening calculator.", "I need your permission. Please click Allow or Deny.", "Yes?"] {
            let began = Instant::now();
            let wav = maker.sound(words).unwrap();
            println!("[{:.2?}] {:.1?} of sound: {words}", began.elapsed(), length(&wav));
            assert_eq!(&wav[..4], b"RIFF");
        }
        assert!(current().starts_with("piper:") && maker.piper.is_some());
    }

    #[test]
    #[ignore = "plays sound"]
    fn it_is_heard_and_can_be_hushed() {
        let began = Instant::now();
        say_and_wait("Spoken replies are on.");
        let whole = began.elapsed();
        let began = Instant::now();
        say("This sentence is cut off long before it has a chance to finish being read out.");
        thread::sleep(Duration::from_millis(600));
        hush();
        say_and_wait("");
        println!("whole {whole:?}, hushed {:?}", began.elapsed());
        assert!(whole > Duration::from_millis(900) && began.elapsed() < Duration::from_secs(3));
    }
}
