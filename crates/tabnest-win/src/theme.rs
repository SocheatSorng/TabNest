//! The colours to draw with, taken from the user's Windows settings. Reads them, and never changes them.

use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Gdi::{
    COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_HOTLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT,
    GetSysColor, SYS_COLOR_INDEX,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{PCWSTR, w};

/// A colour as 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colour(pub u32);

impl Colour {
    /// The same colour in the order the older Windows drawing calls want.
    pub(crate) fn gdi(self) -> COLORREF {
        COLORREF(self.0.swap_bytes() >> 8)
    }

    fn from_gdi(colour: u32) -> Self {
        Self((colour & 0x00FF_FFFF).swap_bytes() >> 8)
    }
}

/// What each part of the strip is drawn with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// Explorer's own title bar, seen behind the strip's round corners.
    pub title: Colour,
    pub back: Colour,
    pub active: Colour,
    pub hover: Colour,
    /// Behind the × or the **+** while pointed at, and while the button is down.
    pub button: Colour,
    pub button_down: Colour,
    pub text: Colour,
    pub active_text: Colour,
    pub hover_text: Colour,
    pub line: Colour,
    /// Where a dragged tab lands.
    pub mark: Colour,
}

pub const LIGHT: Palette = Palette {
    title: Colour(0x00FF_FFFF),
    back: Colour(0x00E3_E5E8),
    active: Colour(0x00FF_FFFF),
    hover: Colour(0x00F0_F1F3),
    button: Colour(0x00D3_D6DA),
    button_down: Colour(0x00BF_C3C8),
    text: Colour(0x0040_4040),
    active_text: Colour(0x0019_1919),
    hover_text: Colour(0x0019_1919),
    line: Colour(0x00B8_BBC0),
    mark: Colour(0x0000_78D4),
};

pub const DARK: Palette = Palette {
    title: Colour(0x0000_0000),
    back: Colour(0x001C_1C1C),
    active: Colour(0x003A_3A3A),
    hover: Colour(0x002A_2A2A),
    button: Colour(0x0050_5050),
    button_down: Colour(0x0064_6464),
    text: Colour(0x00C8_C8C8),
    active_text: Colour(0x00FF_FFFF),
    hover_text: Colour(0x00FF_FFFF),
    line: Colour(0x0048_4848),
    mark: Colour(0x0060_CDFF),
};

/// Only colours the user chose for high contrast.
#[must_use]
pub fn high_contrast() -> Palette {
    // SAFETY: takes a plain number.
    let system = |which: SYS_COLOR_INDEX| Colour::from_gdi(unsafe { GetSysColor(which) });
    let (back, text) = (system(COLOR_WINDOW), system(COLOR_WINDOWTEXT));
    let hot = system(COLOR_HOTLIGHT);
    Palette {
        title: back,
        back,
        active: system(COLOR_HIGHLIGHT),
        hover: back,
        button: back,
        button_down: back,
        text,
        active_text: system(COLOR_HIGHLIGHTTEXT),
        hover_text: hot,
        line: text,
        mark: hot,
    }
}

/// The colours that suit the user's settings right now.
#[must_use]
pub fn current() -> Palette {
    if is_high_contrast() {
        return high_contrast();
    }
    let personal = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    // Windows itself uses light when the setting is missing.
    let palette = match setting(personal, w!("AppsUseLightTheme")) {
        Some(0) => DARK,
        _ => LIGHT,
    };
    let window = w!(r"Software\Microsoft\Windows\DWM");
    match (
        setting(window, w!("ColorPrevalence")),
        setting(window, w!("AccentColor")),
    ) {
        // The user wants title bars in their own colour.
        (Some(1), Some(accent)) => Palette {
            title: Colour::from_gdi(accent),
            ..palette
        },
        _ => palette,
    }
}

fn is_high_contrast() -> bool {
    let size = u32::try_from(size_of::<HIGHCONTRASTW>()).unwrap_or_default();
    let mut found = HIGHCONTRASTW {
        cbSize: size,
        ..Default::default()
    };
    // SAFETY: `found` is live and states its own size. This only reads the setting.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            size,
            Some((&raw mut found).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.is_ok() && found.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// Reads one number from the user's own settings.
fn setting(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = u32::try_from(size_of::<u32>()).ok()?;
    // SAFETY: both names are fixed text, and `size` states how much room `value` has.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&raw mut size),
        )
    };
    read.is_ok().then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How well one colour can be read on another, from 1 to 21, as the WCAG defines it.
    fn contrast(a: Colour, b: Colour) -> f64 {
        let light = |c: Colour| {
            let part = |shift: u32| {
                let v = f64::from(c.0 >> shift & 0xFF) / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0) + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn every_name_can_be_read() {
        for p in [LIGHT, DARK] {
            for (text, back) in [
                (p.text, p.back),
                (p.active_text, p.active),
                (p.hover_text, p.hover),
                (p.hover_text, p.button),
                (p.hover_text, p.button_down),
            ] {
                assert!(contrast(text, back) >= 4.5, "{text:?} on {back:?}");
            }
            assert!(contrast(p.mark, p.back) >= 3.0, "the line is hard to see");
        }
    }

    #[test]
    fn colours_keep_their_order() {
        assert_eq!(Colour(0x0012_3456).gdi(), COLORREF(0x0056_3412));
        assert_eq!(Colour::from_gdi(0xFF56_3412), Colour(0x0012_3456));
    }
}
