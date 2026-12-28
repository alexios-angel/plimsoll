//! Numbers as text, to any base from 2 to 62.
//!
//! What counts as a number is described in MPFR 4.2.2, strtofr.c. How many digits are needed to get the
//! same number back is Matula, "In-and-out conversions", Communications of the ACM 11 (1968).

use crate::approximation::Approximation;
use crate::context::{Context, ExponentRange, Round};
use crate::convert::to_integer;
use crate::divide::divide_parts;
use crate::float::{Float, Kind, Part, digits_for};
use crate::multiply::multiply_parts;
use crate::round::{Raw, direction};
use plimsoll_base::{Error, Result};
use plimsoll_digits::{from_radix, to_radix};
use std::cmp::Ordering::{self, Equal};

/// The digits of a number to some base, as ±0.digits * base^exponent.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Text {
    /// Whether there is a minus in front.
    pub is_negative: bool,
    /// The digits as characters, or `nan` or `inf`.
    pub digits: String,
    /// The exponent, for the same base.
    pub exponent: i64,
}

/// The digits as MPFR writes them: up to base 36 in lower case, and above that in upper case first.
const LOWER: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
const MIXED: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

fn letters(base: u8) -> &'static [u8] {
    if base <= 36 { LOWER } else { MIXED }
}

fn check_base(base: u8) -> Result<()> {
    if (2..=62).contains(&base) {
        return Ok(());
    }
    Err(Error::invalid(format!("a base has to be from 2 to 62, not {base}")))
}

/// How many digits to a base are enough to get every number of this precision back.
///
/// ```
/// assert_eq!(plimsoll_number::digits_needed(53, 10).unwrap(), 17);
/// assert_eq!(plimsoll_number::digits_needed(53, 2).unwrap(), 53);
/// ```
pub fn digits_needed(precision: u64, base: u8) -> Result<usize> {
    check_base(base)?;
    let count = if base.is_power_of_two() {
        1 + (precision.saturating_sub(1)).div_ceil(u64::from(base.ilog2()))
    } else {
        // This is never a whole number, and a double is close enough for all precisions that fit into
        // memory. The table of fractions in the tests shows how close it can come.
        1 + (precision as f64 / f64::from(base).log2()).ceil() as u64
    };
    usize::try_from(count).map_err(|_| Error::Stopped(crate::Stop::Memory))
}

/// The first digits of a number to some base, rounded as the context says, and the direction. Without a
/// number of digits there are as many as it takes to get the same number back.
///
/// ```
/// use plimsoll_number::{Context, Float, to_text};
/// let mut c = Context::new(53).unwrap();
/// let (text, _) = to_text(&Float::from(0.1), 10, None, &mut c).unwrap();
/// assert_eq!((text.digits.as_str(), text.exponent), ("10000000000000001", 0));
/// let (text, direction) = to_text(&Float::from(-255), 16, Some(1), &mut c).unwrap();
/// assert_eq!((text.is_negative, text.digits.as_str(), text.exponent), (true, "1", 3));
/// assert!(direction.is_lt());
/// ```
pub fn to_text(
    x: &Float,
    base: u8,
    count: Option<usize>,
    c: &mut Context,
) -> Result<(Text, Ordering)> {
    check_base(base)?;
    let is_negative = x.is_negative;
    let plain = |digits: String| Text { is_negative, digits, exponent: 0 };
    let count = match count {
        None => digits_needed(x.precision, base)?,
        Some(0) => return Err(Error::invalid("a text needs at least one digit")),
        Some(count) => count,
    };
    match x.kind {
        Kind::Nan => {
            c.flags.nan = true;
            return Ok((plain("nan".into()), Equal));
        }
        Kind::Infinite => return Ok((plain("inf".into()), Equal)),
        Kind::Zero => return Ok((plain("0".repeat(count)), Equal)),
        Kind::Regular => {}
    }
    let (places, exponent, direction) = places_of(x.part(), base, count, c)?;
    let letters = letters(base);
    let digits = places.iter().map(|&place| char::from(letters[usize::from(place)])).collect();
    c.flags.inexact |= direction != Equal;
    Ok((Text { is_negative, digits, exponent }, direction))
}

/// The first `count` digits as numbers, the exponent of the base, and the direction.
///
/// x * base^k is rounded to a whole number that has `count` digits, for a suitable k.
///
/// This ends. The power of the base is approximated with more and more digits, and rounding can only stay
/// uncertain if x * base^k is a whole number or one half more. Then the odd part of base^|k| divides the
/// digits of x or is at most 2 * base^count, so that at some point it is known exactly.
fn places_of(x: Part<'_>, base: u8, count: usize, c: &Context) -> Result<(Vec<u8>, i64, Ordering)> {
    let bits_each = f64::from(base).log2();
    // The logarithm of x to the base gives its number of digits before the point. A wrong guess shows
    // below, because then there are too many or too few digits.
    let top = x.digits.last().copied().unwrap_or(1 << 63) as f64;
    let mut before = ((x.exponent as f64 - 64.0 + top.log2()) / bits_each).floor() as i64 + 1;
    let mut size = digits_for((count as f64 * bits_each) as u64 + 80);
    let shrinks = direction(false, x.is_negative);
    loop {
        c.limits.check()?;
        match scaled_to_whole(x, base, count as i64 - before, size, c)? {
            Scaled::Uncertain => {}
            Scaled::BelowOne(zeros) => before -= 1 + (zeros as f64 / bits_each) as i64,
            Scaled::Whole(whole, direction) => {
                let mut places = to_radix(&whole, base, &c.limits)?;
                let is_power = places[0] == 1 && places[1..].iter().all(|&place| place == 0);
                if places.len() == count + 1 && is_power {
                    // 99.9 became 100.
                    places.pop();
                    return Ok((places, before + 1, direction));
                }
                // 9.99 became 10, which has the right length, but it stands for 9.99 and not for 10.0.
                let was_shorter = is_power && direction == shrinks.reverse();
                if places.len() == count && !was_shorter {
                    return Ok((places, before, direction));
                }
                before += places.len() as i64 - count as i64 - i64::from(was_shorter);
            }
        }
        size += size / 2 + 1;
    }
}

/// What is known of x * base^k after rounding it to a whole number.
enum Scaled {
    Uncertain,
    /// It is below one, with so many zeros after the point.
    BelowOne(i64),
    Whole(Vec<u64>, Ordering),
}

/// x * base^power as a whole number, from the first `size` digits of the power.
fn scaled_to_whole(x: Part<'_>, base: u8, power: i64, size: usize, c: &Context) -> Result<Scaled> {
    let (factor, twos) = power_of(base, power, size, c)?;
    let x = Part { exponent: x.exponent.saturating_add(twos), ..x };
    // A number rounded to as many bits as it has before the point is a whole number.
    let mut inner = Context::new(64 * size as u64)?;
    inner.exponents = ExponentRange::WIDEST;
    inner.limits = c.limits.clone();
    let mut whole = Float::default();
    if power < 0 && factor.is_exact() {
        // Everything is exact, so the remainder tells whether anything was cut off.
        inner.rounding = Round::Zero;
        let mut quotient = Float::default();
        let direction = divide_parts(&mut quotient, x, factor.part(), &mut inner)?;
        let Part { is_negative, exponent, digits } = quotient.part();
        if exponent < 1 {
            return Ok(Scaled::BelowOne(-exponent));
        }
        (inner.precision, inner.rounding) = (exponent.unsigned_abs(), c.rounding);
        let raw = Raw { is_negative, exponent, digits, is_more: direction != Equal };
        let direction = inner.finish(&mut whole, raw)?;
        return Ok(Scaled::Whole(to_integer(&whole, &mut inner)?.0.1, direction));
    }
    let is_exact = factor.is_exact() && power >= 0;
    let number = Approximation::from_part(x, if is_exact { x.digits.len() } else { size });
    let scaled = if is_exact {
        number.times(&factor, x.digits.len() + factor.part().digits.len(), c)?
    } else if power >= 0 {
        number.times(&factor, size, c)?
    } else {
        number.divided_by(&factor, size, c)?
    };
    let exponent = scaled.part().exponent;
    if exponent < 1 {
        return Ok(Scaled::BelowOne(-exponent));
    }
    (inner.precision, inner.rounding) = (exponent.unsigned_abs(), c.rounding);
    let Some(direction) = inner.round_if_certain(&mut whole, &scaled)? else {
        return Ok(Scaled::Uncertain);
    };
    Ok(Scaled::Whole(to_integer(&whole, &mut inner)?.0.1, direction))
}

/// base^|power| without its factors of two, and the exponent of two that belongs to base^power.
fn power_of(base: u8, power: i64, size: usize, c: &Context) -> Result<(Approximation, i64)> {
    let zeros = base.trailing_zeros();
    let factor = Approximation::power(u64::from(base >> zeros), power.unsigned_abs(), size, c)?;
    Ok((factor, power.saturating_mul(i64::from(zeros))))
}

/// The shortest text to some base from which rounding to the nearest gives the same number back. Of
/// several it is the one closest to the number.
///
/// ```
/// use plimsoll_number::{Context, Float, to_shortest_text};
/// let c = Context::new(53).unwrap();
/// let text = to_shortest_text(&Float::from(0.1), 10, &c).unwrap();
/// assert_eq!((text.digits.as_str(), text.exponent), ("1", 0));
/// ```
pub fn to_shortest_text(x: &Float, base: u8, c: &Context) -> Result<Text> {
    let mut inner = Context::new(x.precision)?;
    inner.exponents = ExponentRange::WIDEST;
    inner.limits = c.limits.clone();
    let mut try_count = |count: usize| -> Result<Option<Text>> {
        // Below a power of two, numbers are twice as dense as above. So the nearest text can be too far
        // down although a text farther up is still close enough.
        for rounding in [Round::Nearest, Round::Away] {
            inner.rounding = rounding;
            let (text, _) = to_text(x, base, Some(count), &mut inner)?;
            inner.rounding = Round::Nearest;
            let mut back = Float::default();
            text.parsed(base).round(&mut back, &mut inner)?;
            if back == *x {
                return Ok(Some(text));
            }
        }
        Ok(None)
    };
    let mut enough = digits_needed(x.precision, base)?;
    if !x.is_regular() {
        return Ok(to_text(x, base, Some(1), &mut Context::new(x.precision)?)?.0);
    }
    let (mut best, mut too_few, mut step) = (None, 0, 1);
    // Most numbers need nearly all digits, so the steps from there are small at first.
    while too_few + 1 < enough {
        let count = enough
            .saturating_sub(step)
            .max(too_few + 1)
            .max((too_few + enough) / 2 * usize::from(too_few > 0));
        match try_count(count)? {
            Some(text) => (enough, best, step) = (count, Some(text), 2 * step),
            None => too_few = count,
        }
    }
    match best {
        Some(text) => Ok(text),
        None => try_count(enough)?.ok_or_else(|| Error::invalid("this number has no short text")),
    }
}

impl Text {
    fn parsed(&self, base: u8) -> Parsed {
        let places = self.digits.bytes().filter_map(|letter| place_of(letter, base)).collect();
        let kind = Kind::Regular;
        Parsed {
            is_negative: self.is_negative,
            base,
            kind,
            places,
            exponent: self.exponent,
            twos: 0,
        }
    }
}

/// What a text says before it becomes a number.
struct Parsed {
    is_negative: bool,
    base: u8,
    kind: Kind,
    /// The digits without zeros at both ends, as 0.places * base^exponent * 2^twos.
    places: Vec<u8>,
    exponent: i64,
    twos: i64,
}

/// Reads a number to a base from 2 to 62, and rounds it. Base 0 finds out by itself: `0x` means 16, `0b`
/// means 2, and everything else is decimal. The whole text has to be a number.
///
/// ```
/// use plimsoll_number::{Context, Float, from_text};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(from_text("-2.5e-1", 10, &mut c).unwrap().0, Float::from(-0.25));
/// assert_eq!(from_text("0x1.8p1", 0, &mut c).unwrap().0, Float::from(3));
/// assert!(from_text("2.5 apples", 10, &mut c).is_err());
/// ```
pub fn from_text(text: &str, base: u8, c: &mut Context) -> Result<(Float, Ordering)> {
    let (x, direction, used) = from_text_start(text, base, c)?;
    if used == 0 || used < text.len() {
        let start: String = text.chars().take(40).collect();
        return Err(Error::invalid(format!("\"{start}\" is no number to the base {base}")));
    }
    Ok((x, direction))
}

/// Reads a number from the start of a text, and says how many bytes belong to it. If it is none, the
/// result is 0 and no byte.
///
/// ```
/// use plimsoll_number::{Context, Float, from_text_start};
/// let mut c = Context::new(53).unwrap();
/// let (x, _, used) = from_text_start("2.5 apples", 10, &mut c).unwrap();
/// assert_eq!((x, used), (Float::from(2.5), 3));
/// ```
pub fn from_text_start(text: &str, base: u8, c: &mut Context) -> Result<(Float, Ordering, usize)> {
    if base != 0 {
        check_base(base)?;
    }
    let mut out = Float::default();
    let Some((parsed, used)) = parse(text.as_bytes(), base) else {
        let direction = c.zero(&mut out, false, Equal);
        return Ok((out, direction, 0));
    };
    let direction = match parsed.kind {
        Kind::Nan => c.not_a_number(&mut out),
        Kind::Infinite => c.infinite(&mut out, parsed.is_negative),
        Kind::Zero => c.zero(&mut out, parsed.is_negative, Equal),
        Kind::Regular => parsed.round(&mut out, c)?,
    };
    Ok((out, direction, used))
}

/// Whether the text starts with these letters, which are given in lower case.
fn starts_with(text: &[u8], word: &str) -> bool {
    text.get(..word.len()).is_some_and(|start| start.eq_ignore_ascii_case(word.as_bytes()))
}

fn place_of(letter: u8, base: u8) -> Option<u8> {
    let place = match letter {
        b'0'..=b'9' => letter - b'0',
        b'a'..=b'z' if base > 36 => letter - b'a' + 36,
        b'a'..=b'z' => letter - b'a' + 10,
        b'A'..=b'Z' => letter - b'A' + 10,
        _ => return None,
    };
    (place < base).then_some(place)
}

fn parse(text: &[u8], base: u8) -> Option<(Parsed, usize)> {
    let is_space = |letter: &&u8| matches!(letter, b' ' | b'\t'..=b'\r');
    let mut at = text.iter().take_while(is_space).count();
    let is_negative = text.get(at) == Some(&b'-');
    at += usize::from(matches!(text.get(at), Some(b'-' | b'+')));
    let rest = &text[at..];
    if let Some((kind, used)) = parse_word(rest, base) {
        let parsed = Parsed { is_negative, base, kind, places: Vec::new(), exponent: 0, twos: 0 };
        return Some((parsed, at + used));
    }
    let prefixed = [("0x", 16), ("0b", 2)]
        .into_iter()
        .find(|&(prefix, own)| (base == 0 || base == own) && starts_with(rest, prefix));
    // A prefix without a digit after it is the number 0, followed by a letter.
    let with_prefix = prefixed.and_then(|(_, own)| Some((own, 2, parse_places(&rest[2..], own)?)));
    let plain = if base == 0 { prefixed.map_or(10, |(_, own)| own) } else { base };
    let (base, skipped, (places, point, used)) =
        with_prefix.or_else(|| Some((plain, 0, parse_places(rest, plain)?)))?;
    let mut parsed =
        Parsed { is_negative, base, kind: Kind::Zero, places, exponent: point, twos: 0 };
    at += skipped + used;
    at += parsed.parse_exponent(&text[at..]);
    let zeros = parsed.places.iter().take_while(|&&place| place == 0).count();
    parsed.places.drain(..zeros);
    parsed.exponent = parsed.exponent.saturating_sub(zeros as i64);
    while parsed.places.last() == Some(&0) {
        parsed.places.pop();
    }
    if !parsed.places.is_empty() {
        parsed.kind = Kind::Regular;
    }
    Some((parsed, at))
}

/// NaN or infinity, and its length.
fn parse_word(text: &[u8], base: u8) -> Option<(Kind, usize)> {
    let is_plain = base <= 16;
    let words = [
        ("@nan@", Kind::Nan, true),
        ("nan", Kind::Nan, is_plain),
        ("@inf@", Kind::Infinite, true),
        ("infinity", Kind::Infinite, is_plain),
        ("inf", Kind::Infinite, is_plain),
    ];
    let (word, kind, _) =
        words.into_iter().find(|&(word, _, is_allowed)| is_allowed && starts_with(text, word))?;
    let mut used = word.len();
    // C allows any word in brackets after NaN.
    if kind == Kind::Nan && text.get(used) == Some(&b'(') {
        let is_word = |letter: &&u8| letter.is_ascii_alphanumeric() || **letter == b'_';
        let length = text[used + 1..].iter().take_while(is_word).count();
        if text.get(used + 1 + length) == Some(&b')') {
            used += length + 2;
        }
    }
    Some((kind, used))
}

/// The digits with at most one point, how many of them are before it, and how many letters that were.
fn parse_places(text: &[u8], base: u8) -> Option<(Vec<u8>, i64, usize)> {
    let mut places = Vec::new();
    let mut point = None;
    let mut used = 0;
    for &letter in text {
        if letter == b'.' && point.is_none() {
            point = Some(places.len());
        } else {
            let Some(place) = place_of(letter, base) else { break };
            places.push(place);
        }
        used += 1;
    }
    let before = point.unwrap_or(places.len()) as i64;
    (!places.is_empty()).then_some((places, before, used))
}

impl Parsed {
    /// Reads an exponent, and gives its length. `e` is a digit for bases above 14, so `@` does the same.
    fn parse_exponent(&mut self, text: &[u8]) -> usize {
        let is_own = match text.first() {
            Some(b'@') => true,
            Some(b'e' | b'E') if self.base <= 10 => true,
            Some(b'p' | b'P') if self.base == 2 || self.base == 16 => false,
            _ => return 0,
        };
        let is_negative = text.get(1) == Some(&b'-');
        let start = 1 + usize::from(matches!(text.get(1), Some(b'-' | b'+')));
        let count = text[start..].iter().take_while(|letter| letter.is_ascii_digit()).count();
        if count == 0 {
            return 0;
        }
        let size = text[start..start + count].iter().fold(0i64, |size, &letter| {
            size.saturating_mul(10).saturating_add(i64::from(letter - b'0'))
        });
        let exponent = if is_negative { -size } else { size };
        if is_own {
            self.exponent = self.exponent.saturating_add(exponent);
        } else {
            self.twos = exponent;
        }
        start + count
    }

    /// The nearest number to 0.places * base^exponent * 2^twos.
    fn round(&self, out: &mut Float, c: &mut Context) -> Result<Ordering> {
        // More bits than any exponent has mean that the result is far out of range.
        let size = self.exponent as f64 * f64::from(self.base).log2() + self.twos as f64;
        if size.abs() > 4.7e18 {
            return if size > 0.0 {
                c.overflow(out, self.is_negative)
            } else {
                c.underflow(out, self.is_negative, false)
            };
        }
        let whole = from_radix(&self.places, self.base, &c.limits)?;
        let power = self.exponent.saturating_sub(self.places.len() as i64);
        let mut size = digits_for(c.precision.saturating_add(40));
        // This ends, because at last all of the power is there, and then nothing is uncertain.
        loop {
            c.limits.check()?;
            let (factor, twos) = power_of(self.base, power, size, c)?;
            let twos = twos.saturating_add(self.twos);
            let number = Float::from_digits(self.is_negative, &whole, twos)?;
            if factor.is_exact() {
                return if power < 0 {
                    divide_parts(out, number.part(), factor.part(), c)
                } else {
                    multiply_parts(out, number.part(), factor.part(), c)
                };
            }
            let number = Approximation::from_part(number.part(), size);
            let x = if power < 0 {
                number.divided_by(&factor, size, c)?
            } else {
                number.times(&factor, size, c)?
            };
            if let Some(direction) = c.round_if_certain(out, &x)? {
                return Ok(direction);
            }
            size += size / 2 + 1;
        }
    }
}
