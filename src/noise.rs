//! Synthesised ambient noise (brown, pink, rain) played through waveOut. No audio files.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

use windows::Win32::Media::Audio::{
    CALLBACK_NULL, HWAVEOUT, WAVE_FORMAT_PCM, WAVEFORMATEX, WAVEHDR, WHDR_DONE, waveOutClose, waveOutOpen,
    waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite,
};
use windows::core::PSTR;

use crate::model::NoiseKind;

#[derive(Default)]
pub struct Noise {
    current: Option<(NoiseKind, Arc<AtomicBool>, Arc<AtomicU32>)>,
}

impl Noise {
    /// Starts, retunes or stops playback. The thread exists only while something plays.
    pub fn set(&mut self, kind: NoiseKind, volume: f32) {
        let volume = volume.clamp(0.0, 1.0).to_bits();
        if let Some((playing, stop, level)) = &self.current {
            if *playing == kind {
                level.store(volume, Ordering::Relaxed);
                return;
            }
            stop.store(true, Ordering::Relaxed);
            self.current = None;
        }
        if kind == NoiseKind::Off {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let level = Arc::new(AtomicU32::new(volume));
        let (s, l) = (stop.clone(), level.clone());
        if thread::Builder::new().name("dayglass-noise".into()).spawn(move || play(kind, &s, &l)).is_ok() {
            self.current = Some((kind, stop, level));
        }
    }
}

struct Generator {
    seed: u32,
    brown: f32,
    pink: [f32; 3],
    rain: f32,
}

impl Generator {
    fn white(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    fn next(&mut self, kind: NoiseKind) -> f32 {
        let w = self.white();
        match kind {
            NoiseKind::Brown => {
                self.brown = (self.brown + 0.02 * w) / 1.02;
                self.brown * 3.0
            }
            NoiseKind::Pink => {
                let [a, b, c] = &mut self.pink;
                *a = 0.997 * *a + w * 0.029;
                *b = 0.985 * *b + w * 0.032;
                *c = 0.950 * *c + w * 0.048;
                (*a + *b + *c + w * 0.08) * 1.4
            }
            _ => {
                // One-pole low-pass at about 1.1 kHz gives a soft rain texture.
                self.rain += 0.145 * (w * 0.5 - self.rain);
                self.rain * 2.0
            }
        }
    }
}

const SAMPLES: usize = 4410;

fn play(kind: NoiseKind, stop: &AtomicBool, level: &AtomicU32) {
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: 44100,
        nAvgBytesPerSec: 88200,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut device = HWAVEOUT::default();
    let opened = unsafe { waveOutOpen(Some(&mut device), u32::MAX, &format, None, None, CALLBACK_NULL) };
    if opened != 0 {
        return;
    }
    let mut generator = Generator { seed: 0x9e3779b9, brown: 0.0, pink: [0.0; 3], rain: 0.0 };
    let fill = |buffer: &mut [i16], generator: &mut Generator| {
        let gain = f32::from_bits(level.load(Ordering::Relaxed)) * 0.35;
        for sample in buffer {
            *sample = (generator.next(kind) * gain).clamp(-1.0, 1.0).mul_add(32767.0, 0.0) as i16;
        }
    };

    let mut buffers: Vec<Vec<i16>> = (0..4).map(|_| vec![0i16; SAMPLES]).collect();
    let header_size = size_of::<WAVEHDR>() as u32;
    let mut headers: Vec<WAVEHDR> = buffers
        .iter_mut()
        .map(|b| WAVEHDR {
            lpData: PSTR(b.as_mut_ptr().cast()),
            dwBufferLength: (SAMPLES * 2) as u32,
            ..Default::default()
        })
        .collect();
    for (header, buffer) in headers.iter_mut().zip(&mut buffers) {
        fill(buffer, &mut generator);
        unsafe {
            waveOutPrepareHeader(device, header, header_size);
            waveOutWrite(device, header, header_size);
        }
    }
    while !stop.load(Ordering::Relaxed) {
        for (header, buffer) in headers.iter_mut().zip(&mut buffers) {
            let flags = unsafe { std::ptr::addr_of!(header.dwFlags).read_volatile() };
            if flags & WHDR_DONE != 0 {
                fill(buffer, &mut generator);
                unsafe {
                    waveOutWrite(device, header, header_size);
                }
            }
        }
        thread::sleep(Duration::from_millis(30));
    }
    unsafe {
        waveOutReset(device);
        for header in &mut headers {
            waveOutUnprepareHeader(device, header, header_size);
        }
        waveOutClose(device);
    }
}
