//! Small animated pixel pictures for the closed bar. A frame is rows of letters, each letter a colour.

use std::time::Duration;

use super::scene::{Color, Painter, Rect};

pub struct Art {
    pub key: &'static str,
    frames: &'static [&'static [&'static str]],
    /// The loop: which frame, how many cells it is moved across and down, and for how many beats.
    beats: &'static [(usize, i8, i8, u8)],
}

impl Art {
    /// The frame and its offset, `time` seconds into the loop.
    fn at(&self, time: f32) -> (usize, i8, i8) {
        let length: u32 = self.beats.iter().map(|b| u32::from(b.3)).sum();
        let mut left = (time.max(0.0) / BEAT.as_secs_f32()) as u32 % length.max(1);
        for &(frame, across, down, beats) in self.beats {
            if left < u32::from(beats) {
                return (frame, across, down);
            }
            left -= u32::from(beats);
        }
        (0, 0, 0)
    }
}

/// How long one beat of an animation lasts, and so how often a moving picture is redrawn.
pub const BEAT: Duration = Duration::from_millis(150);

/// The side of the square a picture is drawn in.
const SIDE: usize = 11;
const CELL: f32 = 2.0;

pub const ART: [Art; 5] = [
    Art {
        key: "crab",
        frames: &[
            // Claws open, legs out.
            &[
                "c.c.....c.c",
                "ccc.....ccc",
                ".c.ww.ww.c.",
                ".c.wk.kw.c.",
                ".ccccccccc.",
                "..ccccccc..",
                "..ccdddcc..",
                "..ccccccc..",
                ".c.c...c.c.",
                "c..c...c..c",
            ],
            // Legs in: with the one above, a scuttle.
            &[
                "c.c.....c.c",
                "ccc.....ccc",
                ".c.ww.ww.c.",
                ".c.wk.kw.c.",
                ".ccccccccc.",
                "..ccccccc..",
                "..ccdddcc..",
                "..ccccccc..",
                "..c.c.c.c..",
                "..c.c.c.c..",
            ],
            // Claws snapped shut.
            &[
                ".c.......c.",
                "ccc.....ccc",
                ".c.ww.ww.c.",
                ".c.wk.kw.c.",
                ".ccccccccc.",
                "..ccccccc..",
                "..ccdddcc..",
                "..ccccccc..",
                ".c.c...c.c.",
                "c..c...c..c",
            ],
            // Eyes shut.
            &[
                "c.c.....c.c",
                "ccc.....ccc",
                ".c.......c.",
                ".c.cc.cc.c.",
                ".ccccccccc.",
                "..ccccccc..",
                "..ccdddcc..",
                "..ccccccc..",
                ".c.c...c.c.",
                "c..c...c..c",
            ],
        ],
        beats: &[
            (0, 0, 0, 1), (1, 0, 0, 1), (0, -1, 0, 1), (1, -1, 0, 1), (0, -1, 0, 1), (1, 0, 0, 1),
            (0, 0, 0, 1), (1, 0, 0, 1), (0, 1, 0, 1), (1, 1, 0, 1), (0, 1, 0, 1), (1, 0, 0, 1),
            (0, 0, 0, 4), (2, 0, 0, 1), (0, 0, 0, 1), (2, 0, 0, 1), (0, 0, 0, 6), (3, 0, 0, 1),
            (0, 0, 0, 6),
        ],
    },
    Art {
        key: "cat",
        frames: &[
            &[
                "..o.....o..",
                ".opo...opo.",
                ".ooooooooo.",
                "ooooooooooo",
                "ookoooookoo",
                "ookoooookoo",
                "oooopppoooo",
                "ooooooooooo",
                ".ooooooooo.",
                "..ooooooo..",
            ],
            // Eyes shut.
            &[
                "..o.....o..",
                ".opo...opo.",
                ".ooooooooo.",
                "ooooooooooo",
                "ooooooooooo",
                "okkkooookkk",
                "oooopppoooo",
                "ooooooooooo",
                ".ooooooooo.",
                "..ooooooo..",
            ],
            // Looking left.
            &[
                "..o.....o..",
                ".opo...opo.",
                ".ooooooooo.",
                "ooooooooooo",
                "okoooookooo",
                "okoooookooo",
                "oooopppoooo",
                "ooooooooooo",
                ".ooooooooo.",
                "..ooooooo..",
            ],
            // Looking right.
            &[
                "..o.....o..",
                ".opo...opo.",
                ".ooooooooo.",
                "ooooooooooo",
                "oookoooooko",
                "oookoooooko",
                "oooopppoooo",
                "ooooooooooo",
                ".ooooooooo.",
                "..ooooooo..",
            ],
            // An ear twitches.
            &[
                "........o..",
                ".opo...opo.",
                ".ooooooooo.",
                "ooooooooooo",
                "ookoooookoo",
                "ookoooookoo",
                "oooopppoooo",
                "ooooooooooo",
                ".ooooooooo.",
                "..ooooooo..",
            ],
        ],
        beats: &[
            (0, 0, 0, 14), (1, 0, 0, 1), (0, 0, 0, 10), (2, 0, 0, 6), (3, 0, 0, 6), (0, 0, 0, 8),
            (4, 0, 0, 1), (0, 0, 0, 1), (4, 0, 0, 1), (0, 0, 0, 6), (1, 0, 0, 1),
        ],
    },
    Art {
        key: "sun",
        frames: &[
            &[
                ".....y.....",
                ".y...y...y.",
                "..y.....y..",
                "....yyy....",
                "...yyyyy...",
                "yy.yyyyy.yy",
                "...yyyyy...",
                "....yyy....",
                "..y.....y..",
                ".y...y...y.",
                ".....y.....",
            ],
            // Rays drawn in.
            &[
                "...........",
                "...y...y...",
                "...........",
                ".y..yyy..y.",
                "...yyyyy...",
                "...yyyyy...",
                "...yyyyy...",
                ".y..yyy..y.",
                "...........",
                "...y...y...",
                "...........",
            ],
            // Upright rays long, the others short.
            &[
                ".....y.....",
                ".....y.....",
                "..y.....y..",
                "....yyy....",
                "...yyyyy...",
                "yy.yyyyy.yy",
                "...yyyyy...",
                "....yyy....",
                "..y.....y..",
                ".....y.....",
                ".....y.....",
            ],
        ],
        beats: &[
            (0, 0, 0, 4), (2, 0, 0, 2), (1, 0, 0, 4), (2, 0, 0, 2),
        ],
    },
    Art {
        key: "rocket",
        frames: &[
            &[
                ".....w.....",
                "....www....",
                "...wwwww...",
                "...wbbbw...",
                "...wbbbw...",
                "...wwwww...",
                "..rwwwwwr..",
                ".rrwwwwwrr.",
                ".r..ooo..r.",
                ".....y.....",
                "...........",
            ],
            // A longer flame.
            &[
                ".....w.....",
                "....www....",
                "...wwwww...",
                "...wbbbw...",
                "...wbbbw...",
                "...wwwww...",
                "..rwwwwwr..",
                ".rrwwwwwrr.",
                ".r.ooooo.r.",
                "....oyo....",
                ".....y.....",
            ],
            // A flicker.
            &[
                ".....w.....",
                "....www....",
                "...wwwww...",
                "...wbbbw...",
                "...wbbbw...",
                "...wwwww...",
                "..rwwwwwr..",
                ".rrwwwwwrr.",
                ".r..oyo..r.",
                "....ooo....",
                ".....o.....",
            ],
        ],
        beats: &[
            (0, 0, 0, 1), (1, 0, 0, 1), (2, 0, 0, 1), (1, 0, 0, 1), (0, 0, -1, 1), (2, 0, -1, 1),
            (1, 0, -1, 1), (2, 0, -1, 1),
        ],
    },
    Art {
        key: "heart",
        frames: &[
            &[
                "..rr...rr..",
                ".rrrr.rrrr.",
                "rrwrrrrrrrr",
                "rwrrrrrrrrr",
                "rrrrrrrrrrr",
                ".rrrrrrrrr.",
                "..rrrrrrr..",
                "...rrrrr...",
                "....rrr....",
                ".....r.....",
            ],
            // Between beats.
            &[
                "...........",
                "..rr...rr..",
                ".rwrr.rrrr.",
                ".rrrrrrrrr.",
                ".rrrrrrrrr.",
                "..rrrrrrr..",
                "...rrrrr...",
                "....rrr....",
                ".....r.....",
                "...........",
            ],
        ],
        beats: &[
            (0, 0, 0, 2), (1, 0, 0, 1), (0, 0, 0, 2), (1, 0, 0, 6),
        ],
    },
];

pub fn from_key(key: &str) -> Option<&'static Art> {
    ART.iter().find(|art| art.key == key)
}

fn color(letter: u8) -> Option<Color> {
    Some(Color::hex(match letter {
        b'o' => 0xf2a65a,
        b'k' => 0x2a1a0e,
        b'p' => 0xff8fa3,
        b'y' => 0xffd23f,
        b'w' => 0xf2f2f7,
        b'b' => 0x5ac8fa,
        b'r' => 0xff5f57,
        b'c' => 0xe8835f,
        b'd' => 0x8f4231,
        _ => return None,
    }))
}

/// Draws `art` in the square at `x`, `y`, as it looks `time` seconds in. Zero is its resting pose.
pub(super) fn draw(p: &mut Painter, art: &Art, x: f32, y: f32, time: f32) {
    let (frame, across, down) = art.at(time);
    let rows = art.frames[frame];
    let x = x + f32::from(across) * CELL;
    let top = y + (SIDE - rows.len()) as f32 * CELL / 2.0 + f32::from(down) * CELL;
    for (row, line) in rows.iter().enumerate() {
        let line = line.as_bytes();
        let mut from = 0;
        while from < line.len() {
            // A run of one colour is one rectangle, a hair large so no seam shows between them.
            let to = from + line[from..].iter().take_while(|&&c| c == line[from]).count();
            if let Some(color) = color(line[from]) {
                let at = Rect::new(x + from as f32 * CELL, top + row as f32 * CELL, (to - from) as f32 * CELL + 0.25, CELL + 0.25);
                p.fill(at, 0.0, color);
            }
            from = to;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_fits_its_square_and_has_a_colour_for_each_letter() {
        for art in &ART {
            assert!(art.beats.iter().all(|b| b.0 < art.frames.len() && b.3 > 0), "{}", art.key);
            assert_eq!(art.at(0.0), (0, 0, 0), "{}", art.key);
            for &rows in art.frames {
                assert!(rows.len() <= SIDE, "{}", art.key);
                for line in rows {
                    assert_eq!(line.len(), SIDE, "{} {line}", art.key);
                    assert!(line.bytes().all(|c| c == b'.' || color(c).is_some()), "{} {line}", art.key);
                }
            }
        }
    }

    #[test]
    fn every_picture_moves_and_comes_round_again() {
        for art in &ART {
            let length: u32 = art.beats.iter().map(|b| u32::from(b.3)).sum();
            let beat = BEAT.as_secs_f32();
            let poses: Vec<_> = (0..length).map(|i| art.at((i as f32 + 0.5) * beat)).collect();
            assert!(poses.iter().any(|&pose| pose != poses[0]), "{}", art.key);
            assert_eq!(art.at((length as f32 + 0.5) * beat), poses[0], "{}", art.key);
        }
    }
}
