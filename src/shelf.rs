//! The file shelf: the files the user has set aside. Only their paths are kept; this reads each
//! one's size and thumbnail on a thread of its own, so a slow drive never stalls the island.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::thread;

use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteDC, DeleteObject, CreateCompatibleDC,
    GetDIBits, GetObjectW, HBITMAP,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IBindCtx,
};
use windows::Win32::UI::Shell::{
    FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FileOpenDialog, IFileOpenDialog, IShellItemImageFactory,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH, SIIGBF_BIGGERSIZEOK, SIIGBF_RESIZETOFIT,
};
use windows::core::HSTRING;

use crate::picture::Thumb;

pub const MOST: usize = 24;
const THUMB_SIDE: i32 = 160;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub path: String,
    pub name: String,
    pub folder: bool,
    /// Moved or deleted since it was put here.
    pub missing: bool,
    pub size: u64,
    pub thumb: Option<Arc<Thumb>>,
}

impl Entry {
    /// "Folder", "PDF · 2.4 MB", or that it is gone.
    pub fn detail(&self) -> String {
        if self.missing {
            return "No longer there".to_string();
        }
        if self.folder {
            return "Folder".to_string();
        }
        let kind = Path::new(&self.path).extension().map_or_else(|| "File".to_string(), |e| e.to_string_lossy().to_uppercase());
        format!("{kind} · {}", size_label(self.size))
    }
}

pub fn size_label(bytes: u64) -> String {
    match bytes {
        1_073_741_824.. => format!("{:.1} GB", bytes as f64 / 1_073_741_824.0),
        1_048_576.. => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
        1024.. => format!("{} KB", bytes / 1024),
        _ => format!("{bytes} B"),
    }
}

/// Newest first.
pub type Shelf = Arc<Vec<Entry>>;

/// Adds `paths` to the front of `list`, once each, keeping the newest `MOST`.
pub fn add(list: &mut Vec<String>, paths: &[String]) {
    for path in paths.iter().rev().filter(|p| Path::new(p).is_absolute()) {
        list.retain(|p| !p.eq_ignore_ascii_case(path));
        list.insert(0, path.clone());
    }
    list.truncate(MOST);
}

fn read(path: &str, thumbs: &mut HashMap<String, Arc<Thumb>>) -> Entry {
    let at = Path::new(path);
    let name = at.file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned());
    let found = std::fs::metadata(at).ok();
    let thumb = found.as_ref().and_then(|_| {
        if let Some(thumb) = thumbs.get(path) {
            return Some(thumb.clone());
        }
        let thumb = Arc::new(thumbnail(path)?);
        thumbs.insert(path.to_string(), thumb.clone());
        Some(thumb)
    });
    Entry {
        path: path.to_string(),
        name,
        folder: found.as_ref().is_some_and(|m| m.is_dir()),
        missing: found.is_none(),
        size: found.map_or(0, |m| m.len()),
        thumb,
    }
}

/// The picture Explorer would show for a file: a preview where there is one, else its icon.
fn thumbnail(path: &str) -> Option<Thumb> {
    unsafe {
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>).ok()?;
        let side = SIZE { cx: THUMB_SIDE, cy: THUMB_SIDE };
        let bitmap = item.GetImage(side, SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK).ok()?;
        let thumb = pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        thumb
    }
}

unsafe fn pixels(bitmap: HBITMAP) -> Option<Thumb> {
    unsafe {
        let mut shape = BITMAP::default();
        let read = GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut shape).cast()));
        if read == 0 || shape.bmWidth <= 0 || shape.bmHeight <= 0 || shape.bmWidth > 2048 || shape.bmHeight > 2048 {
            return None;
        }
        let (width, height) = (shape.bmWidth, shape.bmHeight);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut out = vec![0u8; width as usize * height as usize * 4];
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(dc, bitmap, 0, height as u32, Some(out.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        if lines == 0 {
            return None;
        }
        opaque_if_clear(&mut out);
        Some(Thumb::new(width as u32, height as u32, out))
    }
}

/// A preview with no alpha channel reads as entirely clear; it is solid.
fn opaque_if_clear(pixels: &mut [u8]) {
    if pixels.chunks_exact(4).all(|p| p[3] == 0) {
        pixels.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    }
}

/// Send the shelf's paths here; the files they name come back through `on_change`.
pub fn spawn(on_change: impl Fn(Shelf) + Send + 'static) -> Sender<Vec<String>> {
    let (send, wanted) = channel::<Vec<String>>();
    thread::Builder::new()
        .name("dayglass-shelf".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            let mut thumbs = HashMap::new();
            while let Ok(mut paths) = wanted.recv() {
                // Only the latest list matters.
                while let Ok(newer) = wanted.try_recv() {
                    paths = newer;
                }
                thumbs.retain(|path, _| paths.contains(path));
                on_change(Arc::new(paths.iter().map(|p| read(p, &mut thumbs)).collect()));
            }
        })
        .ok();
    send
}

/// Shows Windows' own file picker and reports what was chosen.
pub fn choose(on_chosen: impl FnOnce(Vec<String>) + Send + 'static) {
    thread::Builder::new()
        .name("dayglass-choose".into())
        .spawn(move || {
            // Reported even when nothing was chosen, so another picker can be opened.
            on_chosen(unsafe { pick() }.unwrap_or_default());
        })
        .ok();
}

unsafe fn pick() -> windows::core::Result<Vec<String>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM)?;
        dialog.Show(None)?;
        let results = dialog.GetResults()?;
        let mut out = Vec::new();
        for i in 0..results.GetCount()?.min(MOST as u32) {
            let name = results.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            out.extend(name.to_string().ok());
            CoTaskMemFree(Some(name.0.cast_const().cast()));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_files_go_first_and_each_only_once() {
        let mut list = vec![r"C:\a.txt".to_string(), r"C:\b.txt".to_string()];
        add(&mut list, &[r"C:\c.txt".to_string(), r"c:\B.txt".to_string(), "relative.txt".to_string()]);
        assert_eq!(list, [r"C:\c.txt", r"c:\B.txt", r"C:\a.txt"]);
        let many: Vec<String> = (0..40).map(|i| format!(r"C:\f{i}")).collect();
        add(&mut list, &many);
        assert_eq!((list.len(), list[0].as_str()), (MOST, r"C:\f0"));
    }

    #[test]
    fn a_real_file_is_read_with_its_picture_and_a_missing_one_says_so() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let mut thumbs = HashMap::new();
        let here = read(concat!(env!("CARGO_MANIFEST_DIR"), r"\Cargo.toml"), &mut thumbs);
        assert_eq!((here.name.as_str(), here.missing, here.folder), ("Cargo.toml", false, false));
        let thumb = here.thumb.expect("an icon at least");
        assert_eq!(thumb.pixels.len(), (thumb.width * thumb.height * 4) as usize);
        assert!(thumb.pixels.chunks_exact(4).any(|p| p[3] > 0));
        let gone = read(r"C:\no\such\file.txt", &mut thumbs);
        assert_eq!((gone.missing, gone.thumb.is_none(), gone.detail().as_str()), (true, true, "No longer there"));
    }

    #[test]
    fn sizes_and_clear_previews_read_well() {
        assert_eq!(size_label(900), "900 B");
        assert_eq!(size_label(2_516_582), "2.4 MB");
        let mut pixels = [1, 2, 3, 0, 4, 5, 6, 0];
        opaque_if_clear(&mut pixels);
        assert_eq!(pixels, [1, 2, 3, 255, 4, 5, 6, 255]);
    }
}
