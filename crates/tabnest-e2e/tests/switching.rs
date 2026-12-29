//! Times switching between two tabs, by looking at the screen until the new one is fully drawn.
//! Opens real Explorer windows. Ask the owner before running this.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in the helpers too, a panic is a failed test"
)]

use std::thread::sleep;
use std::time::{Duration, Instant};
use tabnest_core::recovery::Identity;
use tabnest_e2e::kit::TestWindow;
use tabnest_win::com::Com;
use tabnest_win::tabs;
use tabnest_win::test_hooks::{Shortcut, screen_colours, window_at};

const SWITCHES: usize = 60;
/// How long a finished picture must stay the same to count as finished.
const STEADY: Duration = Duration::from_millis(120);

type Picture = Vec<u32>;

/// A window placed by `TestWindow::move_to(60, 60)`, without its title bar, whose text colour
/// depends on the focus.
fn look() -> Picture {
    screen_colours(60 + 12, 60 + 35, 676, 405).unwrap()
}

/// How two finished tabs differ, so a picture can be recognised as one or the other.
struct Tabs {
    pictures: [Picture; 2],
    /// The pixels that tell the two apart.
    telling: Vec<usize>,
}

impl Tabs {
    fn new(pictures: [Picture; 2]) -> Self {
        let [a, b] = &pictures;
        let telling: Vec<_> = (0..a.len()).filter(|i| a[*i] != b[*i]).collect();
        assert!(telling.len() > 300, "the tabs look alike or are covered");
        Self { pictures, telling }
    }

    /// How much of `picture` matches a tab, in percent: all of it, and only the telling pixels.
    fn match_percent(&self, tab: usize, picture: &Picture) -> (usize, usize) {
        let wanted = &self.pictures[tab];
        let equal = picture.iter().zip(wanted).filter(|(a, b)| a == b).count();
        let telling = self.telling.iter().filter(|i| picture[**i] == wanted[**i]);
        (
            equal * 100 / wanted.len(),
            telling.count() * 100 / self.telling.len(),
        )
    }

    fn shows(&self, tab: usize, picture: &Picture) -> bool {
        let (all, telling) = self.match_percent(tab, picture);
        all >= 98 && telling >= 90
    }
}

struct Timing {
    /// Until the new tab is fully drawn and stays that way.
    drawn: Duration,
    /// Time showing neither the old tab nor the new one: a visible flash.
    flash: Duration,
}

fn time(tabs: &Tabs, new: usize, switch: impl FnOnce()) -> Timing {
    let start = Instant::now();
    switch();
    let (mut drawn, mut flash, mut last) = (None, Duration::ZERO, start);
    while start.elapsed() < Duration::from_secs(2) {
        let picture = look();
        let now = Instant::now();
        if tabs.shows(new, &picture) {
            let since = *drawn.get_or_insert(now);
            if now - since > STEADY {
                return Timing {
                    drawn: since - start,
                    flash,
                };
            }
        } else {
            drawn = None;
            if !tabs.shows(1 - new, &picture) {
                flash += now - last;
            }
        }
        last = now;
    }
    let end = look();
    panic!(
        "tab {new} was never fully drawn: match (all, telling) new {:?}, old {:?}",
        tabs.match_percent(new, &end),
        tabs.match_percent(1 - new, &end),
    );
}

fn report(name: &str, timings: &[Timing]) -> Duration {
    let sorted = |pick: fn(&Timing) -> Duration| {
        let mut all: Vec<_> = timings.iter().map(pick).collect();
        all.sort();
        all
    };
    let (drawn, flash) = (sorted(|t| t.drawn), sorted(|t| t.flash));
    let at = |all: &[Duration], percent: usize| all[(all.len() * percent / 100).min(all.len() - 1)];
    let flashes = flash.iter().filter(|f| !f.is_zero()).count();
    println!(
        "{name}: drawn 50% {:?}, 95% {:?}, worst {:?}; flashed {flashes} of {}, worst {:?}",
        at(&drawn, 50),
        at(&drawn, 95),
        at(&drawn, 100),
        timings.len(),
        at(&flash, 100),
    );
    at(&drawn, 95)
}

/// A key held down on the real keyboard can swallow a press, so try again.
fn press(shortcut: &Shortcut) {
    let arrived = (0..3).any(|_| shortcut.press());
    assert!(arrived, "the shortcut never arrived");
}

/// Keeps both windows shown, the active one in front.
fn stack(new: &Identity, old: &Identity) {
    draw_behind(new, old);
    assert!(tabs::focus(new), "Windows refused the focus");
}

fn draw_behind(new: &Identity, old: &Identity) {
    tabs::show_behind(new, old);
    let start = Instant::now();
    while !tabs::is_visible(new.window) {
        assert!(start.elapsed() < Duration::from_secs(2), "never shown");
        std::thread::yield_now();
    }
}

/// Keeps only the active window shown.
fn hide(new: &Identity, old: &Identity) {
    draw_behind(new, old);
    assert!(tabs::focus(new), "Windows refused the focus");
    tabs::hide(old);
}

#[test]
fn hiding_and_stacking_compared() {
    let com = Com::start().unwrap();
    let (first, second) = (
        TestWindow::open(&com).unwrap(),
        TestWindow::open(&com).unwrap(),
    );
    second.show_inner_folder().unwrap();
    first.move_to(60, 60).unwrap();
    second.move_to(60, 60).unwrap();
    sleep(Duration::from_millis(500));
    let tabs: [Identity; 2] = [first.identity().unwrap(), second.identity().unwrap()];

    let shortcut = Shortcut::register().unwrap();

    // What each tab looks like when finished.
    let pictures = Tabs::new([0, 1].map(|i| {
        press(&shortcut);
        hide(&tabs[i], &tabs[1 - i]);
        sleep(Duration::from_millis(1200));
        let front = window_at(400, 300);
        let other = front == tabs[1 - i].window;
        assert!(
            front == tabs[i].window,
            "tab {i} is not in front (the other tab is: {other})"
        );
        look()
    }));

    let run = |switch: fn(&Identity, &Identity)| -> Vec<Timing> {
        // The second tab is in front at the start, and again after an even number of switches.
        (0..SWITCHES)
            .map(|n| {
                let (new, old) = (n % 2, 1 - n % 2);
                press(&shortcut);
                time(&pictures, new, || switch(&tabs[new], &tabs[old]))
            })
            .collect()
    };
    let hiding = run(hide);
    report("hiding", &hiding);
    let stacking = run(stack);
    report("stacking", &stacking);
    tabs.iter().for_each(tabs::show);
}
