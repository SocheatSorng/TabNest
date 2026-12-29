//! `TabNest`'s icon: a window with two tabs. Drawn here, so it is sharp at every size.

/// Readable on a white and on a black taskbar.
const BLUE: [u32; 3] = [0x1F, 0x7F, 0xD6];
const GREY: [u32; 3] = [0x80, 0x80, 0x80];
const WHITE: [u32; 3] = [0xFF, 0xFF, 0xFF];

/// Left, top, right and bottom, in sixteenths of the icon.
type Part = [u32; 4];
/// The active tab, the other tab, and the window below them.
const SHAPE: [Part; 3] = [[1, 2, 8, 6], [9, 3, 15, 5], [1, 6, 15, 14]];
const BARS: [Part; 2] = [[5, 8, 7, 12], [9, 8, 11, 12]];

/// The icon as rows of `0xAARRGGBB`, from the top. While paused it is grey, with two bars.
#[must_use]
pub fn pixels(size: u32, paused: bool) -> Vec<u32> {
    let point = |n: u32| (n % size, n / size);
    (0..size * size)
        .map(|n| pixel(point(n), size, paused))
        .collect()
}

fn pixel((x, y): (u32, u32), size: u32, paused: bool) -> u32 {
    // Every edge lies between two pixels, so it is sharp at any size.
    let edge = |sixteenths: u32| (sixteenths * size + 8) / 16;
    let inside = |[left, top, right, bottom]: Part| {
        (edge(left)..edge(right)).contains(&x) && (edge(top)..edge(bottom)).contains(&y)
    };
    let [red, green, blue] = if paused && BARS.into_iter().any(inside) {
        WHITE
    } else if !SHAPE.into_iter().any(inside) {
        return 0;
    } else if paused {
        GREY
    } else {
        BLUE
    };
    0xFF00_0000 | red << 16 | green << 8 | blue
}

/// The sizes inside the program and its icon file. Windows shrinks or grows the nearest one.
const SIZES: [u8; 7] = [16, 20, 24, 32, 40, 48, 64];

/// One picture as Windows stores it in icon files and programs.
pub struct Image {
    pub size: u8,
    pub bytes: Vec<u8>,
}

impl Image {
    fn new(size: u8) -> Self {
        let width = u32::from(size);
        let mut bytes = Vec::new();
        // The header. Its height counts the picture and the mask after it.
        for number in [40, width, width * 2, 32 << 16 | 1, 0, 0, 0, 0, 0, 0] {
            bytes.extend(number.to_le_bytes());
        }
        // From the bottom row up.
        for row in pixels(width, false).chunks_exact(usize::from(size)).rev() {
            bytes.extend(row.iter().flat_map(|pixel| pixel.to_le_bytes()));
        }
        // An empty mask, because the picture says what is see-through. Its rows fill up 32 bits.
        bytes.extend(std::iter::repeat_n(
            0,
            usize::from(size.div_ceil(32)) * 4 * usize::from(size),
        ));
        Self { size, bytes }
    }

    /// How a list of pictures describes this one. Only the number at the end differs between a file and
    /// a program.
    #[must_use]
    pub fn entry(&self) -> [u8; 12] {
        let [a, b, c, d] = u32::try_from(self.bytes.len()).unwrap_or(0).to_le_bytes();
        [self.size, self.size, 0, 0, 1, 0, 32, 0, a, b, c, d]
    }
}

#[must_use]
pub fn images() -> Vec<Image> {
    SIZES.into_iter().map(Image::new).collect()
}

/// What such a list starts with.
#[must_use]
pub fn list_start(images: &[Image]) -> [u8; 6] {
    let count = u8::try_from(images.len()).unwrap_or(0);
    [0, 0, 1, 0, count, 0]
}

/// The whole icon file, for the installer.
#[must_use]
pub fn file() -> Vec<u8> {
    let images = images();
    let mut bytes = list_start(&images).to_vec();
    let mut start = bytes.len() + images.len() * 16;
    for image in &images {
        bytes.extend(image.entry());
        bytes.extend(u32::try_from(start).unwrap_or(0).to_le_bytes());
        start += image.bytes.len();
    }
    for image in images {
        bytes.extend(image.bytes);
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_size_is_filled_and_has_clear_corners() {
        for size in [16, 20, 24, 32, 48, 256] {
            for paused in [false, true] {
                let picture = pixels(size, paused);
                assert_eq!(picture.len(), (size * size) as usize);
                assert_eq!(picture[0] >> 24, 0, "the corner is see-through");
                let solid = picture.iter().filter(|p| *p >> 24 == 255).count();
                assert!(solid * 2 > picture.len(), "{size}: {solid} solid pixels");
            }
        }
    }

    #[test]
    fn the_file_lists_every_picture_where_it_is() {
        let file = file();
        let number = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(file[..6], [0, 0, 1, 0, 7, 0]);
        let mut end = 6 + 7 * 16;
        for (n, size) in SIZES.into_iter().enumerate() {
            let entry = 6 + n * 16;
            assert_eq!(file[entry], size);
            assert_eq!(number(entry + 12), end, "{size} starts there");
            assert_eq!(number(end), 40, "{size} has a header");
            assert_eq!(number(end + 4), usize::from(size));
            end += number(entry + 8);
        }
        assert_eq!(end, file.len());
    }

    #[test]
    fn paused_looks_different() {
        assert_ne!(pixels(16, false), pixels(16, true));
    }

    /// Windows' own guidance for icons is 3 to 1.
    #[test]
    fn both_colours_stand_out_on_a_light_and_a_dark_taskbar() {
        let light = |colour: [u32; 3]| {
            let [r, g, b] = colour.map(|part| {
                let part = f64::from(part) / 255.0;
                if part <= 0.04045 {
                    part / 12.92
                } else {
                    ((part + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        for icon in [BLUE, GREY] {
            for taskbar in [[0xF3; 3], [0x10; 3]] {
                let (a, b) = (light(icon), light(taskbar));
                let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(contrast >= 3.0, "{icon:?} on {taskbar:?}: {contrast:.2}");
            }
        }
    }
}
