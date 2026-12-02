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

/// `v.sort_by(cmp)`, the same order to the element (a stable sort), through one instantiation of
/// the standard sort for the whole crate: each `sort_by` with a closure of its own is the sort
/// compiled anew (some 4 KB of wasm a place). The order is found over the elements' places
/// ([`sorted_places`], not generic) and the elements moved into it by swaps.
pub(crate) fn sort_stable<T>(v: &mut [T], cmp: impl Fn(&T, &T) -> std::cmp::Ordering) {
    let order = sorted_places(v.len(), &|a, b| cmp(&v[a], &v[b]));
    for (k, src) in cycles(&order) {
        v.swap(k, src);
    }
}

/// The places `0..n` in the order `cmp` puts them, equal ones as they were.
#[inline(never)]
fn sorted_places(n: usize, cmp: &dyn Fn(usize, usize) -> std::cmp::Ordering) -> Vec<usize> {
    let mut places: Vec<usize> = (0..n).collect();
    places.sort_by(|&a, &b| cmp(a, b));
    places
}

/// The swaps that put the element at `order[k]` at `k`, for every `k`: each cycle of the
/// permutation walked from its first place.
#[inline(never)]
fn cycles(order: &[usize]) -> Vec<(usize, usize)> {
    let mut done = vec![false; order.len()];
    let mut swaps = Vec::new();
    for start in 0..order.len() {
        let mut k = start;
        while !done[k] {
            done[k] = true;
            let src = order[k];
            if src == start {
                break;
            }
            swaps.push((k, src));
            k = src;
        }
    }
    swaps
}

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

#[cfg(test)]
mod sort_tests {
    #[test]
    fn sort_stable_is_sort_by() {
        // every permutation of a few keys with repeats, against the standard sort
        let mut seed = 7u64;
        for n in 0..40 {
            for _ in 0..20 {
                let v: Vec<(u8, usize)> = (0..n)
                    .map(|i| {
                        seed = seed
                            .wrapping_mul(6364136223846793005)
                            .wrapping_add(1442695040888963407);
                        ((seed >> 60) as u8, i)
                    })
                    .collect();
                let (mut a, mut b) = (v.clone(), v);
                a.sort_by_key(|x| x.0);
                super::sort_stable(&mut b, |x, y| x.0.cmp(&y.0));
                assert_eq!(a, b);
            }
        }
    }
}
