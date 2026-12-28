//! Random calls with anything in them. None may panic or take forever, and each result has to be well formed.
//!
//! In a debug build, sums that leave a word are a panic, too.

use plimsoll_base::Random;
use plimsoll_number::*;
use std::cmp::Ordering;

/// Ordinary values, and those at which the sum of two could leave a word.
fn exponent(random: &mut Random) -> i64 {
    let far = 1 << 62;
    let edges = [0, 0, 0, 0, 1000, -1000, 1 << 30, -1 << 30, far, -far, i64::MAX, i64::MIN];
    edges[random.below(edges.len())].saturating_add(random.below(200) as i64 - 100)
}

fn number(random: &mut Random) -> Float {
    let is_negative = random.below(2) == 0;
    match random.below(20) {
        0 => return Float::nan(),
        1 => return Float::infinity(is_negative),
        2 => return Float::zero(is_negative),
        _ => {}
    }
    let (count, kind) = (1 + random.below(20), random.below(4));
    let mut digits = random.digits(count, kind);
    digits[0] |= 1;
    let x = Float::from_digits(is_negative, &digits, exponent(random));
    // Some exponents are too far away.
    let x = x.unwrap_or_else(|_| Float::from_digits(is_negative, &digits, 0).unwrap());
    let mut c = Context::new(1 + random.below(1300) as u64).unwrap();
    c.exponents = ExponentRange::WIDEST;
    round(&x, &mut c).unwrap().0
}

/// Any precision, exponent range and rounding, with 1 MB of memory.
fn context(random: &mut Random) -> Context {
    let mut c = Context::new(1).unwrap();
    let edges = [0, 1 << 25, 1 << 40, 1 << 62, 1 << 63, u64::MAX];
    c.precision = match random.below(10) {
        0 => edges[random.below(edges.len())].saturating_add([0, 65, 129][random.below(3)]),
        1..=5 => 1 + random.below(300) as u64,
        _ => 1 + random.below(1500) as u64,
    };
    let (min, max) = (exponent(random), exponent(random));
    c.exponents = ExponentRange::new(min, max).unwrap_or_default();
    c.rounding = Round::ALL[random.below(5)];
    c.limits = Limits::none().with_bytes(1 << 20);
    c
}

/// Whether the digits belong to the precision.
fn is_well_formed(x: &Float) -> bool {
    let digits = x.digits();
    !x.is_regular()
        || digits.len() as u64 == x.precision().div_ceil(64)
            && digits.last().is_some_and(|top| top >> 63 == 1)
            && digits[0].trailing_zeros() >= (x.precision().wrapping_neg() & 63) as u32
}

/// The same for a result, which also has to have the precision and an exponent of the context.
fn is_result(x: &Float, c: &Context) -> bool {
    let range = c.exponents.min()..=c.exponents.max();
    is_well_formed(x)
        && x.precision() == c.precision
        && x.precision() > 0
        && x.exponent().is_none_or(|exponent| range.contains(&exponent))
}

fn number_from(answer: Result<(Float, Ordering)>) -> Result<Float> {
    answer.map(|(x, _)| x)
}

#[test]
fn any_call_comes_back() {
    let mut random = Random::new(21);
    let (mut answers, mut errors) = (0, 0);
    let mut reused = Float::default();
    let mut look = |found: Result<Float>, c: &Context, what: &str| match found {
        Ok(x) => {
            assert!(is_result(&x, c), "{what} gave {x:?}");
            answers += 1;
        }
        Err(_) => errors += 1,
    };
    for _ in 0..4000 {
        let [x, y, z, t] = [(); 4].map(|()| number(&mut random));
        let c = &mut context(&mut random);
        let list: Vec<Float> = (0..random.below(8)).map(|_| number(&mut random)).collect();
        let power = exponent(&mut random);
        let (above, below) = (random.digits(3, 2), random.digits(2, 2));
        let direction = [Ordering::Less, Ordering::Equal, Ordering::Greater][random.below(3)];
        let ratio = Fraction::new(random.below(2) == 0, &above, &below);
        let how = [Whole::By(c.rounding), Whole::HalfAway][random.below(2)];
        macro_rules! look {
            ($($call:expr;)*) => { $(
                let found = number_from($call);
                look(found, c, &format!("{} for {x:?} {y:?} {z:?} {t:?} {power} {c:?}", stringify!($call)));
            )* };
        }
        look! {
            add(&x, &y, c); sub(&x, &y, c); mul(&x, &y, c); div(&x, &y, c); sqr(&x, c); sqrt(&x, c);
            rec_sqrt(&x, c); hypot(&x, &y, c); dim(&x, &y, c); min(&x, &y, c); max(&x, &y, c);
            fma(&x, &y, &z, c); fms(&x, &y, &z, c); fmma(&x, &y, &z, &t, c); fmms(&x, &y, &z, &t, c);
            sum(&list, c); dot(&list, &list, c); fmod(&x, &y, c); remainder(&x, &y, c);
            fmod_quotient(&x, &y, c).map(|(rest, _, direction)| (rest, direction));
            round(&x, c); neg(&x, c); abs(&x, c); copy_sign(&x, &y, c); scale(&x, power, c);
            to_whole(&x, how, c); to_whole_first(&x, how, c); fraction_of(&x, c);
            from_f64(x.to_f64(c.rounding), c); from_integer(true, &above, power, c);
            from_fraction(false, &above, &below, c);
        }
        // Whatever happens, the number that is written into stays a valid one.
        macro_rules! reuse {
            ($($function:ident($($argument:expr),*);)*) => { $(
                let done = $function(&mut reused, $($argument,)* c);
                let what = format!("{} for {x:?} {y:?} {z:?} {c:?}", stringify!($function));
                assert!(is_well_formed(&reused), "{what} left {reused:?}");
                look(done.map(|_| reused.clone()), c, &what);
            )* };
        }
        reuse! {
            add_to(&x, &y); sub_to(&x, &y); mul_to(&x, &y); div_to(&x, &y); sqr_to(&x); sqrt_to(&x);
            rec_sqrt_to(&x); fma_to(&x, &y, &z); fms_to(&x, &y, &z); round_to(&x); to_whole_to(&x, how);
            from_f64_to(x.to_f64(c.rounding)); from_integer_to(true, &above, power);
            from_fraction_to(false, &above, &below);
        }
        if let Ok(ratio) = &ratio {
            look! {
                add_fraction(&x, ratio, c); sub_fraction(&x, ratio, c); mul_fraction(&x, ratio, c);
                div_fraction(&x, ratio, c); fraction_div(ratio, &x, c);
            }
            let _ = compare_fraction(&x, ratio, c);
        }
        // These keep the precision of x, or have an exponent outside of the range.
        let own = [next_above(&x, c), next_below(&x, c), next_toward(&x, &y, c)];
        let changed = [with_exponent(&x, power, c), number_from(subnormalize(&x, direction, c))];
        let ranged = number_from(check_range(&x, direction, c));
        let fraction = fraction_and_exponent(&x, c).map(|(fraction, ..)| fraction);
        for x in own.into_iter().chain(changed).chain([ranged, fraction]).flatten() {
            assert!(is_well_formed(&x), "{x:?} {y:?} {direction:?} {power} {c:?}");
        }
        let _ = (to_integer(&x, c), to_fraction(&x, c), to_integer_and_exponent(&x, c));
        let _ = (to_i64(&x, c), to_u64(&x, c), fits_i64(&x, c), x.is_whole(), x.total_cmp(&y));
        let _ = (compare(&x, &y, c), compare_abs(&x, &y, c), x.to_f32(c.rounding));
    }
    println!("{answers} answers and {errors} errors");
    assert!(answers > 100_000 && errors > 1000);
}

#[test]
fn any_text_comes_back() {
    let mut random = Random::new(22);
    let pieces = [
        "0",
        "1",
        "9",
        "25",
        "a",
        "e",
        "f",
        "z",
        "Z",
        "p",
        "@",
        ".",
        "-",
        "+",
        " ",
        "x",
        "0x",
        "0b",
        "nan",
        "inf",
        "(",
        ")",
        "_",
        "é",
        "٣",
        "e-",
        "p+",
        "e9999999999999999999",
        "000000000000000000000",
    ];
    let mut found = 0;
    for _ in 0..60_000 {
        let text: String =
            (0..random.below(9)).map(|_| pieces[random.below(pieces.len())]).collect();
        let base = [0, 2, 3, 10, 16, 36, 37, 62][random.below(8)];
        let c = &mut context(&mut random);
        if let Ok((x, _, used)) = from_text_start(&text, base, c) {
            assert!(is_result(&x, c) && text.is_char_boundary(used), "{text} {base} {x:?} {c:?}");
            found += usize::from(used > 0);
        }
        let whole = from_text(&text, base, c);
        assert!(whole.is_err() || !text.is_empty());
        let x = number(&mut random);
        let count = [1, 2, 5, 40][random.below(4)];
        if let Ok((text, _)) = to_text(&x, base, Some(count), c) {
            assert!(!x.is_finite() || text.digits.len() == count, "{x:?} {base} {text:?} {c:?}");
        }
    }
    println!("{found} texts started with a number");
    assert!(found > 10_000);
}
