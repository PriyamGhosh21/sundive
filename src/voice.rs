//! Turning speech into the words of a task. The microphone is open only between the press
//! that starts it and the pause that ends it; the recording is written out on this PC by
//! whisper.cpp (MIT), run for that one recording and gone again. No audio is sent anywhere.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const RATE: u32 = 16_000;
/// Samples in one block: a tenth of a second.
const BLOCK: usize = RATE as usize / 10;
/// Quiet after words that ends the command, in blocks.
const PAUSE: usize = 14;
/// How long to wait for the first word, in blocks.
const PATIENCE: usize = 80;
const LONGEST: usize = 300;
/// A list is said with thought between the tasks, so it gets longer pauses and more time.
const LIST_PAUSE: usize = 28;
const LIST_LONGEST: usize = 600;
const SILENT: &str = "The microphone gives no sound. Pick your microphone in Windows Settings > System > Sound";
/// The quietest a voice is taken to be, as a 16-bit level.
const FAINTEST: f32 = 200.0;
const NO_WINDOW: u32 = 0x0800_0000;
pub(crate) const NOTHING_HEARD: &str = "Didn't catch anything. Try again, a little closer to the microphone";

#[derive(Debug)]
pub enum Heard {
    /// The greeting is over and the microphone is open.
    Open,
    /// How loud the last tenth of a second was, 0 to 100.
    Level(u8),
    /// Done listening; the words are being written down.
    Writing,
    /// What was said, or why there is nothing.
    Done(Result<String, String>),
}

/// A command being listened to. Dropping it throws the words away.
pub struct Listener {
    finish: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
}

impl Listener {
    /// The speaker is done: use what was heard.
    pub fn finish(&self) {
        self.finish.store(true, Ordering::Relaxed);
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Where whisper.cpp and its model are kept.
fn folder() -> PathBuf {
    crate::store::default_data_dir().join("speech")
}

fn parts() -> (PathBuf, PathBuf) {
    (folder().join("whisper-cli.exe"), folder().join("ggml-base.en.bin"))
}

/// Why voice can't be used, if it can't.
pub fn missing() -> Option<String> {
    let (program, model) = parts();
    (!program.is_file() || !model.is_file())
        .then(|| format!("Put whisper.cpp and ggml-base.en.bin in {}", folder().display()))
}

/// Listens on the default microphone and reports what was said, unless it is dropped first.
pub fn listen(greeting: Option<String>, list: bool, tell: impl Fn(Heard) + Send + 'static) -> Listener {
    let finish = Arc::new(AtomicBool::new(false));
    let cancel = Arc::new(AtomicBool::new(false));
    let (done, dropped) = (finish.clone(), cancel.clone());
    thread::spawn(move || {
        if let Some(words) = greeting {
            crate::speech::say_and_wait(&words);
            // Let the speakers fall silent, or the microphone hears the end of it.
            thread::sleep(Duration::from_millis(150));
        }
        if dropped.load(Ordering::Relaxed) {
            return;
        }
        tell(Heard::Open);
        let ends = if list { (LIST_PAUSE, LIST_LONGEST) } else { (PAUSE, LONGEST) };
        let said = record(&done, &dropped, ends, &|level| tell(Heard::Level(shown(level)))).and_then(|samples| {
            tell(Heard::Writing);
            write_down_as("voice", &samples, &dropped, 8)
        });
        if !dropped.load(Ordering::Relaxed) {
            tell(Heard::Done(said));
        }
    });
    Listener { finish, cancel }
}

#[derive(Debug, PartialEq)]
enum End {
    Said,
    Nothing,
}

/// Words that end a spoken conversation and are not a task. The last few are what the
/// transcriber tends to make of a cough or a distant voice.
pub fn is_goodbye(said: &str) -> bool {
    let plain: String = said.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
    matches!(
        plain.split_whitespace().collect::<Vec<_>>().join(" ").as_str(),
        "stop" | "stop listening" | "thats all" | "that is all" | "thats it" | "nothing" | "nothing else" | "no"
            | "no thanks" | "no thank you" | "im done" | "done" | "exit" | "cancel" | "never mind" | "nevermind"
            | "goodbye" | "bye" | "thank you" | "thanks" | "you"
    )
}

/// Whether the command is over, from the loudness of each block so far.
fn over(levels: &[f32], (pause, longest): (usize, usize)) -> Option<End> {
    // The room's own noise: a low level, but not the odd empty block a microphone starts with.
    let mut sorted = levels.to_vec();
    sorted.sort_by(f32::total_cmp);
    let room = sorted.get(levels.len() / 10).copied().unwrap_or_default();
    let limit = (room * 3.0).max(FAINTEST);
    // Two loud blocks running: a voice, not the click of the key that started this.
    let last = (1..levels.len()).rev().find(|&i| levels[i] > limit && levels[i - 1] > limit);
    match last {
        Some(i) if levels.len() - 1 - i >= pause => Some(End::Said),
        Some(_) if levels.len() >= longest => Some(End::Said),
        None if levels.len() >= PATIENCE => Some(End::Nothing),
        _ => None,
    }
}

/// A loudness as drawn: nothing for a quiet room, full for a raised voice.
fn shown(level: f32) -> u8 {
    (((level - 100.0).max(0.0) / 2400.0).sqrt().min(1.0) * 100.0) as u8
}

pub(crate) fn level(block: &[i16]) -> f32 {
    let sum: f64 = block.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum / block.len().max(1) as f64).sqrt() as f32
}

#[cfg(windows)]
fn record(finish: &AtomicBool, cancel: &AtomicBool, ends: (usize, usize), loudness: &dyn Fn(f32)) -> Result<Vec<i16>, String> {
    use windows::Win32::Media::Audio::{
        CALLBACK_NULL, HWAVEIN, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE, waveInAddBuffer,
        waveInClose, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart, waveInUnprepareHeader,
    };
    const BUFFERS: usize = 4;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let closed = |code: u32| {
        format!("Couldn't open the microphone. Check it and Windows' microphone access (error {code})")
    };
    let size = size_of::<WAVEHDR>() as u32;
    let mut device = HWAVEIN::default();
    // SAFETY: the format outlives the call.
    let code = unsafe { waveInOpen(Some(&mut device), WAVE_MAPPER, &format, None, None, CALLBACK_NULL) };
    if code != 0 {
        return Err(closed(code));
    }
    let mut blocks = vec![[0i16; BLOCK]; BUFFERS];
    let mut headers: Vec<WAVEHDR> = blocks
        .iter_mut()
        .map(|b| WAVEHDR {
            lpData: windows::core::PSTR(b.as_mut_ptr().cast()),
            dwBufferLength: (BLOCK * 2) as u32,
            ..Default::default()
        })
        .collect();
    let (mut samples, mut levels) = (Vec::new(), Vec::new());
    // SAFETY: the headers and their blocks stay where they are until the device, reset and
    // closed below, has let go of them; a block is read only once the driver marks it done.
    let end = unsafe {
        let mut ready = 0;
        for header in &mut headers {
            ready |= waveInPrepareHeader(device, header, size);
            ready |= waveInAddBuffer(device, header, size);
        }
        ready |= waveInStart(device);
        let mut next = 0;
        let mut last = Instant::now();
        let end = loop {
            if ready != 0 {
                break Err(closed(ready));
            }
            if cancel.load(Ordering::Relaxed) {
                break Err("Stopped".to_string());
            }
            let header: *mut WAVEHDR = &mut headers[next];
            if std::ptr::read_volatile(&raw const (*header).dwFlags) & WHDR_DONE != 0 {
                let got = ((*header).dwBytesRecorded as usize / 2).min(BLOCK);
                let block = std::slice::from_raw_parts((*header).lpData.0.cast::<i16>(), got);
                samples.extend_from_slice(block);
                levels.push(level(block));
                loudness(levels[levels.len() - 1]);
                ready |= waveInAddBuffer(device, header, size);
                next = (next + 1) % BUFFERS;
                last = Instant::now();
                match over(&levels, ends) {
                    Some(End::Said) => break Ok(()),
                    Some(End::Nothing) if samples.iter().all(|s| s.unsigned_abs() < 3) => break Err(SILENT.to_string()),
                    Some(End::Nothing) => break Err(NOTHING_HEARD.to_string()),
                    None => {}
                }
                continue;
            }
            // The key or button again means the speaker is done.
            if finish.load(Ordering::Relaxed) {
                break Ok(());
            }
            if last.elapsed() > Duration::from_secs(3) {
                break Err("The microphone stopped sending sound".to_string());
            }
            thread::sleep(Duration::from_millis(20));
        };
        let _ = waveInReset(device);
        for header in &mut headers {
            let _ = waveInUnprepareHeader(device, header, size);
        }
        let _ = waveInClose(device);
        end
    };
    end.map(|()| samples)
}

#[cfg(not(windows))]
fn record(_finish: &AtomicBool, _cancel: &AtomicBool, _ends: (usize, usize), _loudness: &dyn Fn(f32)) -> Result<Vec<i16>, String> {
    Err("Voice is only on Windows".to_string())
}

/// A WAV file of 16-bit mono sound.
fn wav(samples: &[i16]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(data as usize + 44);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    // Chunk size, PCM and one channel, rate, bytes a second, block size and bits.
    for part in [16u32, 1 | 1 << 16, RATE, RATE * 2, 2 | 16 << 16] {
        out.extend_from_slice(&part.to_le_bytes());
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    out.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    out
}

/// The words out of what the program printed, without its notes on noises and silence.
fn tidy(printed: &str) -> String {
    let mut text = String::new();
    let mut inside = 0usize;
    for c in printed.chars() {
        match c {
            '[' | '(' => inside += 1,
            ']' | ')' => inside = inside.saturating_sub(1),
            _ if inside == 0 => text.push(c),
            _ => {}
        }
    }
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().any(char::is_alphanumeric) { words } else { String::new() }
}

fn transcribe(file: &Path, cancel: &AtomicBool, most: usize) -> Result<String, String> {
    let (program, model) = parts();
    let threads = thread::available_parallelism().map_or(4, |n| n.get().min(most));
    let mut command = Command::new(program);
    command.arg("-m").arg(model).arg("-f").arg(file);
    command.args(["-l", "en", "-nt", "-np", "-t", &threads.to_string()]);
    command.current_dir(folder()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, NO_WINDOW);
    let mut child = command.spawn().map_err(|e| format!("Couldn't start whisper.cpp: {e}"))?;
    let mut out = child.stdout.take().expect("stdout is piped");
    let reader = thread::spawn(move || {
        let mut printed = Vec::new();
        let _ = out.by_ref().take(64 << 10).read_to_end(&mut printed);
        printed
    });
    let began = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if !cancel.load(Ordering::Relaxed) && began.elapsed() < Duration::from_secs(60) => {
                thread::sleep(Duration::from_millis(50));
            }
            _ => break None,
        }
    };
    let Some(status) = status else {
        crate::assistant::end(&mut child);
        return Err("Writing down the words took too long".to_string());
    };
    if !status.success() {
        return Err("whisper.cpp could not read the recording".to_string());
    }
    let words = tidy(&String::from_utf8_lossy(&reader.join().unwrap_or_default()));
    if words.is_empty() { Err(NOTHING_HEARD.to_string()) } else { Ok(words) }
}

/// Writes down one recording. `name` keeps a command and a meeting out of each other's file.
pub(crate) fn write_down_as(name: &str, samples: &[i16], cancel: &AtomicBool, threads: usize) -> Result<String, String> {
    let file = std::env::temp_dir().join(format!("dayglass-{name}-{}.wav", std::process::id()));
    std::fs::write(&file, wav(samples)).map_err(|e| format!("Couldn't keep the recording: {e}"))?;
    let words = transcribe(&file, cancel, threads);
    // The recording does not outlive the writing down.
    let _ = std::fs::remove_file(&file);
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pause_after_words_ends_the_command() {
        let mut levels = vec![40.0; 5];
        levels.extend(vec![1500.0; 10]);
        levels.extend(vec![40.0; PAUSE - 1]);
        assert_eq!(over(&levels, (PAUSE, LONGEST)), None);
        levels.push(40.0);
        assert_eq!(over(&levels, (PAUSE, LONGEST)), Some(End::Said));
    }

    #[test]
    fn talking_from_the_first_moment_still_counts() {
        let mut levels = vec![1500.0; 12];
        levels.extend(vec![60.0; PAUSE]);
        assert_eq!(over(&levels, (PAUSE, LONGEST)), Some(End::Said));
    }

    #[test]
    fn a_quiet_room_and_one_click_are_nothing() {
        let mut levels = vec![50.0; PATIENCE - 1];
        levels[2] = 4000.0;
        assert_eq!(over(&levels, (PAUSE, LONGEST)), None);
        levels.push(50.0);
        assert_eq!(over(&levels, (PAUSE, LONGEST)), Some(End::Nothing));
    }

    #[test]
    fn the_wave_is_flat_in_a_quiet_room_and_full_for_a_loud_voice() {
        assert_eq!(shown(80.0), 0);
        assert!((40..70).contains(&shown(800.0)));
        assert_eq!(shown(9000.0), 100);
    }

    #[test]
    fn a_goodbye_is_not_a_task() {
        for said in ["Stop.", "That's all!", " No, thanks. ", "Thank you."] {
            assert!(is_goodbye(said), "{said}");
        }
        for said in ["Stop the music", "Open Notepad", "No, open the other one"] {
            assert!(!is_goodbye(said), "{said}");
        }
    }

    #[test]
    fn notes_on_noises_are_not_words() {
        assert_eq!(tidy("\n Open Calculator.\n"), "Open Calculator.");
        assert_eq!(tidy(" [BLANK_AUDIO]\n"), "");
        assert_eq!(tidy("(keyboard clicking) Turn up the volume. [Music]"), "Turn up the volume.");
        assert_eq!(tidy(" . "), "");
    }

    #[test]
    fn the_recording_is_a_wav_file() {
        let file = wav(&[1, -1]);
        assert_eq!(file.len(), 48);
        assert_eq!(&file[..4], b"RIFF");
        assert_eq!(&file[24..28], &16_000u32.to_le_bytes());
    }

    /// `VOICE_WAVS` is a list of WAV files of spoken commands, separated by semicolons.
    #[test]
    #[ignore = "needs recordings and whisper.cpp"]
    fn recordings_are_understood() {
        let files = std::env::var("VOICE_WAVS").expect("set VOICE_WAVS");
        for file in files.split(';') {
            let said = transcribe(Path::new(file), &AtomicBool::new(false), 8);
            println!("heard: {said:?}");
            assert!(said.is_ok());
        }
    }

    /// Opens the real microphone for up to thirty seconds and keeps nothing.
    #[test]
    #[ignore = "opens the microphone"]
    fn the_microphone_opens_and_is_timed() {
        let no = AtomicBool::new(false);
        let began = Instant::now();
        let heard = record(&no, &no, (PAUSE, LONGEST), &|_| {}).map(|samples| samples.len());
        eprintln!("after {:?}: {heard:?}", began.elapsed());
        assert!(heard.is_ok() || heard == Err(NOTHING_HEARD.to_string()));
    }
}
