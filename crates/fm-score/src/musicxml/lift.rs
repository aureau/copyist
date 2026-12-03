//! Emptied: the foreign reader says what `.fmn` says itself (`foreign::say`).
//!
//! `read::read_reporting` still calls [`lift`]; the call and the `mod lift` beside it in
//! `read.rs` go, and this file with them.

use crate::model::Score;

/// Nothing: the foreign reader's score holds no hint `.fmn` says.
pub(super) fn lift(_score: &mut Score) {}
