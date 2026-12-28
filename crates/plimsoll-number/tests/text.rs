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
            let (text, _) = to_text(&Float::from(x), 10, Some(digits), &mut c.clone()).unwrap();
            assert_eq!(written(&text), format!("{x:.*e}", digits - 1));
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
