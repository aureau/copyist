/// A duration or a position in quarter notes, exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Q {
    n: i64,
    d: i64,
}

pub fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 {
        a.abs()
    } else {
        gcd(b, a % b)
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
        let g = gcd(n, d).max(1);
        let s = if d < 0 { -1 } else { 1 };
        Q {
            n: s * n / g,
            d: s * d / g,
        }
    }
    pub fn floor_div(self, o: Q) -> i64 {
        // floor(self / o) for positive o
        let num = self.n * o.d;
        let den = self.d * o.n;
        num.div_euclid(den)
    }
    pub fn lt(self, o: Q) -> bool {
        self.n * o.d < o.n * self.d
    }
    pub fn le(self, o: Q) -> bool {
        self.n * o.d <= o.n * self.d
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
    a / gcd(a, b) * b
}

impl std::ops::Add for Q {
    type Output = Q;
    fn add(self, o: Q) -> Q {
        Q::new(self.n * o.d + o.n * self.d, self.d * o.d)
    }
}

impl std::ops::Mul for Q {
    type Output = Q;
    fn mul(self, o: Q) -> Q {
        Q::new(self.n * o.n, self.d * o.d)
    }
}
