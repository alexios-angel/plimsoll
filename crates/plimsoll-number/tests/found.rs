//! Questions that were once answered wrongly. Each was found by a comparison with MPFR.

use plimsoll_number::*;

fn power(is_negative: bool, exponent: i64) -> Float {
    Float::from_digits(is_negative, &[1], exponent).unwrap()
}

/// The sum starts with empty digits, and is a power of two minus a tiny number.
#[test]
fn a_sum_just_below_a_power_of_two() {
    let list = [power(false, 1381), power(true, -3)];
    let mut c = Context::new(128).unwrap();
    for (rounding, is_power) in [(Round::Away, true), (Round::Nearest, true), (Round::Zero, false)]
    {
        c.rounding = rounding;
        let (x, direction) = sum(&list, &mut c).unwrap();
        assert_eq!((x == list[0], direction.is_gt()), (is_power, is_power), "{rounding:?}");
        assert_eq!(x.exponent(), Some(if is_power { 1382 } else { 1381 }));
    }
}

/// Zero plus a fraction is the fraction.
#[test]
fn zero_and_a_fraction() {
    let mut c = Context::new(53).unwrap();
    let third = Fraction::new(false, &[1], &[3]).unwrap();
    let (x, _) = add_fraction(&Float::zero(true), &third, &mut c).unwrap();
    assert_eq!(x.to_f64(Round::Nearest), 1.0 / 3.0);
}
