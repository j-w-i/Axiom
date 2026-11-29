//! The tests of `axiom-spawn`, as one program: one link, not one for each file.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;
mod contained;
mod harness;
mod linux;
mod macos;
mod only_path;
mod tree;
