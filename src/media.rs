//! "Now playing" from the Windows media transport controls (Spotify, browsers, players).
//! Titles and artwork are held in memory only.

use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

#[derive(Debug, Clone, PartialEq)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Playing, or stopped so recently that the closed bar has not given it up: players drop out
    /// of playing for a moment between tracks.
    pub on_bar: bool,
    /// Where the track is, and how long it is; both 0 when the player does not say.
    pub position_secs: u32,
    pub duration_secs: u32,
    /// Encoded artwork (PNG or JPEG), and a hash that changes with it.
    pub art: Option<Arc<Vec<u8>>>,
    pub art_id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum MediaCmd {
    #[default]
    PlayPause,
    Next,
    Previous,
}

pub fn spawn(on_change: impl Fn(Option<MediaInfo>) + Send + 'static) -> Sender<MediaCmd> {
    let (tx, rx) = channel::<MediaCmd>();
    thread::Builder::new()
        .name("dayglass-media".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let Ok(manager) = Manager::RequestAsync().and_then(|op| op.join()) else {
                return;
            };
            let mut last: Option<MediaInfo> = None;
            // A new track often reports its artwork a moment after its title.
            let mut art_tries = 0u8;
            let mut heard: Option<Instant> = None;
            loop {
                match rx.recv_timeout(Duration::from_millis(900)) {
                    Ok(cmd) => {
                        if let Ok(session) = manager.GetCurrentSession() {
                            let op = match cmd {
                                MediaCmd::PlayPause => session.TryTogglePlayPauseAsync(),
                                MediaCmd::Next => session.TrySkipNextAsync(),
                                MediaCmd::Previous => session.TrySkipPreviousAsync(),
                            };
                            let _ = op.and_then(|op| op.join());
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                let mut now = manager
                    .GetCurrentSession()
                    .ok()
                    .and_then(|s| read(&s, last.as_ref(), &mut art_tries));
                if let Some(info) = &mut now {
                    if info.playing {
                        heard = Some(Instant::now());
                    }
                    info.on_bar = info.playing || heard.is_some_and(|at| at.elapsed() < LINGER);
                }
                if now != last {
                    on_change(now.clone());
                    last = now;
                }
            }
        })
        .ok();
    tx
}

/// How long the closed bar keeps a song after it stops.
const LINGER: Duration = Duration::from_secs(2);

fn read(session: &Session, last: Option<&MediaInfo>, art_tries: &mut u8) -> Option<MediaInfo> {
    let props = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let title = props.Title().ok()?.to_string();
    if title.trim().is_empty() {
        return None;
    }
    let artist = props.Artist().map(|a| a.to_string()).unwrap_or_default();
    let playing = session.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|s| s == Status::Playing);
    let same = last.filter(|l| l.title == title && l.artist == artist);
    if same.is_none() {
        *art_tries = 0;
    }
    let art = match same.and_then(|l| l.art.clone()) {
        Some(art) => Some(art),
        None if *art_tries < 5 => {
            *art_tries += 1;
            read_art(&props).map(Arc::new)
        }
        None => None,
    };
    let art_id = art.as_deref().map_or(0, |bytes| hash(bytes));
    let (position_secs, duration_secs) = timeline(session, playing).unwrap_or_default();
    Some(MediaInfo { title, artist, playing, on_bar: playing, position_secs, duration_secs, art, art_id })
}

fn timeline(session: &Session, playing: bool) -> Option<(u32, u32)> {
    let line = session.GetTimelineProperties().ok()?;
    let start = line.StartTime().ok()?.Duration;
    let length = line.EndTime().ok()?.Duration - start;
    let mut position = line.Position().ok()?.Duration - start;
    // Players report the position now and then; while playing, add the time since.
    if playing {
        const UNIX_EPOCH: i64 = 116_444_736_000_000_000;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
        let since = UNIX_EPOCH + (now.as_nanos() / 100) as i64 - line.LastUpdatedTime().ok()?.UniversalTime;
        if (0..600 * 10_000_000).contains(&since) {
            position += since;
        }
    }
    let secs = |ticks: i64| (ticks.max(0) / 10_000_000).min(u32::MAX as i64) as u32;
    Some((secs(position.min(length)), secs(length)))
}

fn read_art(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<Vec<u8>> {
    let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let size = u32::try_from(stream.Size().ok()?).ok()?;
    if size == 0 || size > 8 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.LoadAsync(size).ok()?.join().ok()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}

fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
}
