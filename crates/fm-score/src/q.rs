/// A duration or a position in quarter notes, exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Q {
    n: i64,
    d: i64,
}

pub fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 {
        a.saturating_abs()
    } else {
        gcd(b, a.wrapping_rem(b))
    }
}

impl Default for Q {
    fn default() -> Q {
        Q::ZERO
    }
}

impl Q {
    pub const ZERO: Q = Q { n: 0, d: 1 };
    /// The numerator, in lowest terms (the sign is here).
    pub fn n(self) -> i64 {
        self.n
    }
    /// The denominator, in lowest terms and positive.
    pub fn d(self) -> i64 {
        self.d
    }
    pub fn new(n: i64, d: i64) -> Q {
        if n == i64::MIN || d == i64::MIN {
            return Q::wide(n as i128, d as i128);
        }
        let g = gcd(n, d).max(1);
        let s = if d < 0 { -1 } else { 1 };
        Q {
            n: s * n / g,
            d: s * d / g,
        }
    }
    /// `n / d` worked out wide: exact where it fits, else the nearest that does (both halved
    /// until they fit, which no score's lengths come near). Nothing overflows.
    fn wide(n: i128, d: i128) -> Q {
        fn gcd128(a: i128, b: i128) -> i128 {
            let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
            while b != 0 {
                (a, b) = (b, a % b);
            }
            a.min(i128::MAX as u128) as i128
        }
        let g = gcd128(n, d).max(1);
        let s = if d < 0 { -1 } else { 1 };
        let (mut n, mut d) = (n / g * s, d / g * s);
        let fits = |v: i128| v > i64::MIN as i128 && v <= i64::MAX as i128;
        while !fits(n) || !fits(d) {
            n /= 2;
            d = (d / 2).max(1);
        }
        if d == 0 {
            d = 1;
        }
        Q::new(n as i64, d as i64)
    }
    pub fn floor_div(self, o: Q) -> i64 {
        // floor(self / o) for positive o
        let num = self.n as i128 * o.d as i128;
        let den = self.d as i128 * o.n as i128;
        if den == 0 {
            return 0;
        }
        num.div_euclid(den)
            .clamp(i64::MIN as i128, i64::MAX as i128) as i64
    }
    pub fn lt(self, o: Q) -> bool {
        (self.n as i128) * (o.d as i128) < (o.n as i128) * (self.d as i128)
    }
    pub fn le(self, o: Q) -> bool {
        (self.n as i128) * (o.d as i128) <= (o.n as i128) * (self.d as i128)
    }
}

impl std::fmt::Display for Q {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.d == 1 {
            write!(f, "{} quarter(s)", self.n)
        } else {
            write!(f, "{}/{} quarter(s)", self.n, self.d)
        }
    }
}

pub fn lcm(a: i64, b: i64) -> i64 {
    (a / gcd(a, b).max(1)).saturating_mul(b)
}

impl std::ops::Add for Q {
    type Output = Q;
    fn add(self, o: Q) -> Q {
        let a = self.n.checked_mul(o.d);
        let b = o.n.checked_mul(self.d);
        match (
            a.zip(b).and_then(|(a, b)| a.checked_add(b)),
            self.d.checked_mul(o.d),
        ) {
            (Some(n), Some(d)) => Q::new(n, d),
            _ => Q::wide(
                self.n as i128 * o.d as i128 + o.n as i128 * self.d as i128,
                self.d as i128 * o.d as i128,
            ),
        }
    }
}

impl std::ops::Mul for Q {
    type Output = Q;
    fn mul(self, o: Q) -> Q {
        match (self.n.checked_mul(o.n), self.d.checked_mul(o.d)) {
            (Some(n), Some(d)) => Q::new(n, d),
            _ => Q::wide(self.n as i128 * o.n as i128, self.d as i128 * o.d as i128),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Q;

    #[test]
    fn lengths_past_what_i64_holds_never_overflow() {
        let big = Q::new(i64::MAX - 1, 1);
        let tiny = Q::new(1, i64::MAX - 2);
        let _ = big + big;
        let _ = big * big;
        let _ = tiny + tiny;
        let _ = tiny * tiny;
        let _ = big + tiny;
        assert!(tiny.lt(big) && big.le(big));
        let _ = Q::new(i64::MIN, -1);
        let _ = Q::new(3, i64::MIN);
        assert_eq!(big.floor_div(tiny), i64::MAX);
        assert_eq!(super::lcm(i64::MAX, i64::MAX - 1), i64::MAX);
        // (exact where it fits)
        assert_eq!(Q::new(1, 3) + Q::new(1, 6), Q::new(1, 2));
        assert_eq!(Q::new(2, 3) * Q::new(3, 4), Q::new(1, 2));
    }
}
