//! Draws the real tab strip with fake tabs and saves the pictures in `tools/ui-harness/out/`. Opens no
//! window, and never reads the names of real folders.
#![cfg(windows)]

mod png;

use std::io;
use std::path::Path;
use tabnest_core::emoji::Emoji;
use tabnest_core::explorer::WindowId;
use tabnest_core::icon::pixels;
use tabnest_core::layout::{self, Area, Spot, scaled};
use tabnest_win::look::Scene;
use tabnest_win::strip::{Label, View};
use tabnest_win::test_hooks::{emoji_box_picture, label_picture, strip_picture};
use tabnest_win::theme::{self, Colour, Palette};

const NAMES: [&str; 8] = [
    "Documents",
    "Invoices 2026",
    "ឯកសារថ្នាក់ទី១០",
    "A very long folder name that can never fit in one tab",
    "Photos",
    "R&D",
    "C:\\Projects\\website\\src",
    "Music 🎵",
];

/// The first six rows need little width. The rest are about many tabs.
struct Row {
    tabs: usize,
    active: usize,
    hover: Option<Spot>,
    pressed: bool,
    /// The tab that the line for a dragged one is in front of.
    mark: Option<usize>,
    /// By place. An empty one, or none, leaves the name.
    emoji: &'static [&'static str],
    /// As in a maximized window, whose title bar is lower.
    low: bool,
}

const fn row(tabs: usize, active: usize) -> Row {
    Row {
        tabs,
        active,
        hover: None,
        pressed: false,
        mark: None,
        emoji: &[],
        low: false,
    }
}

const ROWS: [Row; 19] = [
    row(1, 0),
    row(3, 1),
    Row {
        hover: Some(Spot::Tab(2)),
        ..row(4, 0)
    },
    Row {
        hover: Some(Spot::Cross(1)),
        ..row(4, 1)
    },
    Row {
        hover: Some(Spot::Cross(2)),
        pressed: true,
        ..row(4, 1)
    },
    Row {
        hover: Some(Spot::Plus),
        mark: Some(1),
        ..row(4, 3)
    },
    row(8, 2),
    row(12, 5),
    Row {
        hover: Some(Spot::Tab(4)),
        ..row(20, 9)
    },
    row(30, 29),
    Row {
        hover: Some(Spot::Plus),
        pressed: true,
        mark: Some(0),
        ..row(5, 2)
    },
    Row {
        emoji: &["📚", "", "💰", "❤️"],
        hover: Some(Spot::Tab(2)),
        ..row(5, 0)
    },
    Row {
        emoji: &["📚", "👨‍👩‍👧‍👦", "", "1️⃣", "⭐"],
        hover: Some(Spot::Cross(4)),
        mark: Some(1),
        ..row(6, 4)
    },
    Row {
        emoji: &["📚", "💰", "", "🎵", "", "🏠", "✅", "🔥"],
        ..row(14, 2)
    },
    Row {
        emoji: &[
            "📚", "💰", "📷", "🎵", "🇰🇭", "🏠", "✅", "🔥", "⭐", "❤️", "🎓", "🧮", "🗂️", "🌍",
            "🛠️", "🎮",
        ],
        ..row(16, 7)
    },
    Row {
        emoji: &["📚"],
        low: true,
        ..row(3, 2)
    },
    Row {
        emoji: &["", "📚", "💰"],
        hover: Some(Spot::Tab(3)),
        low: true,
        ..row(4, 1)
    },
    Row {
        hover: Some(Spot::Cross(0)),
        mark: Some(1),
        low: true,
        ..row(4, 0)
    },
    Row {
        emoji: &["", "", "", "⭐"],
        hover: Some(Spot::Plus),
        low: true,
        ..row(20, 9)
    },
];

struct Sheet {
    width: usize,
    pixels: Vec<u32>,
}

impl Sheet {
    fn fill(&mut self, height: i32, colour: Colour) {
        let count = usize::try_from(height).unwrap_or(0) * self.width;
        self.pixels.extend(std::iter::repeat_n(colour.0, count));
    }

    /// Copies a picture onto the sheet.
    fn put(&mut self, left: i32, top: usize, width: i32, picture: &[u32]) {
        let (left, width) = (
            usize::try_from(left).unwrap_or(0),
            usize::try_from(width).unwrap_or(1).max(1),
        );
        for (line, pixels) in picture.chunks_exact(width).enumerate() {
            let start = (top + line) * self.width + left;
            if let Some(to) = self.pixels.get_mut(start..start + width) {
                to.copy_from_slice(pixels);
            }
        }
    }
}

/// One row in a mock title bar with the window below it.
fn add_row(
    sheet: &mut Sheet,
    row: &Row,
    names: &[&str],
    palette: Palette,
    dpi: i32,
) -> io::Result<()> {
    let px = |size| scaled(size, dpi);
    let free = Area {
        left: px(108),
        top: 0,
        width: i32::try_from(sheet.width).unwrap_or(0) - px(108 + 138),
        height: px(if row.low { 22 } else { 30 }),
    };
    let label = |(place, name): (usize, &&str)| Label {
        window: WindowId(1),
        name: (*name).into(),
        emoji: row.emoji.get(place).and_then(|text| Emoji::new(text)),
    };
    let names = names.iter().cycle().take(row.tabs).enumerate();
    let view = View {
        tabs: names.map(label).collect(),
        active: row.active,
        dpi,
    };
    let emoji = view.emoji();
    let Some(area) = layout::strip(free, &emoji, dpi) else {
        return Ok(());
    };
    let places = layout::tabs(area.width, &emoji, row.active, dpi);
    let scene = Scene {
        view,
        width: area.width,
        height: area.height,
        hover: row.hover,
        pressed: row.hover.filter(|_| row.pressed),
        mark: row.mark.and_then(|at| places.get(at)).map(|tab| tab.left),
        palette,
    };
    let top = sheet.pixels.len() / sheet.width.max(1);
    sheet.fill(area.height, palette.title);
    sheet.put(area.left, top, area.width, &strip_picture(&scene)?);
    // The window below the title bar has the active tab's colour, as in Explorer.
    sheet.fill(px(14), palette.active);
    sheet.fill(px(6), Colour(0x0080_8080));
    Ok(())
}

/// The picture in the readme: the same tabs in light and dark.
fn readme() -> io::Result<Sheet> {
    const DPI: i32 = 144;
    let names = ["Documents", "Invoices", "Photos", "Music"];
    let row = Row {
        emoji: &["", "", "📷"],
        hover: Some(Spot::Plus),
        ..row(4, 1)
    };
    let mut sheet = Sheet {
        width: usize::try_from(scaled(760, DPI)).unwrap_or(0),
        pixels: vec![],
    };
    for palette in [theme::LIGHT, theme::DARK] {
        add_row(&mut sheet, &row, &names, palette, DPI)?;
    }
    Ok(sheet)
}

/// Every row in one palette at one scale, in a mock title bar with the window below it.
fn sheet(palette: Palette, dpi: i32) -> io::Result<Sheet> {
    let px = |size| scaled(size, dpi);
    let width = px(960);
    let mut sheet = Sheet {
        width: usize::try_from(width).unwrap_or(0),
        pixels: vec![],
    };
    for row in &ROWS {
        add_row(&mut sheet, row, &NAMES, palette, dpi)?;
    }
    for refused in [false, true] {
        let (width, picture) = emoji_box_picture(dpi, palette, refused)?;
        let top = sheet.pixels.len() / sheet.width.max(1);
        let height = picture.len() / usize::try_from(width).unwrap_or(1).max(1);
        sheet.fill(
            i32::try_from(height).unwrap_or(0) + px(6),
            Colour(0x0080_8080),
        );
        sheet.put(px(108), top, width, &picture);
    }
    for name in [
        NAMES[0],
        NAMES[2],
        NAMES[3],
        &NAMES[3].replace(' ', "-").repeat(3),
    ] {
        let (width, picture) = label_picture(name, dpi, palette)?;
        let top = sheet.pixels.len() / sheet.width.max(1);
        let height = picture.len() / usize::try_from(width).unwrap_or(1).max(1);
        sheet.fill(
            i32::try_from(height).unwrap_or(0) + px(6),
            Colour(0x0080_8080),
        );
        sheet.put(px(108), top, width, &picture);
    }
    Ok(sheet)
}

/// The icon beside the clock, in every size Windows asks for. Each at its real size and eight times larger,
/// on a light and a dark taskbar.
fn icons() -> Sheet {
    const ZOOM: usize = 8;
    let mut sheet = Sheet {
        width: 1000,
        pixels: vec![],
    };
    for taskbar in [Colour(0x00F3_F3F3), Colour(0x0010_1010)] {
        for paused in [false, true] {
            let top = sheet.pixels.len() / sheet.width;
            sheet.fill(276, taskbar);
            let mut left = 10;
            for size in [16usize, 20, 24, 32] {
                let icon = pixels(u32::try_from(size).unwrap_or(16), paused);
                let icon: Vec<u32> = icon.iter().map(|p| over(*p, taskbar.0)).collect();
                let large: Vec<u32> = (0..size * size * ZOOM * ZOOM)
                    .filter_map(|n| {
                        let (x, y) = (n % (size * ZOOM), n / (size * ZOOM));
                        icon.get(y / ZOOM * size + x / ZOOM).copied()
                    })
                    .collect();
                for (width, picture) in [(size, &icon), (size * ZOOM, &large)] {
                    let width = i32::try_from(width).unwrap_or(1);
                    sheet.put(left, top + 10, width, picture);
                    left += width + 10;
                }
            }
        }
    }
    sheet
}

/// A see-through pixel on a background.
fn over(pixel: u32, behind: u32) -> u32 {
    let alpha = pixel >> 24;
    let part = |shift: u32| {
        let (front, back) = (pixel >> shift & 0xFF, behind >> shift & 0xFF);
        ((front * alpha + back * (255 - alpha)) / 255) << shift
    };
    part(16) | part(8) | part(0)
}

fn main() -> io::Result<()> {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("out");
    std::fs::create_dir_all(&out)?;
    let palettes = [
        ("light", theme::LIGHT),
        ("dark", theme::DARK),
        ("contrast", CONTRAST),
    ];
    for (name, palette) in palettes {
        for percent in [100, 125, 150, 200] {
            let sheet = sheet(palette, 96 * percent / 100)?;
            let file = format!("{name}-{percent}.png");
            std::fs::write(out.join(&file), png::encode(sheet.width, &sheet.pixels))?;
            println!("tools/ui-harness/out/{file}");
        }
    }
    let sheet = icons();
    std::fs::write(
        out.join("icons.png"),
        png::encode(sheet.width, &sheet.pixels),
    )?;
    println!("tools/ui-harness/out/icons.png");
    // The README shows a copy of this one.
    let sheet = readme()?;
    std::fs::write(
        out.join("readme.png"),
        png::encode(sheet.width, &sheet.pixels),
    )?;
    println!("tools/ui-harness/out/readme.png");
    // A test compares the installer's copy with this one.
    std::fs::write(out.join("tabnest.ico"), tabnest_core::icon::file())?;
    println!("tools/ui-harness/out/tabnest.ico");
    Ok(())
}

/// Windows' own "High Contrast Black".
const CONTRAST: Palette = Palette {
    title: Colour(0),
    back: Colour(0),
    active: Colour(0x001A_EBFF),
    hover: Colour(0),
    button: Colour(0),
    button_down: Colour(0x00FF_FF00),
    text: Colour(0x00FF_FFFF),
    active_text: Colour(0),
    hover_text: Colour(0x00FF_FF00),
    line: Colour(0x00FF_FFFF),
    mark: Colour(0x00FF_FF00),
};
