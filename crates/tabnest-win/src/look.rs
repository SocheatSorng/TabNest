//! Draws the strip with Direct2D, in memory first so that it never flickers.

use crate::strip::View;
use crate::theme::{Colour, Palette};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use tabnest_core::layout::{Spot, gaps, has_icon, is_roomy, plus, scaled, tabs};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1CreateFactory, ID2D1DCRenderTarget,
    ID2D1Factory, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GdiFlush, HBITMAP, HDC, HGDIOBJ, SelectObject,
};
use windows::Win32::UI::Shell::{
    SHDefExtractIconW, SHGSI_ICONLOCATION, SHGetStockIconInfo, SHSTOCKICONINFO, SIID_FOLDER,
};
use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON};
use windows::core::{PCWSTR, Result, w};

/// Everything one picture of the strip depends on.
#[derive(Clone)]
pub struct Scene {
    pub view: View,
    pub width: i32,
    pub height: i32,
    /// What the pointer is on.
    pub hover: Option<Spot>,
    /// The × or **+** that the button is held down on.
    pub pressed: Option<Spot>,
    /// Where a dragged tab lands.
    pub mark: Option<i32>,
    pub palette: Palette,
}

/// A picture in memory that every Windows drawing call can draw on.
pub struct Canvas {
    pub dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut c_void,
    size: usize,
}

impl Canvas {
    /// # Errors
    /// If Windows has no memory for it.
    pub fn new(width: i32, height: i32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or_default(),
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: `info` and `bits` are live. The picture is deleted once, in `drop`.
        let bitmap = unsafe {
            CreateDIBSection(
                None,
                &raw const info,
                DIB_RGB_COLORS,
                &raw mut bits,
                None,
                0,
            )
        }?;
        // SAFETY: takes nothing. Deleted once, in `drop`.
        let dc = unsafe { CreateCompatibleDC(None) };
        // SAFETY: both were just made.
        let before = unsafe { SelectObject(dc, bitmap.into()) };
        let size = usize::try_from(width.max(0) * height.max(0)).unwrap_or(0);
        Ok(Self {
            dc,
            bitmap,
            before,
            bits,
            size,
        })
    }

    /// The picture's pixels as 0xRRGGBB, from the top left.
    #[must_use]
    pub fn pixels(&self) -> Vec<u32> {
        // SAFETY: takes nothing. Finishes drawing that Windows may have put off.
        let _ = unsafe { GdiFlush() };
        // SAFETY: Windows made exactly this many 4-byte pixels here, and they live as long as `self`.
        let pixels = unsafe { std::slice::from_raw_parts(self.bits.cast::<u32>(), self.size) };
        pixels.iter().map(|pixel| pixel & 0x00FF_FFFF).collect()
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: puts back what was there, so the picture can be deleted.
        unsafe { SelectObject(self.dc, self.before) };
        // SAFETY: made in `new`, deleted once.
        let _ = unsafe { DeleteDC(self.dc) };
        // SAFETY: made in `new`, deleted once, and no longer in use.
        let _ = unsafe { DeleteObject(self.bitmap.into()) };
    }
}

thread_local! {
    static PAINTER: RefCell<Option<Painter>> = const { RefCell::new(None) };
}

/// Draws the strip on `canvas`.
///
/// # Errors
/// If Direct2D isn't available. The next call then starts afresh.
pub fn draw(canvas: &Canvas, scene: &Scene) -> Result<()> {
    // Taken out while drawing, because loading the icon calls into Windows, which can call back here.
    let mut painter = match PAINTER.take() {
        Some(painter) => painter,
        None => Painter::new()?,
    };
    painter.draw(canvas, scene)?;
    PAINTER.set(Some(painter));
    Ok(())
}

/// Forgets fonts and icons, for when the user's settings change.
pub fn forget() {
    PAINTER.set(None);
}

struct Painter {
    target: ID2D1DCRenderTarget,
    write: IDWriteFactory,
    brush: ID2D1SolidColorBrush,
    /// By display scale.
    kits: HashMap<i32, Kit>,
}

/// What depends on the display's scale.
struct Kit {
    name: IDWriteTextFormat,
    /// For narrow tabs, without dots, so that every pixel goes to the name.
    narrow: IDWriteTextFormat,
    cross: IDWriteTextFormat,
    emoji: IDWriteTextFormat,
    folder: Option<Icon>,
}

struct Icon(HICON);

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: our own icon, destroyed once.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

const FOLDER: i32 = 16;
/// Space left of the icon or the name.
const MARGIN: i32 = 9;

impl Painter {
    fn new() -> Result<Self> {
        // SAFETY: no options are passed. Used on this thread only.
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }?;
        // Drawn by the processor: the strip is small, and a graphics card's driver takes far more memory.
        // One unit is one pixel, because the layout has scaled everything already.
        let how = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        // SAFETY: `how` is live during the call.
        let target = unsafe { factory.CreateDCRenderTarget(&raw const how) }?;
        // SAFETY: the colour is live during the call.
        let brush = unsafe { target.CreateSolidColorBrush(&raw const BLACK, None) }?;
        // SAFETY: takes a plain number.
        let write = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }?;
        Ok(Self {
            target,
            write,
            brush,
            kits: HashMap::new(),
        })
    }

    fn draw(&mut self, canvas: &Canvas, scene: &Scene) -> Result<()> {
        let dpi = scene.view.dpi;
        if !self.kits.contains_key(&dpi) {
            self.kits.insert(dpi, Kit::new(&self.write, dpi)?);
        }
        let Some(kit) = self.kits.get(&dpi) else {
            return Ok(());
        };
        let all = RECT {
            left: 0,
            top: 0,
            right: scene.width,
            bottom: scene.height,
        };
        // SAFETY: the canvas and `all` are live.
        unsafe { self.target.BindDC(canvas.dc, &raw const all) }?;
        // SAFETY: ended below, whatever is drawn in between.
        unsafe { self.target.BeginDraw() };
        let folders = self.shapes(scene, kit);
        // SAFETY: ends the BeginDraw above.
        unsafe { self.target.EndDraw(None, None) }?;
        if let Some(Icon(icon)) = kit.folder {
            let size = scaled(FOLDER, dpi);
            let top = (scene.height - size) / 2 + gaps(scene.height, dpi).down;
            for left in folders {
                // SAFETY: the canvas and the icon are live.
                unsafe { DrawIconEx(canvas.dc, left, top, icon, size, size, 0, None, DI_NORMAL) }?;
            }
        }
        Ok(())
    }

    /// Draws everything but the folder icons, and returns where those go.
    fn shapes(&self, scene: &Scene, kit: &Kit) -> Vec<i32> {
        let (view, colours) = (&scene.view, &scene.palette);
        let (dpi, height) = (view.dpi, scene.height);
        let px = |size: i32| scaled(size, dpi);
        let gaps = gaps(height, dpi);
        self.block(0, 0, scene.width, height, 0, colours.title);
        // Deeper than the strip, so only the upper corners are round.
        self.block(0, 0, scene.width, height + px(20), px(8), colours.back);

        let mut folders = vec![];
        let places = tabs(scene.width, &view.emoji(), view.active, dpi);
        let hovered =
            |index| matches!(scene.hover, Some(Spot::Tab(i) | Spot::Cross(i)) if i == index);
        // A line only where neither neighbour has a shape of its own.
        let plain = |index: usize| index != view.active && !hovered(index);
        for (index, (label, tab)) in view.tabs.iter().zip(&places).enumerate() {
            let (left, right) = (tab.left, tab.left + tab.width);
            let roomy = is_roomy(tab.width, dpi);
            let text = if index == view.active {
                let deep = height + px(20);
                let mut from = left;
                if index == 0 {
                    // The title bar beside the first tab can have the same colour, so it gets an edge.
                    self.block(left, gaps.tab, right, deep, px(7), colours.line);
                    from += px(1).max(1);
                }
                self.block(from, gaps.tab, right, deep, px(7), colours.active);
                colours.active_text
            } else if hovered(index) {
                // Wide enough to go all the way round the square behind the ×.
                let side = if roomy { px(1) } else { 0 };
                let (from, to) = (left + side, right - side);
                let (above, below) = gaps.hover;
                self.block(from, above, to, height - below, px(5), colours.hover);
                colours.hover_text
            } else {
                colours.text
            };
            if plain(index) && index + 1 != view.active && !hovered(index + 1) {
                let line = px(1).max(1);
                let (above, below) = gaps.line;
                self.block(right - line, above, right, height - below, 0, colours.line);
            }
            let mut start = left + px(if roomy { MARGIN } else { 3 });
            if label.emoji.is_none() && has_icon(tab.width, dpi) && kit.folder.is_some() {
                folders.push(start);
                start += px(FOLDER + 6);
            }
            let mut end = right - px(3);
            if let Some((cross, size)) = tab.cross {
                let spot = Spot::Cross(index);
                let ink = self.button(scene, spot, left + cross, size, text);
                let place = (left + cross, gaps.down, left + cross + size, height);
                self.text("\u{E8BB}", &kit.cross, place, ink);
                end = left + cross - px(2);
            }
            if let Some(emoji) = &label.emoji {
                // In the middle of the tab, or of what the × leaves.
                let place = (
                    left,
                    gaps.down,
                    tab.cross.map_or(right, |_| end + px(4)),
                    height,
                );
                self.text(emoji.as_str(), &kit.emoji, place, text);
                continue;
            }
            let format = if roomy { &kit.name } else { &kit.narrow };
            self.text(&label.name, format, (start, gaps.down, end, height), text);
        }

        let (left, width) = plus(scene.width, dpi);
        let ink = self.button(scene, Spot::Plus, left, width, colours.text);
        self.plus(left, width, height, dpi, ink);
        if let Some(at) = scene.mark {
            let thick = px(3);
            let left = (at - thick / 2).clamp(0, (scene.width - thick).max(0));
            self.block(left, gaps.tab, left + thick, height, px(1), colours.mark);
        }
        folders
    }

    /// The round-cornered square behind a × or the **+**. Returns the colour for the sign on it.
    fn button(&self, scene: &Scene, spot: Spot, left: i32, width: i32, plain: Colour) -> Colour {
        let fill = if scene.pressed == Some(spot) {
            scene.palette.button_down
        } else if scene.hover == Some(spot) {
            scene.palette.button
        } else {
            return plain;
        };
        let palette = &scene.palette;
        let px = |size: i32| scaled(size, scene.view.dpi);
        let (left, top, side) = square(left, width, scene.height, scene.view.dpi);
        let (right, bottom) = (left + side, top + side);
        if fill == palette.hover {
            // In high contrast the square has the hovered tab's own colour, so only an edge shows it.
            let edge = px(1).max(1);
            self.block(left, top, right, bottom, px(4), palette.hover_text);
            let (right, bottom) = (right - edge, bottom - edge);
            self.block(left + edge, top + edge, right, bottom, px(3), fill);
        } else {
            self.block(left, top, right, bottom, px(4), fill);
        }
        if fill == palette.active {
            plain
        } else if fill == palette.hover_text {
            palette.back
        } else {
            palette.hover_text
        }
    }

    /// The **+**, as two bars on whole pixels. The font's own sign falls between them and blurs.
    fn plus(&self, left: i32, width: i32, height: i32, dpi: i32, colour: Colour) {
        let (left, top, side) = square(left, width, height, dpi);
        let thick = scaled(1, dpi).max(1);
        let length = scaled(10, dpi);
        // Both arms are equally long only if this difference is even.
        let length = length + (length - thick) % 2;
        let (left, top) = (left + (side - length) / 2, top + (side - length) / 2);
        let arm = (length - thick) / 2;
        self.block(left, top + arm, left + length, top + arm + thick, 0, colour);
        self.block(left + arm, top, left + arm + thick, top + length, 0, colour);
    }

    fn block(&self, left: i32, top: i32, right: i32, bottom: i32, round: i32, colour: Colour) {
        let round = pixels(round);
        let shape = D2D1_ROUNDED_RECT {
            rect: rect(left, top, right, bottom),
            radiusX: round,
            radiusY: round,
        };
        self.ink(colour);
        // SAFETY: called between BeginDraw and EndDraw, and the shape is live.
        unsafe {
            self.target
                .FillRoundedRectangle(&raw const shape, &self.brush);
        }
    }

    fn text(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        (left, top, right, bottom): (i32, i32, i32, i32),
        colour: Colour,
    ) {
        if text.is_empty() || right <= left {
            return;
        }
        let text: Vec<u16> = text.encode_utf16().collect();
        let place = rect(left, top, right, bottom);
        let how = D2D1_DRAW_TEXT_OPTIONS(
            D2D1_DRAW_TEXT_OPTIONS_CLIP.0 | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT.0,
        );
        self.ink(colour);
        // SAFETY: called between BeginDraw and EndDraw, and everything passed is live.
        unsafe {
            self.target.DrawText(
                &text,
                format,
                &raw const place,
                &self.brush,
                how,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    fn ink(&self, colour: Colour) {
        let part = |shift: u32| f32::from(u8::try_from(colour.0 >> shift & 0xFF).unwrap_or(0));
        let colour = D2D1_COLOR_F {
            r: part(16) / 255.0,
            g: part(8) / 255.0,
            b: part(0) / 255.0,
            a: 1.0,
        };
        // SAFETY: the colour is live during the call.
        unsafe { self.brush.SetColor(&raw const colour) };
    }
}

static BLACK: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};

/// The left edge, top and size of the square behind a × or the **+**.
fn square(left: i32, width: i32, height: i32, dpi: i32) -> (i32, i32, i32) {
    let side = scaled(20, dpi).min(width);
    let top = (height - side) / 2 + gaps(height, dpi).down;
    (left + (width - side) / 2, top, side)
}

/// Every size here is far below the point where this could round.
fn pixels(size: i32) -> f32 {
    f32::from(i16::try_from(size).unwrap_or(i16::MAX))
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: pixels(left),
        top: pixels(top),
        right: pixels(right),
        bottom: pixels(bottom),
    }
}

impl Kit {
    fn new(write: &IDWriteFactory, dpi: i32) -> Result<Self> {
        let names = w!("Segoe UI");
        // Windows 10's own sign for closing.
        let signs = w!("Segoe MDL2 Assets");
        let name = format(write, names, scaled(12, dpi))?;
        // SAFETY: the format is live.
        let dots = unsafe { write.CreateEllipsisTrimmingSign(&name) }?;
        let trimming = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            ..Default::default()
        };
        // SAFETY: both are live during the call.
        unsafe { name.SetTrimming(&raw const trimming, &dots) }?;
        let cross = format(write, signs, scaled(8, dpi))?;
        // SAFETY: the format is live.
        unsafe { cross.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER) }?;
        let emoji = format(write, w!("Segoe UI Emoji"), scaled(16, dpi))?;
        // SAFETY: the format is live.
        unsafe { emoji.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER) }?;
        Ok(Self {
            name,
            emoji,
            narrow: format(write, names, scaled(12, dpi))?,
            cross,
            folder: folder(scaled(FOLDER, dpi)),
        })
    }
}

/// One line of text, in the middle from top to bottom.
fn format(write: &IDWriteFactory, font: PCWSTR, size: i32) -> Result<IDWriteTextFormat> {
    // SAFETY: the names are fixed text. An unknown font is replaced by another one.
    let format = unsafe {
        write.CreateTextFormat(
            font,
            None,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            pixels(size),
            w!(""),
        )
    }?;
    // SAFETY: the format is live.
    unsafe { format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP) }?;
    // SAFETY: the format is live.
    unsafe { format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER) }?;
    Ok(format)
}

/// Windows' own folder icon, made for exactly this size.
fn folder(size: i32) -> Option<Icon> {
    let mut stock = SHSTOCKICONINFO {
        cbSize: u32::try_from(size_of::<SHSTOCKICONINFO>()).ok()?,
        ..Default::default()
    };
    // SAFETY: `stock` is live and states its own size.
    unsafe { SHGetStockIconInfo(SIID_FOLDER, SHGSI_ICONLOCATION, &raw mut stock) }.ok()?;
    let mut icon = HICON::default();
    let path = PCWSTR((&raw const stock.szPath).cast());
    let size = u32::try_from(size).ok()?;
    // SAFETY: Windows ended the path with a zero, and `icon` is a live out-pointer.
    let found = unsafe { SHDefExtractIconW(path, stock.iIcon, 0, Some(&raw mut icon), None, size) };
    (found.is_ok() && !icon.is_invalid()).then_some(Icon(icon))
}
