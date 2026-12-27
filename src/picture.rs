//! Small pictures the island draws, and the little image work behind them.

use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, GUID_WICPixelFormat32bppPBGRA,
    IWICBitmapFrameEncode, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache,
    WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, STATFLAG_NONAME, STATSTG,
    STREAM_SEEK_SET,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{GUID, Interface, Result};

/// Premultiplied BGRA pixels, top row first.
pub struct Thumb {
    /// Tells one picture from another, so each is uploaded to the drawing surface once.
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Thumb {
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self { id: NEXT.fetch_add(1, Ordering::Relaxed), width, height, pixels }
    }
}

impl PartialEq for Thumb {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl std::fmt::Debug for Thumb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Thumb {} ({}×{})", self.id, self.width, self.height)
    }
}

/// Decoding, scaling and encoding through Windows. One per thread that needs it.
pub struct Imaging(IWICImagingFactory);

impl Imaging {
    pub fn new() -> Option<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok().map(Self)
        }
    }

    /// Runs `use_it` on the first frame of an image held in memory.
    fn with<T>(&self, bytes: &[u8], use_it: impl FnOnce(IWICBitmapSource) -> Result<T>) -> Option<T> {
        unsafe {
            let stream = self.0.CreateStream().ok()?;
            stream.InitializeFromMemory(bytes).ok()?;
            let decoder =
                self.0.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            use_it(frame.cast().ok()?).ok()
        }
    }

    fn pixels(&self, source: &IWICBitmapSource, format: &GUID) -> Result<(u32, u32, Vec<u8>)> {
        unsafe {
            let converter = self.0.CreateFormatConverter()?;
            converter.Initialize(source, format, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            let (mut width, mut height) = (0, 0);
            converter.GetSize(&mut width, &mut height)?;
            let mut out = vec![0; width as usize * height as usize * 4];
            converter.CopyPixels(std::ptr::null(), width * 4, &mut out)?;
            Ok((width, height, out))
        }
    }

    /// The picture's full size, and a copy of it no larger than `most` on either side.
    pub fn thumbnail(&self, bytes: &[u8], most: u32) -> Option<(u32, u32, Thumb)> {
        self.with(bytes, |source| unsafe {
            let (mut width, mut height) = (0, 0);
            source.GetSize(&mut width, &mut height)?;
            let shrink = (f64::from(most) / f64::from(width.max(height).max(1))).min(1.0);
            let small = |side: u32| ((f64::from(side) * shrink).round() as u32).max(1);
            let scaler = self.0.CreateBitmapScaler()?;
            scaler.Initialize(&source, small(width), small(height), WICBitmapInterpolationModeFant)?;
            let (w, h, pixels) = self.pixels(&scaler.cast()?, &GUID_WICPixelFormat32bppPBGRA)?;
            Ok((width, height, Thumb::new(w, h, pixels)))
        })
    }

    /// Full-size pixels with straight alpha, as the clipboard wants them.
    pub fn straight(&self, bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
        self.with(bytes, |source| self.pixels(&source, &GUID_WICPixelFormat32bppBGRA))
    }

    pub fn png(&self, bytes: &[u8]) -> Option<Vec<u8>> {
        self.with(bytes, |source| unsafe {
            let stream = SHCreateMemStream(None).ok_or_else(windows::core::Error::empty)?;
            let encoder = self.0.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame: Option<IWICBitmapFrameEncode> = None;
            encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.ok_or_else(windows::core::Error::empty)?;
            frame.Initialize(None)?;
            frame.WriteSource(&source, std::ptr::null())?;
            frame.Commit()?;
            encoder.Commit()?;
            let mut stat = STATSTG::default();
            stream.Stat(&mut stat, STATFLAG_NONAME)?;
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            let mut out = vec![0u8; stat.cbSize as usize];
            let mut read = 0;
            stream.Read(out.as_mut_ptr().cast(), out.len() as u32, Some(&mut read)).ok()?;
            out.truncate(read as usize);
            Ok(out)
        })
    }
}
