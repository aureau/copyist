//! The score model (`docs/design/score-model.md`): a score as typed data, with `.fmn` text as
//! one way to say it and MusicXML as one way to write it.
//!
//! It holds the types of [`model`], and now also the `.fmn` parser and the pairing of each
//! bar ([`fmn`]), what is worked out from a score, a bar at a time ([`derive`]), and the
//! MusicXML writer ([`musicxml`]). `fm-transcribe` is a face over them. [`said::dump`] is a score's said layer
//! as text, to compare two scores by.

pub mod derive;
pub mod fill;
pub mod fmn;
pub mod model;
pub mod musicxml;
pub mod ops;
mod q;
pub mod refusal;
pub mod said;
pub mod sound;
mod tables;

pub use q::{gcd, lcm, Q};

/// Everything the crate's modules share, for `use crate::all::*;`.
mod all {
    pub(crate) use crate::derive::*;
    pub(crate) use crate::fmn::parse::*;
    pub(crate) use crate::fmn::place::*;
    pub(crate) use crate::model::*;
    pub(crate) use crate::musicxml::*;
    pub(crate) use crate::q::*;
    pub(crate) use crate::tables::*;
    pub(crate) use std::fmt::Write as _;
    pub(crate) use std::ops::{Add as _, Mul as _};
}
