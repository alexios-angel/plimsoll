//! Text against Rust's own conversions of doubles, which are exact and shortest.

use plimsoll_number::*;

fn doubles() -> impl Iterator<Item = f64> {
    let mut random = plimsoll_base::Random::new(7);
    let powers = (-1074..1024).map(|e| 2f64.powi(e));
    let near = powers.clone().flat_map(|x| [x.next_down(), x.next_up()]);
    let short = (0..3000).map(|i| f64::from(i) / 1000.0);
    let any = (0..20_000).map(move |_| f64::from_bits(random.word()));
    powers.chain(near).chain(short).chain(any).filter(|x| x.is_finite() && *x != 0.0)
}

#[test]
fn shortest_and_rounded_text() {
    let (mut count, mut ties) = (0, 0);
    for x in doubles().filter(|x| x.is_normal()) {
        let c = Context::new(53).unwrap();
        let written = |text: &Text| {
            let sign = if text.is_negative { "-" } else { "" };
            let (first, rest) = text.digits.split_at(1);
            let point = if rest.is_empty() { "" } else { "." };
            format!("{sign}{first}{point}{rest}e{}", text.exponent - 1)
        };
        let text = to_shortest_text(&Float::from(x), 10, &c).unwrap();
        // Of two texts that are equally close, Rust takes the upper one. Here the last digit is even, as in
        // Python.
        let (all, _) = to_text(&Float::from(x), 10, Some(1100), &mut c.clone()).unwrap();
        let is_tie = all.digits[text.digits.len()..].trim_end_matches('0') == "5";
        let rusts = format!("{x:e}");
        if is_tie && written(&text) != rusts {
            ties += 1;
            assert_eq!((written(&text).len(), written(&text).parse()), (rusts.len(), Ok(x)));
            assert_eq!(text.digits.bytes().last().unwrap() % 2, 0);
        } else {
            assert_eq!(written(&text), rusts);
        }
        for digits in [1, 5, 17, 40] {
            let mut c = c.clone();
            let (text, direction) = to_text(&Float::from(x), 10, Some(digits), &mut c).unwrap();
            assert_eq!(written(&text), format!("{x:.*e}", digits - 1));
            // `all` is exact, so it tells the direction.
            let size = |text: &Text| (text.exponent, text.digits.trim_end_matches('0').to_owned());
            let grown = size(&text).cmp(&size(&all));
            assert_eq!(direction, if x < 0.0 { grown.reverse() } else { grown }, "{x:e}");
            assert_eq!(c.flags.inexact, grown.is_ne(), "{x:e}");
        }
        count += 1;
    }
    println!("{count} doubles, {ties} ties that Rust rounds up");
}

#[test]
fn reading() {
    for x in doubles().filter(|x| x.is_normal()) {
        for digits in [2, 8, 16, 17, 30] {
            let text = format!("{x:.*e}", digits - 1);
            let mut c = Context::new(53).unwrap();
            let (y, _) = from_text(&text, 10, &mut c).unwrap();
            let back: f64 = text.parse().unwrap();
            if back.is_normal() {
                assert_eq!(y.to_f64(Round::Nearest), back, "{text}");
            }
        }
    }
}

#[test]
fn every_base_and_direction_comes_back() {
    let mut random = plimsoll_base::Random::new(3);
    for base in 2..=62 {
        for bits in [1, 2, 53, 64, 65, 300] {
            let mut c = Context::new(bits).unwrap();
            let digits = random.digits(bits.div_ceil(64) as usize, 0);
            let exponent = (random.word() % 2000) as i64 - 1000;
            let (x, _) = from_integer(false, &digits, exponent, &mut c).unwrap();
            if x.is_zero() {
                continue;
            }
            let (text, _) = to_text(&x, base, None, &mut c).unwrap();
            let line = format!(".{}@{}", text.digits, text.exponent);
            assert_eq!(from_text(&line, base, &mut c).unwrap().0, x, "{line} to the base {base}");
            let short = to_shortest_text(&x, base, &c).unwrap();
            assert!(short.digits.len() <= text.digits.len());
            // Rounded down and up, the true value lies between.
            (c.rounding, c.flags) = (Round::Down, Flags::default());
            let (low, down) = to_text(&x, base, Some(3), &mut c).unwrap();
            c.rounding = Round::Up;
            let (high, up) = to_text(&x, base, Some(3), &mut c).unwrap();
            assert!(down.is_le() && up.is_ge() && down.is_eq() == up.is_eq());
            assert_eq!(down.is_eq(), low == high);
        }
    }
}

/// Halfway between two texts, the one that is an even number wins. For an odd base that is not the one with an even
/// last digit. The last three are the examples in MPFR's manual. It breaks its own rule for the first two.
#[test]
fn ties_go_to_the_even_number_in_odd_bases() {
    let mut c = Context::new(53).unwrap();
    for (x, base, count, digits) in [
        (1.5, 3, 3, "112"),
        (1.5, 27, 2, "1d"),
        (11.5, 7, 2, "15"),
        (13.5, 7, 2, "20"),
        (20.5, 7, 2, "26"),
    ] {
        let text = to_text(&Float::from(x), base, Some(count), &mut c).unwrap().0;
        assert_eq!(text.digits, digits, "{x} to the base {base}");
    }
}

/// Digits are read in blocks, which must not run over the first letter that is none.
#[test]
fn numbers_end_at_the_first_letter_that_is_no_digit() {
    let letters = b"0123456789abcdefghijklmnopqrstuvwxyz:";
    let mut c = Context::new(200).unwrap();
    for base in 2..=36 {
        for end in [1, 15, 16, 17, 31, 32, 40] {
            let mut text = vec![letters[usize::from(base) - 1]; 50];
            text[end] = letters[usize::from(base)];
            let text = String::from_utf8(text).unwrap();
            let (x, _, used) = from_text_start(&text, base, &mut c).unwrap();
            assert_eq!((used, x), (end, from_text(&text[..end], base, &mut c).unwrap().0));
        }
    }
}

#[test]
fn odd_texts() {
    let mut c = Context::new(20).unwrap();
    let mut read = |text: &str, base| {
        let (x, _, used) = from_text_start(text, base, &mut c).unwrap();
        (x.to_f64(Round::Nearest), used)
    };
    for (text, base, value, used) in [
        ("  +1.5", 10, 1.5, 6),
        ("1e", 10, 1.0, 1),
        ("1e+", 10, 1.0, 1),
        ("1e5", 10, 1e5, 3),
        (".5", 10, 0.5, 2),
        ("5.", 10, 5.0, 2),
        (".", 10, 0.0, 0),
        ("", 10, 0.0, 0),
        ("-", 10, 0.0, 0),
        ("0x", 0, 0.0, 1),
        ("0xg", 16, 0.0, 1),
        ("0x10", 16, 16.0, 4),
        ("0x10", 10, 0.0, 1),
        ("0b101", 0, 5.0, 5),
        ("0b101", 2, 5.0, 5),
        ("0b1", 16, 177.0, 3),
        ("1p3", 2, 8.0, 3),
        ("1p3", 10, 1.0, 1),
        ("ff@1", 16, 4080.0, 4),
        ("1.2.3", 10, 1.2000007629394531, 3),
        ("Inf", 10, f64::INFINITY, 3),
        ("-infinity!", 10, f64::NEG_INFINITY, 9),
        ("@Inf@", 62, f64::INFINITY, 5),
        ("z", 36, 35.0, 1),
        ("z", 62, 61.0, 1),
        ("Z", 62, 35.0, 1),
        ("1e99999999999999999999", 10, f64::INFINITY, 22),
        ("1e-99999999999999999999", 10, 0.0, 23),
        ("0e99999999999999999999", 10, 0.0, 22),
        ("00012.50", 10, 12.5, 8),
        ("1@2", 3, 9.0, 3),
    ] {
        assert_eq!(read(text, base), (value, used), "{text} to the base {base}");
    }
    let (x, _, used) = from_text_start("nan(ab_1)x", 10, &mut c).unwrap();
    assert!(x.is_nan() && used == 9);
    assert!(from_text("-0", 10, &mut c).unwrap().0.is_negative());
    assert!(from_text("1", 1, &mut c).is_err() && from_text("1", 63, &mut c).is_err());
}

/// From base 24 on, `nan` is a number like any other, and so is `inf`.
/// NaN can carry a sign, which means nothing.
#[test]
fn nan_is_written_without_a_sign() {
    let mut c = Context::new(53).unwrap();
    let x = Float::nan().negated();
    assert!(x.is_negative());
    assert_eq!(to_text(&x, 10, None, &mut c).unwrap().0.to_string(), "nan");
    assert_eq!(to_shortest_text(&x, 10, &c).unwrap().to_string(), "nan");
}

#[test]
fn words_are_not_taken_for_digits() {
    let mut c = Context::new(53).unwrap();
    for base in 2..=62 {
        for x in [Float::nan(), Float::infinity(false), Float::infinity(true)] {
            let text = to_shortest_text(&x, base, &c).unwrap().to_string();
            let back = from_text(&text, base, &mut c).unwrap().0;
            assert_eq!((back.kind(), back.is_negative()), (x.kind(), x.is_negative()), "{text}");
        }
        for word in ["nan", "inf", "infinity"] {
            let Ok((x, _)) = from_text(&format!("{word}@0"), base, &mut c) else { continue };
            let text = to_shortest_text(&x, base, &c).unwrap();
            assert!(x.is_regular() && text.to_string().starts_with(word), "{text} in base {base}");
            assert_eq!(from_text(&text.to_string(), base, &mut c).unwrap().0, x, "{text}");
        }
    }
}

/// So many bits need just over or just under a whole number of digits. A double can't always tell which: the first
/// seven precisions came out one digit wrong when only doubles were asked. The counts were computed with 80 digits.
#[test]
fn precisions_that_nearly_fill_their_digits() {
    for (base, precision, digits) in [
        (3, 272_500_658, 171_928_775),
        (3, 630_138_897, 397_573_381),
        (6, 444_429_431, 171_928_775),
        (7, 78_199_576, 27_855_253),
        (10, 990_482_325, 298_164_892),
        (10, 1_578_339_557, 475_127_552),
        (11, 281_560_832, 81_389_335),
        (23, 171_474_170, 37_906_893),
        (36, 2_055_424_552, 397_573_381),
        (50, 1_340_775_782, 237_563_777),
        (62, 346_001_545, 58_110_539),
        (3, 1054, 666),
        (3, 24727, 15603),
        (10, 2136, 645),
        (10, 13301, 4005),
        (10, 28738, 8653),
    ] {
        assert_eq!(digits_needed(precision, base), Ok(digits), "{precision} bits in base {base}");
    }
}

/// All fields are public, so a text can hold what no function would write. It still has to be printed somehow.
#[test]
fn texts_made_by_hand() {
    for (digits, exponent) in
        [("é", 100), ("é", 3), ("", 0), ("", 5), ("1", i64::MIN), ("12345", i64::MAX), ("nan", 1)]
    {
        for kind in [Kind::Regular, Kind::Zero, Kind::Infinite, Kind::Nan] {
            let text = Text { kind, is_negative: false, digits: digits.into(), exponent, base: 10 };
            assert!(text.to_string().replace('.', "").contains(digits), "{text}");
        }
    }
}

/// The padding of Rust's formats panics above 65,535.
#[test]
fn long_numbers_are_written_out() {
    let digits = "7".repeat(100_000);
    let kind = Kind::Regular;
    let text =
        |exponent| Text { kind, is_negative: true, digits: digits.clone(), exponent, base: 10 };
    assert_eq!(text(100_000).to_string(), format!("-{digits}.0"));
    assert_eq!(text(99_999).to_string(), format!("-{}.7", &digits[1..]));
    assert_eq!(text(-3).to_string(), format!("-0.000{digits}"));
    assert_eq!(text(100_001).to_string(), format!("-7.{}e+100000", &digits[1..]));
    assert_eq!(text(-4).to_string(), format!("-7.{}e-05", &digits[1..]));
}
