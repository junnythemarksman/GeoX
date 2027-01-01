//! Enclose the integral for the exact binary64 coordinates. Endpoints are
//! integers with a common implicit scale. Only the final conversion rounds
//! to nearest. All divisions in the interval calculation have nonnegative
//! operands, so truncation gives a lower bound and adding one an upper bound.
//! The bounded retry may leave an interval crossing a rounding boundary,
//! including at exact ties. Fail closed when the endpoints disagree.

use geox::spatial::Polygon;
use num_bigint::{BigInt, Sign};
use std::sync::LazyLock;

const INPUT_BITS: usize = 1074;

// In units of the smallest subnormal, the normal significand shifts by the
// encoded exponent minus one. Subnormals have no implicit leading bit.
fn integer(x: f64) -> BigInt {
    let bits = x.to_bits();
    let exp = ((bits >> 52) & 2047) as usize;
    let fraction = bits & ((1 << 52) - 1);
    let n = if exp == 0 {
        BigInt::from(fraction)
    } else {
        BigInt::from(fraction | (1 << 52)) << (exp - 1)
    };
    if x.is_sign_negative() {
        -n
    } else {
        n
    }
}

#[derive(Clone, Default)]
struct Bounds {
    lo: BigInt,
    hi: BigInt,
}

impl Bounds {
    fn add(&mut self, term: &Self, subtract: bool) {
        if subtract {
            self.lo -= &term.hi;
            self.hi -= &term.lo;
        } else {
            self.lo += &term.lo;
            self.hi += &term.hi;
        }
    }

    // Both intervals are nonnegative. Retain all fractional bits.
    fn product(&self, rhs: &Self) -> Self {
        Self {
            lo: &self.lo * &rhs.lo,
            hi: &self.hi * &rhs.hi,
        }
    }

    fn scale(&self, factor: &BigInt) -> Self {
        debug_assert!(factor.sign() != Sign::Minus);
        Self {
            lo: &self.lo * factor,
            hi: &self.hi * factor,
        }
    }

    fn divide(self, divisor: u64, shift: usize) -> Self {
        debug_assert!(self.lo.sign() != Sign::Minus);
        Self {
            lo: (self.lo >> shift) / divisor,
            hi: (self.hi >> shift) / divisor + 1,
        }
    }
}

// atan(1/d) = sum (-1)^k / ((2k+1) d^(2k+1)), d >= 5. When the
// denominator exceeds the scale, the entire alternating tail has the
// next term's sign and magnitude at most one unit.
fn atan_reciprocal(unit: &BigInt, d: u32) -> Bounds {
    let mut sum = Bounds::default();
    let mut power = BigInt::from(d);
    let mut k = 0u32;
    loop {
        let denominator = &power * (2 * k + 1);
        let lo = unit / denominator;
        let done = lo == BigInt::ZERO;
        let hi = &lo + 1;
        sum.add(&Bounds { lo, hi }, k % 2 == 1);
        if done {
            return sum;
        }
        power *= d * d;
        k += 1;
    }
}

struct Precision {
    bits: usize,
    unit: BigInt,
    pi: Bounds,
    metres: Bounds,
}

impl Precision {
    fn new(bits: usize) -> Self {
        let unit = BigInt::from(1) << bits;
        // Machin's formula. tan(4 atan(1/5)) = 120/119, subtracting
        // atan(1/239) gives tangent 1 and the angle is in (0, pi/2).
        let mut pi = atan_reciprocal(&unit, 5).scale(&16.into());
        pi.add(&atan_reciprocal(&unit, 239).scale(&4.into()), true);
        // R² pi / 180, with the specified decimal R = 31855044 / 5.
        let metres = pi.scale(&31_855_044u64.pow(2).into()).divide(4500, 0);
        Self {
            bits,
            unit,
            pi,
            metres,
        }
    }

    // x = |latitude sum or difference| pi / 360, so 0 <= x <= pi/2.
    // Evaluate sinc(x) or sin(x) = x sinc(x), both nonnegative.
    fn trig(&self, degrees: &BigInt, sine: bool) -> Bounds {
        let mut term = Bounds {
            lo: self.unit.clone(),
            hi: self.unit.clone(),
        };
        if degrees == &BigInt::ZERO {
            return if sine { Bounds::default() } else { term };
        }
        let x = self.pi.scale(degrees).divide(360, INPUT_BITS);
        let square = x.product(&x);
        let mut sum = term.clone();
        for k in 1..=128u64 {
            // Term magnitude x^(2k)/(2k+1)! decreases since x² < 4 < 6.
            // At either stop, enclose the whole remaining alternating tail
            // between zero and this term, with its sign. Accuracy may affect
            // acceptance, never the validity of the enclosure.
            term = term
                .product(&square)
                .divide(2 * k * (2 * k + 1), 2 * self.bits);
            let done = term.hi <= BigInt::from(1) || k == 128;
            if done {
                term.lo = BigInt::ZERO;
            }
            sum.add(&term, k % 2 == 1);
            if done {
                break;
            }
        }
        sum.lo = sum.lo.max(BigInt::ZERO);
        if sine {
            x.product(&sum).divide(1, self.bits)
        } else {
            sum
        }
    }

    // Linear longitude/latitude edges integrate to delta longitude times
    // sin(midpoint) sinc(half difference). All edges have INPUT_BITS + 2p
    // fractional bits, so summing endpoints loses nothing, in any order.
    fn ring(&self, ring: &[[f64; 2]]) -> Bounds {
        let mut sum = Bounds::default();
        for edge in ring.windows(2) {
            let [x, y] = edge[0];
            let [u, v] = edge[1];
            let dx = integer(u) - integer(x);
            let (a, b) = (integer(y), integer(v));
            let midpoint = &a + &b;
            if dx == BigInt::ZERO || midpoint == BigInt::ZERO {
                continue;
            }
            let negative = dx.sign() != midpoint.sign();
            let sin = self.trig(&BigInt::from(midpoint.into_parts().1), true);
            let sinc = self.trig(&BigInt::from((b - a).into_parts().1), false);
            sum.add(
                &sin.product(&sinc).scale(&BigInt::from(dx.into_parts().1)),
                negative,
            );
        }
        // Take the image under absolute value, even when the sign of a
        // tiny hole is unresolved. GEOS has already validated every ring.
        match (sum.lo.sign(), sum.hi.sign()) {
            (Sign::Plus, _) => sum,
            (_, Sign::Minus) => Bounds {
                lo: -sum.hi,
                hi: -sum.lo,
            },
            _ => Bounds {
                lo: BigInt::ZERO,
                hi: sum.hi.max(-sum.lo),
            },
        }
    }

    fn measure(&self, parts: &[Polygon]) -> Option<f64> {
        let mut total = Bounds::default();
        for part in parts {
            let (shell, holes) = part.split_first()?;
            let mut net = self.ring(shell);
            for hole in holes {
                net.add(&self.ring(hole), true);
            }
            if net.lo.sign() != Sign::Plus {
                return None;
            }
            total.add(&net, false);
        }
        let area = total.product(&self.metres);
        let bits = INPUT_BITS + 3 * self.bits;
        let lo = normal(&area.lo, bits)?;
        let hi = normal(&area.hi, bits)?;
        (lo == hi).then_some(lo)
    }
}

// Round n * 2^-bits to nearest, ties to even. Reject values below 2^-1022
// before rounding. Adding the rounded 53-bit significand to the exponent
// field one below the target incorporates the hidden bit and any carry.
fn normal(n: &BigInt, bits: usize) -> Option<f64> {
    debug_assert!(bits > INPUT_BITS);
    if n.sign() != Sign::Plus || n.bits() as usize <= bits - 1022 {
        return None;
    }
    let drop = n.bits() as usize - 53;
    let mut significand = u64::try_from(n >> drop).ok()?;
    let half = (drop - 1) as u64;
    if n.bit(half) && (significand % 2 == 1 || n.trailing_zeros()? < half) {
        significand += 1;
    }
    let exponent = (drop + INPUT_BITS - bits) as u64;
    if exponent >= 2046 {
        return None;
    }
    let result = f64::from_bits((exponent << 52) + significand);
    result.is_normal().then_some(result)
}

pub(super) fn measure(parts: &[Polygon]) -> Result<f64, String> {
    static FAST: LazyLock<Precision> = LazyLock::new(|| Precision::new(160));
    static WIDE: LazyLock<Precision> = LazyLock::new(|| Precision::new(1280));
    FAST.measure(parts)
        .or_else(|| WIDE.measure(parts))
        .ok_or_else(|| "cannot certify spherical area".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rectangle(x: f64, y: f64, w: f64, h: f64) -> Vec<[f64; 2]> {
        vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]]
    }

    #[test]
    fn endpoints_round_once() {
        let bits = INPUT_BITS + 3;
        let one = BigInt::from(1) << bits;
        let half = &one >> 53usize;
        assert_eq!(normal(&(&one + &half), bits), Some(1.));
        assert_eq!(normal(&(&one + &half + 1), bits), Some(1_f64.next_up()));
        assert_eq!(
            normal(&(&one + &half * 3), bits),
            Some(1_f64.next_up().next_up())
        );
        assert_eq!(normal(&(&one * 2 - &half), bits), Some(2.));
        let min = &one >> 1022usize;
        assert_eq!(normal(&min, bits), Some(f64::MIN_POSITIVE));
        assert_eq!(normal(&(min - 1), bits), None);
        assert_eq!(normal(&(integer(f64::MAX) << 3usize), bits), Some(f64::MAX));
        assert_eq!(normal(&(one << 1024usize), bits), None);
    }

    // mpmath, 800 decimal digits, exact binary64 inputs and R = 31855044/5.
    // Independent edge mean (cos(a)-cos(b))/(b-a), sin(a) for equal angles.
    #[test]
    fn underflow_and_extreme_latitude() {
        for (w, h, expected) in [
            (1., 1., 0x4207077af00970bd),
            (179., 1.05e-320, 0x0010b56f0523b6ce),
            (1e-319, 89., 0x0029776908683d55),
            (1., 1.79959e-318, 0x001000007bbd0d95),
        ] {
            let polygon = vec![rectangle(0., 0., w, h)];
            assert_eq!(measure(&[polygon]).unwrap().to_bits(), expected);
        }
        for (w, h) in [(1., 1.799585e-318), (2e-322, 1.), (1e-180, 1e-180)] {
            assert!(measure(&[vec![rectangle(0., 0., w, h)]]).is_err());
        }
        let step = 2_f64.powi(-46);
        for sign in [-1., 1.] {
            let strip = rectangle(0., sign * (90. - step), 1., -sign * step);
            assert_eq!(
                measure(&[vec![strip]]).unwrap().to_bits(),
                0x3bf34b3c99e1b3a1
            );
        }
    }

    #[test]
    fn exact_halfway_case_remains_uncertified() {
        // For a triangle with base w degrees on the equator and apex at
        // 60 degrees, cos(60°) = 1/2 gives area R² w / 120. At this width
        // that is 9196115943442545 / 256, exactly halfway between normals.
        let w = 106.201171875_f64;
        let triangle = |x| vec![vec![[0., 0.], [w / 2., 60.], [x, 0.], [0., 0.]]];
        assert!(measure(&[triangle(w)]).is_err());
        let below = measure(&[triangle(w.next_down())]).unwrap();
        let above = measure(&[triangle(w.next_up())]).unwrap();
        assert_eq!(below.to_bits(), 0x42c055e8cc0fa438);
        assert_eq!(above, below.next_up());
    }

    #[test]
    fn uncertain_ring_sign_encloses_both_windings() {
        let fast = Precision::new(160);
        let shell = rectangle(-1., -1., 2., 2.);
        let mut hole = rectangle(-0.5, 0., 1., 1e-318);
        let expected = fast.measure(&[vec![shell.clone()]]).unwrap();
        for _ in 0..2 {
            let bounds = fast.ring(&hole);
            assert_eq!(bounds.lo, BigInt::ZERO);
            assert!(bounds.hi > BigInt::ZERO);
            assert_eq!(
                fast.measure(&[vec![shell.clone(), hole.clone()]]),
                Some(expected)
            );
            assert_eq!(fast.measure(&[vec![hole.clone()]]), None);
            hole.reverse();
        }
        // A net area that might be zero must fail even alongside a large part.
        let other = vec![rectangle(2., 2., 1., 1.)];
        assert!(measure(&[other, vec![shell.clone(), shell]]).is_err());
    }

    #[test]
    fn signed_edges_and_cancellation() {
        for (mut vertices, expected) in [
            (
                [[0., 0.], [1., 89.], [1., 89_f64.next_up()]],
                0x3f05c8912d50c3ca,
            ),
            ([[-56., -89.], [76., -85.], [99., 89.]], 0x42d524c994a6e655),
        ] {
            for _ in 0..2 {
                for _ in 0..3 {
                    let mut ring = vertices.to_vec();
                    ring.push(vertices[0]);
                    assert_eq!(measure(&[vec![ring]]).unwrap().to_bits(), expected);
                    vertices.rotate_left(1);
                }
                vertices.reverse();
            }
        }
        for (power, expected) in [
            (27, 0x40770767c538df26),
            (28, 0x40670767c6a950d9),
            (53, 0x3ed70767c819c28b),
        ] {
            let t = 2_f64.powi(-power);
            let shell = rectangle(0., 0., 1., 1.);
            let hole = rectangle(t, t, 1. - 2. * t, 1. - 2. * t);
            assert_eq!(measure(&[vec![shell, hole]]).unwrap().to_bits(), expected);
        }
        let mut parts = [
            vec![rectangle(15., 40., 8., 10.), rectangle(16., 42., 2., 4.)],
            vec![vec![[30., 40.], [40., 40.], [30., 55.], [30., 40.]]],
        ];
        assert_eq!(measure(&parts).unwrap().to_bits(), 0x4272a76bb99db109);
        parts[0][1].reverse();
        parts.reverse();
        assert_eq!(measure(&parts).unwrap().to_bits(), 0x4272a76bb99db109);
    }
}
