//! Subset of the CPython module `decimal` that zxcvbn-python 4.5.0 uses (`scoring.py:most_guessable_match_sequence`,
//! `estimate_guesses`, `repeat_guesses`; `time_estimates.py:estimate_attack_times`, `float_to_decimal`,
//! `display_time`).
//!
//! Python's default context (`decimal.DefaultContext`): precision 28 digits, `ROUND_HALF_EVEN`. Construction from int
//! and float is exact (`Decimal(10**128)`, `Decimal(0.1)` = the full binary expansion); only results of operations
//! (`*`, `+`, `/`) are rounded to 28 digits, operands are not (General Decimal Arithmetic). Values here are always >=
//! 0, so the sign is not modelled. Canonical representation (coefficient without trailing zeros): comparison,
//! `float(Decimal)` (`float(str(d))`, correctly rounded), and `round(Decimal)` only depend on the value, not on the
//! ideal exponent.

use std::cmp::Ordering;

const BASE: u64 = 1_000_000_000;
/// `decimal.DefaultContext.prec`.
pub const PREC: usize = 28;

/// Unsigned integer of arbitrary precision, limbs in base 10^9, little-endian, without zero limbs at the end.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) struct BigU(Vec<u32>);

impl BigU {
    pub(crate) fn from_u64(mut v: u64) -> Self {
        let mut limbs = Vec::new();
        while v > 0 {
            limbs.push((v % BASE) as u32);
            v /= BASE;
        }
        BigU(limbs)
    }

    fn trim(&mut self) {
        while self.0.last() == Some(&0) {
            self.0.pop();
        }
    }

    pub(crate) fn is_zero(&self) -> bool {
        self.0.is_empty()
    }

    fn mul_small(&mut self, m: u64) {
        debug_assert!(m < (1 << 32));
        let mut carry = 0u64;
        for limb in &mut self.0 {
            let cur = u64::from(*limb) * m + carry;
            *limb = (cur % BASE) as u32;
            carry = cur / BASE;
        }
        while carry > 0 {
            self.0.push((carry % BASE) as u32);
            carry /= BASE;
        }
        self.trim();
    }

    fn add_small(&mut self, a: u64) {
        let mut carry = a;
        for limb in &mut self.0 {
            if carry == 0 {
                break;
            }
            let cur = u64::from(*limb) + carry;
            *limb = (cur % BASE) as u32;
            carry = cur / BASE;
        }
        while carry > 0 {
            self.0.push((carry % BASE) as u32);
            carry /= BASE;
        }
    }

    pub(crate) fn mul(&self, o: &BigU) -> BigU {
        if self.is_zero() || o.is_zero() {
            return BigU::default();
        }
        let mut res = vec![0u64; self.0.len() + o.0.len() + 1];
        for (i, &a) in self.0.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in o.0.iter().enumerate() {
                let cur = res[i + j] + u64::from(a) * u64::from(b) + carry;
                res[i + j] = cur % BASE;
                carry = cur / BASE;
            }
            let mut k = i + o.0.len();
            while carry > 0 {
                let cur = res[k] + carry;
                res[k] = cur % BASE;
                carry = cur / BASE;
                k += 1;
            }
        }
        let mut out = BigU(res.into_iter().map(|x| x as u32).collect());
        out.trim();
        out
    }

    pub(crate) fn add(&self, o: &BigU) -> BigU {
        let n = self.0.len().max(o.0.len());
        let mut out = Vec::with_capacity(n + 1);
        let mut carry = 0u64;
        for i in 0..n {
            let a = u64::from(self.0.get(i).copied().unwrap_or(0));
            let b = u64::from(o.0.get(i).copied().unwrap_or(0));
            let cur = a + b + carry;
            out.push((cur % BASE) as u32);
            carry = cur / BASE;
        }
        if carry > 0 {
            out.push(carry as u32);
        }
        let mut r = BigU(out);
        r.trim();
        r
    }

    /// `self - o`, requires `self >= o`.
    fn sub(&self, o: &BigU) -> BigU {
        let mut out = Vec::with_capacity(self.0.len());
        let mut borrow = 0i64;
        for (i, &a) in self.0.iter().enumerate() {
            let mut cur = i64::from(a) - i64::from(o.0.get(i).copied().unwrap_or(0)) - borrow;
            if cur < 0 {
                cur += BASE as i64;
                borrow = 1;
            } else {
                borrow = 0;
            }
            out.push(cur as u32);
        }
        let mut r = BigU(out);
        r.trim();
        r
    }

    pub(crate) fn cmp(&self, o: &BigU) -> Ordering {
        if self.0.len() != o.0.len() {
            return self.0.len().cmp(&o.0.len());
        }
        for i in (0..self.0.len()).rev() {
            match self.0[i].cmp(&o.0[i]) {
                Ordering::Equal => continue,
                ord => return ord,
            }
        }
        Ordering::Equal
    }

    /// `(self // d, self % d)` for `d < 2^32`.
    fn divmod_small(&self, d: u64) -> (BigU, u64) {
        let mut q = vec![0u32; self.0.len()];
        let mut rem = 0u64;
        for i in (0..self.0.len()).rev() {
            let cur = rem * BASE + u64::from(self.0[i]);
            q[i] = (cur / d) as u32;
            rem = cur % d;
        }
        let mut qb = BigU(q);
        qb.trim();
        (qb, rem)
    }

    /// Number of decimal digits (0 for zero).
    pub(crate) fn digits(&self) -> usize {
        match self.0.last() {
            None => 0,
            Some(&top) => (self.0.len() - 1) * 9 + top.to_string().len(),
        }
    }

    pub(crate) fn mul_pow10(&self, n: usize) -> BigU {
        if self.is_zero() {
            return BigU::default();
        }
        let mut limbs = vec![0u32; n / 9];
        limbs.extend_from_slice(&self.0);
        let mut r = BigU(limbs);
        r.mul_small(10u64.pow((n % 9) as u32));
        r
    }

    /// `(self // 10^n, self % 10^n)`.
    fn divmod_pow10(&self, n: usize) -> (BigU, BigU) {
        let k = (n / 9).min(self.0.len());
        let mut low = BigU(self.0[..k].to_vec());
        let high = BigU(self.0[k..].to_vec());
        if n / 9 > self.0.len() {
            let mut whole = self.clone();
            whole.trim();
            return (BigU::default(), whole);
        }
        let (q, r0) = high.divmod_small(10u64.pow((n % 9) as u32));
        if r0 > 0 {
            low.0.resize(k, 0);
            low.0.push(r0 as u32);
        }
        low.trim();
        (q, low)
    }

    fn is_odd(&self) -> bool {
        self.0.first().is_some_and(|l| l % 2 == 1)
    }

    /// Drop trailing decimal zeros; return how many.
    fn strip_trailing_zeros(&mut self) -> usize {
        if self.is_zero() {
            return 0;
        }
        let mut count = 0;
        while self.0.first() == Some(&0) {
            self.0.remove(0);
            count += 9;
        }
        loop {
            let (q, r) = self.divmod_small(10);
            if r != 0 {
                break;
            }
            *self = q;
            count += 1;
        }
        count
    }

    pub(crate) fn to_decimal_string(&self) -> String {
        match self.0.split_last() {
            None => "0".into(),
            Some((top, rest)) => {
                let mut s = top.to_string();
                for limb in rest.iter().rev() {
                    s.push_str(&format!("{limb:09}"));
                }
                s
            }
        }
    }

    /// `floor(self / d)` and whether the remainder is non-zero (decimal long division; `d` is not zero).
    fn div_rem_flag(&self, d: &BigU) -> (BigU, bool) {
        let digits = self.to_decimal_string();
        let mut rem = BigU::default();
        let mut q = BigU::default();
        for b in digits.bytes() {
            rem.mul_small(10);
            rem.add_small(u64::from(b - b'0'));
            let mut count = 0u64;
            while rem.cmp(d) != Ordering::Less {
                rem = rem.sub(d);
                count += 1;
            }
            q.mul_small(10);
            q.add_small(count);
        }
        (q, !rem.is_zero())
    }
}

/// A non-negative `decimal.Decimal` value: `coef * 10^exp`, canonical.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dec {
    coef: BigU,
    exp: i64,
}

impl Dec {
    fn canon(mut coef: BigU, exp: i64) -> Dec {
        if coef.is_zero() {
            return Dec { coef, exp: 0 };
        }
        let z = coef.strip_trailing_zeros();
        Dec {
            coef,
            exp: exp + z as i64,
        }
    }

    /// `Decimal(int)` (exact).
    pub fn from_u64(v: u64) -> Dec {
        Dec::canon(BigU::from_u64(v), 0)
    }

    /// Exact multiplication by a small int without the context (builds `math.factorial(l)` as `Decimal(int)`).
    pub(crate) fn mul_exact_small(&self, v: u32) -> Dec {
        let mut c = self.coef.clone();
        c.mul_small(u64::from(v));
        Dec::canon(c, self.exp)
    }

    /// `Decimal(10**n)` (exact).
    pub fn pow10(n: u32) -> Dec {
        Dec {
            coef: BigU::from_u64(1),
            exp: i64::from(n),
        }
    }

    /// `Decimal(float)` and `time_estimates.py:float_to_decimal`: exact decimal expansion of a finite float >= 0.
    pub fn from_f64(f: f64) -> Dec {
        if !f.is_finite() || f <= 0.0 {
            return Dec::from_u64(0);
        }
        let bits = f.to_bits();
        let biased = ((bits >> 52) & 0x7ff) as i64;
        let frac = bits & ((1u64 << 52) - 1);
        let (mut m, mut e) = if biased == 0 {
            (frac, -1074i64)
        } else {
            (frac | (1u64 << 52), biased - 1075)
        };
        while m % 2 == 0 && m > 0 {
            m /= 2;
            e += 1;
        }
        let mut coef = BigU::from_u64(m);
        if e >= 0 {
            let mut left = e;
            while left > 0 {
                let step = left.min(30);
                coef.mul_small(1u64 << step);
                left -= step;
            }
            Dec::canon(coef, 0)
        } else {
            // m / 2^k = m * 5^k / 10^k
            let mut left = -e;
            while left > 0 {
                let step = left.min(13);
                coef.mul_small(5u64.pow(step as u32));
                left -= step;
            }
            Dec::canon(coef, e)
        }
    }

    /// Round `coef * 10^exp` to [`PREC`] digits (`ROUND_HALF_EVEN`); `sticky` = there is a non-zero rest below the
    /// last digit of `coef` (inexact division).
    fn round(coef: BigU, exp: i64, sticky: bool) -> Dec {
        let d = coef.digits();
        if d <= PREC {
            debug_assert!(!sticky, "division always yields > PREC digits");
            return Dec::canon(coef, exp);
        }
        let drop = d - PREC;
        let (mut q, r) = coef.divmod_pow10(drop);
        let half = BigU::from_u64(5).mul_pow10(drop - 1);
        let up = match r.cmp(&half) {
            Ordering::Greater => true,
            Ordering::Less => false,
            Ordering::Equal => sticky || q.is_odd(),
        };
        if up {
            q.add_small(1);
        }
        Dec::canon(q, exp + drop as i64)
    }

    /// `Decimal.__mul__` (rounded to the context).
    pub fn mul(&self, o: &Dec) -> Dec {
        Dec::round(self.coef.mul(&o.coef), self.exp + o.exp, false)
    }

    /// `Decimal.__add__` (rounded to the context).
    pub fn add(&self, o: &Dec) -> Dec {
        if self.coef.is_zero() {
            return Dec::round(o.coef.clone(), o.exp, false);
        }
        if o.coef.is_zero() {
            return Dec::round(self.coef.clone(), self.exp, false);
        }
        let m = self.exp.min(o.exp);
        let a = self.coef.mul_pow10((self.exp - m) as usize);
        let b = o.coef.mul_pow10((o.exp - m) as usize);
        Dec::round(a.add(&b), m, false)
    }

    /// `Decimal.__truediv__` (rounded to the context); the divisor is not zero.
    pub fn div(&self, o: &Dec) -> Dec {
        if self.coef.is_zero() || o.coef.is_zero() {
            return Dec::from_u64(0);
        }
        let d1 = self.coef.digits() as i64;
        let d2 = o.coef.digits() as i64;
        let shift = (PREC as i64 + 1 + d2 - d1).max(0);
        let num = self.coef.mul_pow10(shift as usize);
        let (q, sticky) = num.div_rem_flag(&o.coef);
        Dec::round(q, self.exp - o.exp - shift, sticky)
    }

    /// Adjusted exponent (position of the most significant digit).
    fn adjusted(&self) -> i64 {
        self.exp + self.coef.digits() as i64 - 1
    }

    /// Exact value comparison (`Decimal.__lt__` and the like, also against int and float).
    pub fn cmp_value(&self, o: &Dec) -> Ordering {
        match (self.coef.is_zero(), o.coef.is_zero()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        match self.adjusted().cmp(&o.adjusted()) {
            Ordering::Equal => {}
            ord => return ord,
        }
        let m = self.exp.min(o.exp);
        let a = self.coef.mul_pow10((self.exp - m) as usize);
        let b = o.coef.mul_pow10((o.exp - m) as usize);
        a.cmp(&b)
    }

    /// `float(Decimal)` = `float(str(d))`: correctly rounded.
    pub fn to_f64(&self) -> f64 {
        format!("{}e{}", self.coef.to_decimal_string(), self.exp)
            .parse::<f64>()
            .unwrap_or(f64::INFINITY)
    }

    /// `round(Decimal)` without `ndigits` = `int(self._rescale(0, ROUND_HALF_EVEN))`; used by `display_time` for
    /// values < 100.
    pub fn round_half_even(&self) -> u64 {
        if self.exp >= 0 {
            let v = self.coef.mul_pow10(self.exp as usize);
            return v.to_decimal_string().parse().unwrap_or(u64::MAX);
        }
        let (mut q, r) = self.coef.divmod_pow10((-self.exp) as usize);
        let half = BigU::from_u64(5).mul_pow10((-self.exp - 1) as usize);
        let up = match r.cmp(&half) {
            Ordering::Greater => true,
            Ordering::Less => false,
            Ordering::Equal => q.is_odd(),
        };
        if up {
            q.add_small(1);
        }
        q.to_decimal_string().parse().unwrap_or(u64::MAX)
    }

    /// Scientific text for diagnosis (`<coef>E<exp>`).
    pub fn to_sci(&self) -> String {
        format!("{}E{}", self.coef.to_decimal_string(), self.exp)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn d(s: &str) -> Dec {
        // "<digits>" or "<digits>e<exp>"
        let (c, e) = s.split_once('e').unwrap_or((s, "0"));
        let mut coef = BigU::default();
        for b in c.bytes() {
            coef.mul_small(10);
            coef.add_small(u64::from(b - b'0'));
        }
        Dec::canon(coef, e.parse().unwrap())
    }

    #[test]
    fn biguint_basics() {
        let a = BigU::from_u64(999_999_999_999);
        let b = BigU::from_u64(1_000_000_007);
        assert_eq!(a.mul(&b).to_decimal_string(), "1000000006998999999993");
        let p30 = BigU::from_u64(1).mul_pow10(30);
        assert_eq!(p30.to_decimal_string(), format!("1{}", "0".repeat(30)));
        assert_eq!(p30.digits(), 31);
        let (q, r) = BigU::from_u64(123_456_789_012).divmod_pow10(4);
        assert_eq!(
            (q.to_decimal_string(), r.to_decimal_string()),
            ("12345678".into(), "9012".into())
        );
        let (q, rem) = BigU::from_u64(100).div_rem_flag(&BigU::from_u64(7));
        assert_eq!((q.to_decimal_string(), rem), ("14".into(), true));
    }

    /// `Decimal(0.1)` = 0.1000000000000000055511151231257827021181583404541015625 (CPython).
    #[test]
    fn from_float_exact() {
        assert_eq!(
            Dec::from_f64(0.1).to_sci(),
            "1000000000000000055511151231257827021181583404541015625E-55"
        );
        assert_eq!(Dec::from_f64(2.0).to_sci(), "2E0");
        assert_eq!(Dec::from_f64(1e22).to_sci(), "1E22");
        assert_eq!(Dec::from_f64(1.5).to_sci(), "15E-1");
    }

    /// Reference values from CPython 3.14 (`decimal`, default context).
    #[test]
    fn context_28_operations() {
        // Decimal(716) / float_to_decimal(100/3600) = Decimal('25776.00000000000143085543414')
        let q = Dec::from_u64(716).div(&Dec::from_f64(100.0 / 3600.0));
        assert_eq!(q.to_sci(), "2577600000000000143085543414E-23");
        assert_eq!(q.to_f64(), 25776.0);
        // Decimal(2) / Decimal(3) = 0.6666666666666666666666666667
        assert_eq!(
            Dec::from_u64(2).div(&Dec::from_u64(3)).to_sci(),
            "6666666666666666666666666667E-28"
        );
        // half-even rounding in multiplication: 12345678901234567890123456785 (29 digits) -> ...678 (even)
        let x = d("2469135780246913578024691357").mul(&d("5"));
        assert_eq!(x.to_sci(), "1234567890123456789012345678E1");
        let y = d("2469135780246913578024691359").mul(&d("5"));
        assert_eq!(y.to_sci(), "123456789012345678901234568E2");
        // addition with a much smaller int
        assert_eq!(d("1e100").add(&d("1")).to_sci(), "1E100");
        assert_eq!(d("123").add(&d("1e4")).to_sci(), "10123E0");
    }

    #[test]
    fn compare_and_round() {
        assert_eq!(d("1005").cmp_value(&d("1004999e-3")), Ordering::Greater);
        assert_eq!(d("1e3").cmp_value(&d("1000")), Ordering::Equal);
        assert_eq!(d("25e-1").round_half_even(), 2);
        assert_eq!(d("35e-1").round_half_even(), 4);
        assert_eq!(d("2500001e-6").round_half_even(), 3);
        assert_eq!(d("7").round_half_even(), 7);
    }
}
