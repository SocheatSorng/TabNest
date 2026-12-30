//! `TabNest`'s icon: two folders in a nest. `tools/icon` makes the file from the picture, and the program, the
//! installer and the taskbar all use that file.

const FILE: &[u8] = include_bytes!("../../../installer/tabnest.ico");

/// One picture as Windows stores it in icon files and programs.
pub struct Image {
    /// How a list of pictures describes this one. Only the number after it differs between a file and a
    /// program.
    pub entry: [u8; 12],
    pub bytes: &'static [u8],
}

/// What a list of these pictures starts with.
#[must_use]
pub fn list_start() -> &'static [u8] {
    FILE.get(..6).unwrap_or_default()
}

#[must_use]
pub fn images() -> Vec<Image> {
    let count = list_start().get(4).copied().map_or(0, usize::from);
    let entries = FILE.get(6..).unwrap_or_default().as_chunks::<16>().0;
    let image = |entry: &[u8; 16]| {
        let number = |bytes: &[u8; 4]| usize::try_from(u32::from_le_bytes(*bytes)).ok();
        let (about, start) = entry.split_last_chunk::<4>()?;
        let (start, length) = (number(start)?, number(about.last_chunk::<4>()?)?);
        let bytes = FILE.get(start..start + length)?;
        Some(Image {
            entry: about.try_into().ok()?,
            bytes,
        })
    };
    entries.iter().take(count).filter_map(image).collect()
}

/// A picture's width, and its rows of `0xAARRGGBB` from the top.
fn unpack(image: &Image) -> Option<(usize, Vec<u32>)> {
    let [width, ..] = image.entry;
    let width = usize::from(width);
    // The largest one has a 0 here and is packed. Nothing on the taskbar needs it.
    let rows = image.bytes.get(40..40 + width * width * 4)?;
    let rows = rows.chunks_exact((width * 4).max(1)).rev();
    let pixels = rows.flat_map(|row| row.as_chunks::<4>().0);
    let pixels: Vec<u32> = pixels.map(|pixel| u32::from_le_bytes(*pixel)).collect();
    (width > 0).then_some((width, pixels))
}

/// The icon as rows of `0xAARRGGBB`, from the top. While paused it is grey, with two bars.
#[must_use]
pub fn pixels(size: u32, paused: bool) -> Vec<u32> {
    let wanted = usize::try_from(size).unwrap_or(0);
    let known: Vec<_> = images().iter().filter_map(unpack).collect();
    let nearest = known.iter().find(|(width, _)| *width >= wanted);
    let Some((width, picture)) = nearest.or(known.last()) else {
        return vec![0; wanted * wanted];
    };
    let mut picture = resize(picture, *width, wanted);
    if paused {
        for (n, pixel) in (0..).zip(&mut picture) {
            *pixel = pause(*pixel, (n % size, n / size), size);
        }
    }
    picture
}

/// Each new pixel is the average of what it covers.
fn resize(picture: &[u32], width: usize, size: usize) -> Vec<u32> {
    // How much of the new pixel `new` lies on the old pixel `old`, in one direction.
    let overlap = |old: usize, new: usize| {
        let end = ((old + 1) * size).min((new + 1) * width);
        end.saturating_sub((old * size).max(new * width))
    };
    let covered = |new: usize| new * width / size..=((new + 1) * width - 1) / size;
    let average = |n: usize| {
        let (x, y) = (n % size, n / size);
        let mut solid = 0;
        let mut colours = [0; 3];
        for old_y in covered(y) {
            for old_x in covered(x) {
                let pixel = picture.get(old_y * width + old_x).copied().unwrap_or(0);
                let [blue, green, red, alpha] = pixel.to_le_bytes().map(usize::from);
                let weight = overlap(old_x, x) * overlap(old_y, y) * alpha;
                solid += weight;
                for (sum, colour) in colours.iter_mut().zip([blue, green, red]) {
                    *sum += colour * weight;
                }
            }
        }
        let part = |sum: usize, all: usize| u8::try_from(sum / all.max(1)).unwrap_or(255);
        let [blue, green, red] = colours.map(|sum| part(sum, solid));
        u32::from_le_bytes([blue, green, red, part(solid, width * width)])
    };
    (0..size * size).map(average).collect()
}

/// Left, top, right and bottom, in sixteenths of the icon.
const BARS: [[u32; 4]; 2] = [[5, 5, 7, 12], [9, 5, 11, 12]];

fn pause(pixel: u32, (x, y): (u32, u32), size: u32) -> u32 {
    // Every edge lies between two pixels, so it is sharp at any size.
    let edge = |sixteenths: u32| (sixteenths * size + 8) / 16;
    let inside = |[left, top, right, bottom]: [u32; 4]| {
        (edge(left)..edge(right)).contains(&x) && (edge(top)..edge(bottom)).contains(&y)
    };
    if BARS.into_iter().any(inside) {
        return 0xFFFF_FFFF;
    }
    let [blue, green, red, _] = pixel.to_le_bytes().map(u32::from);
    let light = (red * 3 + green * 6 + blue) / 10;
    // Dark enough for the white bars, and light enough for a black taskbar.
    let grey = 0x58 + light * 0x38 / 255;
    pixel & 0xFF00_0000 | grey << 16 | grey << 8 | grey
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_size_is_filled_and_has_clear_corners() {
        for size in [16, 20, 24, 28, 32, 36, 48, 64, 256] {
            for paused in [false, true] {
                let picture = pixels(size, paused);
                assert_eq!(picture.len(), (size * size) as usize);
                assert_eq!(picture[0] >> 24, 0, "the corner is see-through");
                // Its round edges are soft.
                let solid = picture.iter().filter(|p| *p >> 24 >= 128).count();
                assert!(solid * 2 > picture.len(), "{size}: {solid} solid pixels");
            }
        }
        assert_eq!(pixels(0, true), []);
    }

    #[test]
    fn the_file_holds_every_size() {
        let images = images();
        let sizes: Vec<u8> = images.iter().map(|image| image.entry[0]).collect();
        assert_eq!(sizes, [16, 20, 24, 32, 40, 48, 64, 0]);
        for image in &images[..7] {
            let (width, picture) = unpack(image).unwrap();
            assert_eq!(picture.len(), width * width);
            assert_eq!(
                pixels(u32::from(image.entry[0]), false).len(),
                picture.len()
            );
        }
        assert!(images[7].bytes.starts_with(b"\x89PNG"), "256 is packed");
        assert!(unpack(&images[7]).is_none());
        let all: usize = images.iter().map(|image| image.bytes.len()).sum();
        assert_eq!(6 + 8 * 16 + all, FILE.len(), "nothing else is in it");
    }

    #[test]
    fn resizing_keeps_colours() {
        let (red, clear) = (0xFFFF_0000, 0);
        assert_eq!(resize(&[red; 16], 4, 3), [red; 9]);
        assert_eq!(resize(&[red; 4], 2, 5), [red; 25]);
        // Half of it is clear, and that doesn't darken the red.
        assert_eq!(resize(&[red, clear, red, clear], 2, 1), [0x7FFF_0000]);
    }

    #[test]
    fn paused_looks_different() {
        let (running, paused) = (pixels(16, false), pixels(16, true));
        let is_grey = |p: &u32| (p >> 16 & 0xFF) == (p & 0xFF);
        assert!(paused.iter().all(is_grey));
        assert!(!running.iter().all(is_grey));
        assert!(paused.iter().filter(|p| **p == 0xFFFF_FFFF).count() >= 20);
    }

    /// Windows' own guidance for icons is 3 to 1. No yellow has that on a light taskbar, so there the nest must
    /// stand out, and on a dark one the folder.
    #[test]
    fn enough_of_it_stands_out_on_a_light_and_a_dark_taskbar() {
        let light = |colour: u32| {
            let [b, g, r, _] = colour.to_le_bytes().map(|part| {
                let part = f64::from(part) / 255.0;
                if part <= 0.04045 {
                    part / 12.92
                } else {
                    ((part + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        for paused in [false, true] {
            for taskbar in [0x00F3_F3F3, 0x0010_1010] {
                let picture = pixels(16, paused);
                let solid = picture.iter().filter(|p| *p >> 24 >= 128);
                let clear = solid.clone().filter(|p| {
                    let (a, b) = (light(**p), light(taskbar));
                    (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 3.0
                });
                let (clear, solid) = (clear.count(), solid.count());
                println!("{paused} on {taskbar:x}: {clear} of {solid}");
                assert!(clear * 4 > solid, "{taskbar:x}: {clear} of {solid}");
            }
        }
    }
}
