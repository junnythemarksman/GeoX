//! Exact shoelace sum for validated EPSG:3857 polygons.

use geox::registry::{WEB_MERCATOR_MAX_X, WEB_MERCATOR_MAX_Y};
use geox::spatial::{Polygon, MAX_VERTICES};
use std::cmp::Ordering;

// Each binary64 coordinate is an integer times 2^-1074. Include the
// shoelace factor of 1/2 in the unit so even the smallest product is exact.
const SCALE: usize = 2 * 1074 + 1;
const MIN_NORMAL_BIT: usize = SCALE - 1022;

// |coordinate| < 2^25, so a product in integer units is below 2^2198.
// Even adding the absolute values of 2 * 4096 products needs at most
// 2211 bits. This leaves space for the sign in the top radix-2^64 digit.
const _: () = assert!(WEB_MERCATOR_MAX_X < 33554432. && WEB_MERCATOR_MAX_Y < 33554432.);
const _: () = assert!(MAX_VERTICES <= 4096);
const DIGITS: usize = 35;

// Delay carries until the sign is needed. A digit receives at most 8192
// signed 64-bit chunks (or fewer normalized rings/parts), plus a carry
// of magnitude at most 8192. Each intermediate therefore fits in i128.
struct Area([i128; DIGITS]);

impl Area {
    fn product(&mut self, a: f64, b: f64, subtract: bool) {
        // |x| = mantissa * 2^(shift - 1074). Subnormals share the
        // smallest normal exponent and omit the implicit leading one.
        fn decompose(x: f64) -> (u128, usize) {
            let bits = x.to_bits();
            let exponent = ((bits >> 52) & 0x7ff) as usize;
            let fraction = bits & ((1 << 52) - 1);
            let mantissa = fraction | (u64::from(exponent != 0) << 52);
            (u128::from(mantissa), exponent.saturating_sub(1))
        }

        let (m, e) = decompose(a);
        let (n, f) = decompose(b);
        let product = m * n; // at most 106 bits
        let sign = if subtract ^ a.is_sign_negative() ^ b.is_sign_negative() {
            -1
        } else {
            1
        };
        // e + f <= 2092, so the last of these three digits is at most 34.
        let i = (e + f) / 64;
        let shift = (e + f) % 64;
        let low = product << shift;
        self.0[i] += sign * i128::from(low as u64);
        self.0[i + 1] += sign * (low >> 64) as i128;
        if shift != 0 {
            self.0[i + 2] += sign * (product >> (128 - shift)) as i128;
        }
    }

    fn normalize(&mut self) -> Ordering {
        // Arithmetic right shift rounds toward -infinity, leaving every
        // digit except the highest in [0, 2^64) even for negative sums.
        for i in 0..DIGITS - 1 {
            self.0[i + 1] += self.0[i] >> 64;
            self.0[i] &= i128::from(u64::MAX);
        }
        self.0.iter().rev().find(|&&d| d != 0).unwrap_or(&0).cmp(&0)
    }

    fn add(&mut self, other: &Self, subtract: bool) {
        for (a, &b) in self.0.iter_mut().zip(&other.0) {
            *a += if subtract { -b } else { b };
        }
    }

    // Round a normalized positive sum once, to nearest with ties to even.
    fn rounded(&self) -> Option<f64> {
        let top = self.0.iter().rposition(|&d| d != 0)?;
        let high = 64 * top + 63 - (self.0[top] as u64).leading_zeros() as usize;
        // Apply the normal-range check to the exact value before rounding.
        let exponent = high.checked_sub(MIN_NORMAL_BIT)?;
        let guard = high - 53;
        let i = guard / 64;
        let shift = guard % 64;
        // Two adjacent digits cover the significand and guard bit.
        // high <= 2210 implies i <= 33.
        let pair = self.0[i] as u128 | ((self.0[i + 1] as u128) << 64);
        let bits = (pair >> shift) as u64;
        let sticky = pair & ((1 << shift) - 1) != 0 || self.0[..i].iter().any(|&d| d != 0);
        let up = bits & 1 != 0 && (sticky || bits & 2 != 0);
        // The leading significand bit adds one to the exponent, giving
        // the binary64 bias. Rounding may carry into the exponent too.
        Some(f64::from_bits(
            ((exponent as u64) << 52) + (bits >> 1) + u64::from(up),
        ))
    }
}

pub(super) fn measure(parts: &[Polygon]) -> Result<f64, String> {
    let mut total = Area([0; DIGITS]);
    for part in parts {
        let mut net = Area([0; DIGITS]);
        for (index, ring) in part.iter().enumerate() {
            let mut area = Area([0; DIGITS]);
            for edge in ring.windows(2) {
                let [x, y] = edge[0];
                let [u, v] = edge[1];
                area.product(x, v, false);
                area.product(y, u, true);
            }
            let sign = area.normalize();
            if sign == Ordering::Equal {
                return Err("zero ring area".into());
            }
            // Add |shell| and subtract |hole| regardless of winding.
            net.add(&area, sign.is_lt() ^ (index != 0));
        }
        if !net.normalize().is_gt() {
            return Err("nonpositive polygon area".into());
        }
        total.add(&net, false);
    }
    total.normalize();
    total
        .rounded()
        .ok_or_else(|| "projected area below normal range".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rectangle(x: f64, y: f64, u: f64, v: f64) -> Vec<[f64; 2]> {
        vec![[x, y], [u, y], [u, v], [x, v], [x, y]]
    }

    #[test]
    fn skinny_triangles_preserve_the_difference_of_large_products() {
        let x = 1e7_f64;
        for y in [x.next_up(), 10000000.298023235] {
            // The vertical side is exactly representable by subtraction.
            let expected = x * (y - x) * 0.5;
            let mut vertices = [[0., 0.], [x, x], [x, y]];
            for _ in 0..3 {
                let mut ring = vertices.to_vec();
                ring.push(vertices[0]);
                assert_eq!(measure(&[vec![ring.clone()]]), Ok(expected));
                ring.reverse();
                assert_eq!(measure(&[vec![ring]]), Ok(expected));
                vertices.rotate_left(1);
            }
        }
    }

    #[test]
    fn subtract_holes_before_rounding() {
        let d = 2_f64.powi(-53);
        let shell = rectangle(0., 0., 1., 1.);
        let mut hole = rectangle(d, d, 1. - d, 1. - d);
        let small = rectangle(d / 4., 0.25, d / 2., 0.75);
        // 1 - (1 - 2d)^2 - d/8
        let expected = (4. - 0.125) * d - 4. * d * d;
        assert_eq!(
            measure(&[vec![shell.clone(), hole.clone(), small.clone()]]),
            Ok(expected)
        );
        hole.reverse();
        assert_eq!(measure(&[vec![shell, small, hole]]), Ok(expected));
    }

    #[test]
    fn ties_even_carry_and_sticky_bit_across_parts() {
        let half = vec![rectangle(-2_f64.powi(-53), 2., 0., 3.)];
        let tiny = f64::from_bits(1);
        let extra = vec![rectangle(-tiny, -tiny, 0., 0.)];
        let one = 1_f64;
        for (width, expected) in [
            (one, one),
            (one.next_up(), one.next_up().next_up()),
            (2_f64.next_down(), 2.),
        ] {
            let part = vec![rectangle(0., 0., width, 1.)];
            assert_eq!(measure(&[part.clone(), half.clone()]), Ok(expected));
            // The least positive binary64 coordinate squared can break a tie.
            assert_eq!(
                measure(&[extra.clone(), half.clone(), part]),
                Ok(width.next_up())
            );
        }
    }

    #[test]
    fn check_exact_total_against_normal_cutoff() {
        let min = f64::MIN_POSITIVE;
        let tiny = f64::from_bits(1);
        let half = vec![rectangle(0., 0., min, 0.5)];
        assert!(measure(std::slice::from_ref(&half)).is_err());
        assert_eq!(measure(&[half, vec![rectangle(0., 1., min, 1.5)]]), Ok(min));
        // Just below the cutoff, even though rounding would give min.
        let ring = vec![
            [tiny, 0.],
            [min, 0.],
            [min, 1.],
            [0., 1.],
            [0., tiny],
            [tiny, 0.],
        ];
        assert!(measure(&[vec![ring]]).is_err());
    }

    #[test]
    fn full_product_budget_at_map_limits() {
        // Exercise the accumulator's worst-case carry independently of GEOS.
        for subtract in [false, true] {
            let mut area = Area([0; DIGITS]);
            for _ in 0..2 * MAX_VERTICES {
                area.product(WEB_MERCATOR_MAX_X, WEB_MERCATOR_MAX_Y, subtract);
            }
            assert_eq!(area.normalize().is_lt(), subtract);
            let mut magnitude = Area([0; DIGITS]);
            magnitude.add(&area, subtract);
            magnitude.normalize();
            assert_eq!(
                magnitude.rounded(),
                Some(WEB_MERCATOR_MAX_X * WEB_MERCATOR_MAX_Y * MAX_VERTICES as f64)
            );
        }
    }
}
