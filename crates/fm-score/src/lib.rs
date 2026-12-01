//! The score model (`docs/design/score-model.md`): a score as typed data, with `.fmn` text as
//! one way to say it and MusicXML as one way to write it.
//!
//! So far it holds what the `.fmn` compiler (`fm-transcribe`) parses a text into: the types of
//! [`model`], as that compiler has always held them, now public and in a crate of their own.
//! The parser, the placing of each bar and the MusicXML writer are still `fm-transcribe`'s.

pub mod model;
mod q;

pub use q::{gcd, lcm, Q};
