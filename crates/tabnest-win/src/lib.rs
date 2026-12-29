//! Every Windows API call `TabNest` makes. All unsafe code in the project lives here.
#![cfg(windows)]
#![deny(unsafe_op_in_unsafe_fn)]

pub mod version;
