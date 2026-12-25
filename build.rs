//! Puts the Sundive icon inside the program, so Explorer, the taskbar and shortcuts show it.
//! The resource file is written here directly, which needs no resource compiler or extra crate.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=assets/sundive.ico");
    // Only Microsoft's linker takes a .res file as it is.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let ico = std::fs::read("assets/sundive.ico").expect("assets/sundive.ico");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("sundive.res");
    std::fs::write(&out, resources(&ico)).expect("write the icon resource");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// A .res file holding each picture of the .ico and the group that lists them.
fn resources(ico: &[u8]) -> Vec<u8> {
    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    let word = |at: usize| u16::from_le_bytes([ico[at], ico[at + 1]]);
    let long = |at: usize| u32::from_le_bytes([ico[at], ico[at + 1], ico[at + 2], ico[at + 3]]) as usize;

    // The empty entry that marks a 32-bit resource file.
    let mut res = Vec::new();
    entry(&mut res, 0, 0, &[]);
    let count = word(4);
    let mut group = Vec::from([0, 0, 1, 0]);
    group.extend(count.to_le_bytes());
    for i in 0..count {
        // Each directory entry is 16 bytes; the group's copy ends in an id instead of an offset.
        let at = 6 + usize::from(i) * 16;
        let (size, offset) = (long(at + 8), long(at + 12));
        entry(&mut res, RT_ICON, i + 1, &ico[offset..offset + size]);
        group.extend(&ico[at..at + 12]);
        group.extend((i + 1).to_le_bytes());
    }
    entry(&mut res, RT_GROUP_ICON, 1, &group);
    res
}

/// One resource: its header, with numbered type and name, then the data padded to four bytes.
fn entry(res: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(32u32.to_le_bytes());
    for value in [0xFFFF, kind, 0xFFFF, name] {
        res.extend(value.to_le_bytes());
    }
    res.extend(0u32.to_le_bytes()); // data version
    let (flags, language): (u16, u16) = if kind == 0 { (0, 0) } else { (0x1010, 0x0409) };
    res.extend(flags.to_le_bytes());
    res.extend(language.to_le_bytes());
    res.extend([0; 8]); // version, characteristics
    res.extend(data);
    res.resize(res.len().next_multiple_of(4), 0);
}
