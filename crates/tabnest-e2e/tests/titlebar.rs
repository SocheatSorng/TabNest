//! Checks where Explorer's title bar is free. Opens real Explorer windows. Ask the owner before
//! running this.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in the helpers too, a panic is a failed test"
)]

use std::path::Path;
use std::process::Command;
use tabnest_core::explorer::WindowId;
use tabnest_e2e::kit::{TestWindow, wait_for};
use tabnest_win::com::Com;
use tabnest_win::test_hooks::answers_along;
use tabnest_win::titlebar::free_space;

const PICTURES: [&str; 3] = ["1.bmp", "2.bmp", "3.bmp"];

/// The smallest picture there is, so Explorer shows its picture tools.
fn add_pictures(folder: &Path) {
    let mut file = b"BM\x3a\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec();
    file.extend([1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 32, 0]);
    file.extend([0; 28]);
    for name in PICTURES {
        std::fs::write(folder.join(name), &file).unwrap();
    }
}

/// Whether Explorer calls the small buttons a part of the title bar's toolbar, and not empty.
fn buttons_are_known(window: WindowId) -> bool {
    const TOOLBAR: isize = 18;
    answers_along(window, 19)
        .iter()
        .any(|(_, answer)| *answer == TOOLBAR)
}

/// With a picture selected, Explorer calls the small buttons empty. The strip then covered them.
#[test]
fn the_small_buttons_stay_free_with_picture_tools() {
    let com = Com::start().unwrap();
    let plain = TestWindow::open(&com).unwrap();
    let pictures = TestWindow::open_with(&com, |folder| {
        add_pictures(folder);
        let mut explorer = Command::new("explorer.exe");
        explorer.arg("/select,").arg(folder.join(PICTURES[0]));
        explorer.spawn().map(drop)
    })
    .unwrap();
    plain.move_to(60, 60).unwrap();
    pictures.move_to(60, 60).unwrap();

    // The picture tools take a moment to appear.
    let shown = wait_for(|| (!buttons_are_known(pictures.id)).then_some(()));
    let places = [plain.id, pictures.id].map(|w| wait_for(|| free_space(w)));
    for name in PICTURES {
        let _ = std::fs::remove_file(Path::new(&pictures.folder()).join(name));
    }
    println!("free: {places:?}");
    assert!(shown.is_some(), "no picture tools, so this proves nothing");
    assert!(buttons_are_known(plain.id));
    assert!(places[0].is_some_and(|free| free.left >= 90));
    assert_eq!(places[0], places[1]);
}
