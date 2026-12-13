//! Checked integer math. No floats and no wrapping: every overflow is a deterministic `None`.

/// Full 256-bit product of two `u128`s as `(high, low)`.
// Each partial product is of two 64-bit halves (< 2^128), and `mid` is a sum of three 64-bit
// values (< 2^66), so no intermediate overflows; the full product is < 2^256.
#[allow(clippy::arithmetic_side_effects)]
pub fn mul_wide(a: u128, b: u128) -> (u128, u128) {
    const M: u128 = u64::MAX as u128;
    let (a0, a1, b0, b1) = (a & M, a >> 64, b & M, b >> 64);
    let (ll, lh, hl, hh) = (a0 * b0, a0 * b1, a1 * b0, a1 * b1);
    let mid = (ll >> 64) + (lh & M) + (hl & M);
    let lo = (ll & M) | (mid << 64);
    let hi = hh + (lh >> 64) + (hl >> 64) + (mid >> 64);
    (hi, lo)
}

/// `floor(a * b / c)` with a 256-bit intermediate; `None` if `c == 0` or the result exceeds `u128`.
pub fn mul_div(a: u128, b: u128, c: u128) -> Option<u128> {
    if c == 0 {
        return None;
    }
    let (hi, lo) = mul_wide(a, b);
    if hi >= c {
        return None; // quotient >= 2^128
    }
    // Restoring long division of (hi:lo) by c; invariant rem < c.
    let (mut rem, mut q) = (hi, 0u128);
    for i in (0..128).rev() {
        let carry = rem >> 127;
        rem = (rem << 1) | ((lo >> i) & 1);
        q <<= 1;
        if carry == 1 || rem >= c {
            // If carry, the true remainder is rem + 2^128 >= c; wrapping gives the exact value.
            rem = rem.wrapping_sub(c);
            q |= 1;
        }
    }
    Some(q)
}

/// Constant-product swap output with a fee of `fee_bps`/10,000 on the input:
/// `in' = floor(amount_in·(10⁴ − fee)/10⁴)`, `out = floor(in'·reserve_out / (reserve_in + in'))`.
/// Rounds in the pool's favour, so `reserve_in·reserve_out` never decreases.
pub fn swap_out(
    amount_in: u128,
    reserve_in: u128,
    reserve_out: u128,
    fee_bps: u16,
) -> Option<u128> {
    let keep = 10_000u128.checked_sub(u128::from(fee_bps))?;
    let in_after_fee = mul_div(amount_in, keep, 10_000)?;
    let denom = reserve_in.checked_add(in_after_fee)?;
    mul_div(in_after_fee, reserve_out, denom)
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// (hi, lo) comparison helper.
    fn le(a: (u128, u128), b: (u128, u128)) -> bool {
        a.0 < b.0 || (a.0 == b.0 && a.1 <= b.1)
    }
    fn add_wide(a: (u128, u128), b: u128) -> (u128, u128) {
        let (lo, c) = a.1.overflowing_add(b);
        (a.0 + u128::from(c), lo)
    }

    #[test]
    fn known_values() {
        assert_eq!(mul_wide(u128::MAX, u128::MAX), (u128::MAX - 1, 1));
        assert_eq!(mul_div(u128::MAX, u128::MAX, u128::MAX), Some(u128::MAX));
        assert_eq!(mul_div(u128::MAX, 2, 1), None);
        assert_eq!(mul_div(5, 5, 0), None);
        assert_eq!(mul_div(10, 10, 3), Some(33));
        // 1e18 in vs pool 1e21/1e21, 30 bps: matches floor arithmetic done by hand.
        let e18 = 1_000_000_000_000_000_000u128;
        assert_eq!(
            swap_out(e18, 1000 * e18, 1000 * e18, 30),
            Some(996_006_981_039_903_216)
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]
        #[test]
        fn mul_div_is_exact_floor(a in any::<u128>(), b in any::<u128>(), c in 1u128..) {
            match mul_div(a, b, c) {
                Some(q) => {
                    // q·c <= a·b < (q+1)·c
                    let prod = mul_wide(a, b);
                    let qc = mul_wide(q, c);
                    prop_assert!(le(qc, prod));
                    prop_assert!(!le(add_wide(qc, c), prod));
                }
                None => prop_assert!(mul_wide(a, b).0 >= c),
            }
        }

        #[test]
        fn small_values_match_u128(a in 0u128..1 << 60, b in 0u128..1 << 60, c in 1u128..1 << 60) {
            prop_assert_eq!(mul_div(a, b, c), Some(a * b / c));
        }

        #[test]
        fn swap_never_decreases_k(ain in 1u128..1 << 100, rin in 1u128..1 << 100, rout in 1u128..1 << 100, fee in 0u16..=1000) {
            if let Some(out) = swap_out(ain, rin, rout, fee) {
                prop_assert!(out < rout);
                let before = mul_wide(rin, rout);
                let after = mul_wide(rin + ain, rout - out);
                prop_assert!(le(before, after));
            }
        }
    }
}
