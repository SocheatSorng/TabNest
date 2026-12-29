//! Draws the real tab strip with fake tabs and saves the pictures in `tools/ui-harness/out/`. Opens no
//! window, and never reads the names of real folders.
#![cfg(windows)]

mod png;

use std::io;
use std::path::Path;
use tabnest_core::explorer::WindowId;
use tabnest_core::layout::{self, Area, Spot, scaled};
use tabnest_win::look::Scene;
use tabnest_win::strip::View;
use tabnest_win::test_hooks::{label_picture, strip_picture};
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
}

const fn row(tabs: usize, active: usize) -> Row {
    Row {
        tabs,
        active,
        hover: None,
        pressed: false,
        mark: None,
    }
}

const ROWS: [Row; 11] = [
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

/// Every row in one palette at one scale, in a mock title bar with the window below it.
fn sheet(palette: Palette, dpi: i32) -> io::Result<Sheet> {
    let px = |size| scaled(size, dpi);
    let width = px(960);
    let mut sheet = Sheet {
        width: usize::try_from(width).unwrap_or(0),
        pixels: vec![],
    };
    for row in &ROWS {
        let free = Area {
            left: px(108),
            top: 0,
            width: width - px(108 + 138),
            height: px(30),
        };
        let Some(area) = layout::strip(free, row.tabs, dpi) else {
            continue;
        };
        let names = NAMES.iter().cycle().take(row.tabs);
        let places = layout::tabs(area.width, row.tabs, row.active, dpi);
        let scene = Scene {
            view: View {
                tabs: names.map(|name| (WindowId(1), (*name).into())).collect(),
                active: row.active,
                dpi,
            },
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
