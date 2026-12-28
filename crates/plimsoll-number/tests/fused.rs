//! A fused multiply-add gives the same as an exact product and one rounded sum.

use plimsoll_base::Random;
use plimsoll_number::*;

/// A number whose digits are often all zeros or all ones, except for a few.
fn number(random: &mut Random, bits: u64, exponent: i64) -> Float {
    let count = bits.div_ceil(64) as usize;
    let kind = random.below(4);
    let mut digits = random.digits(count, kind);
    digits[count - 1] |= 1 << 63;
    let mut c = Context::new(bits).unwrap();
    c.rounding = Round::Zero;
    from_integer(random.below(2) == 0, &digits, exponent - 64 * count as i64, &mut c).unwrap().0
}

#[test]
fn short_numbers_with_every_distance() {
    let mut random = Random::new(1);
    let mut count = 0;
    for bits in [24, 53, 64, 65, 113, 128, 150, 192, 200, 256, 257] {
        // From an addend far above the product to one far below it.
        for gap in -300..700 {
            let [a, b] = [0, 1].map(|_| number(&mut random, bits, 0));
            let z = number(&mut random, bits, -gap);
            let product = mul(&a, &b, &mut Context::new(2 * bits).unwrap()).unwrap();
            assert!(product.1.is_eq());
            let mut c = Context::new(bits).unwrap();
            c.rounding = Round::ALL[random.below(5)];
            let mut d = c.clone();
            let expected = add(&product.0, &z, &mut c).unwrap();
            assert_eq!(fma(&a, &b, &z, &mut d).unwrap(), expected, "{bits} bits, {gap}");
            assert_eq!(c.flags, d.flags);
            count += 1;
        }
    }
    println!("{count} fused sums");
}
