//! Numbers as text, to any base from 2 to 62.
//!
//! What counts as a number is described in MPFR 4.2.2, strtofr.c. How many digits are needed to get the
//! same number back is Matula, "In-and-out conversions", Communications of the ACM 11 (1968).

use crate::approximation::Approximation;
use crate::context::{Context, Round};
use crate::convert::to_integer;
use crate::divide::{divide_parts, divide_whole};
use crate::float::{Float, Kind, Part, digits_for};
use crate::multiply::multiply_parts;
use crate::round::{Raw, direction, unused_bits};
use plimsoll_base::{Error, Limits, Memory, Result, Room, Stop};
use plimsoll_digits::{
    Places, add_one_place, fraction_digits, fraction_places, from_radix, to_radix,
};
use std::cmp::Ordering::{self, Equal};
use std::fmt;

/// The digits of a number to some base, as ±0.digits * base^exponent.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Text {
    /// Whether the number is regular, zero, infinite or NaN.
    pub kind: Kind,
    /// Whether there is a minus in front.
    pub is_negative: bool,
    /// The digits as characters. Infinity and NaN are `inf` and `nan`, or `@inf@` and `@nan@` above base 16, where the
    /// letters could be digits.
    pub digits: String,
    /// The exponent, for the same base.
    pub exponent: i64,
    /// The base.
    pub base: u8,
}

/// Written like a `float` in Python: 0.0001 and 123.0, but 1e-05 and 1e+16.
///
/// Only numbers below 0.0001 and those with more than 16 digits before the point have an exponent. A text of more than
/// 17 digits doesn't need one either, if its digits reach up to the point. Above base 10, where `e` can be a digit,
/// there is an `@` in front of the exponent. It is always decimal.
///
/// ```
/// use plimsoll_number::{Context, Float, to_text};
/// let mut c = Context::new(53).unwrap();
/// let mut text = |x: f64, base| to_text(&Float::from(x), base, Some(3), &mut c).unwrap().0.to_string();
/// assert_eq!([text(-0.25, 10), text(1234.0, 10), text(1e30, 10)], ["-0.250", "1230.0", "1.00e+30"]);
/// assert_eq!([text(255.5, 16), text(1e30, 16)], ["ff.8", "c.9f@+24"]);
/// ```
impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Text { kind, is_negative, ref digits, exponent, base } = *self;
        if is_negative {
            f.write_str("-")?;
        }
        if matches!(kind, Kind::Nan | Kind::Infinite) {
            return f.write_str(digits);
        }
        let count = digits.len();
        // How many digits are before the point. Zero has one, too.
        let before = if kind == Kind::Zero { 1 } else { exponent };
        if before > -4 && before <= 0 {
            return write!(f, "0.{}{digits}", "0".repeat(before.unsigned_abs() as usize));
        }
        if before > 0 && (before <= 16 || count > 17 && before <= count as i64) {
            let before = before as usize;
            return match digits.split_at_checked(before) {
                Some((whole, part)) if !part.is_empty() => write!(f, "{whole}.{part}"),
                // Not by asking for a width: that panics above 65,535.
                _ => write!(f, "{digits}{}.0", "0".repeat(before.saturating_sub(count))),
            };
        }
        let (first, rest) = digits.split_at_checked(1).unwrap_or((digits, ""));
        let point = if rest.is_empty() { "" } else { "." };
        let mark = if base > 10 { '@' } else { 'e' };
        write!(f, "{first}{point}{rest}{mark}{:+03}", before.saturating_sub(1))
    }
}

/// The shortest decimal text that gives the same number back. See [`to_shortest_text`].
///
/// ```
/// use plimsoll_number::{Context, Float, div};
/// let mut c = Context::new(100).unwrap();
/// let (third, _) = div(&Float::from(1), &Float::from(3), &mut c).unwrap();
/// assert_eq!(third.to_string(), "0.3333333333333333333333333333335");
/// assert_eq!([Float::from(-5), Float::from(1e300)].map(|x| x.to_string()), ["-5.0", "1e+300"]);
/// ```
impl fmt::Display for Float {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = Context::new(self.precision).and_then(|c| to_shortest_text(self, 10, &c));
        text.map_err(|_| fmt::Error)?.fmt(f)
    }
}

/// The digits as MPFR writes them: up to base 36 in lower case, and above that in upper case first.
const LOWER: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
const MIXED: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

fn letters(base: u8) -> &'static [u8] {
    if base <= 36 { LOWER } else { MIXED }
}

/// What each letter stands for, for bases up to 36 and for those above. All other letters stand for 255.
const LOWER_PLACES: [u8; 256] = places_of_letters(LOWER, true);
const MIXED_PLACES: [u8; 256] = places_of_letters(MIXED, false);

const fn places_of_letters(letters: &[u8], is_case_ignored: bool) -> [u8; 256] {
    let mut table = [u8::MAX; 256];
    let mut place = 0;
    while place < letters.len() {
        table[letters[place] as usize] = place as u8;
        if is_case_ignored {
            table[letters[place].to_ascii_uppercase() as usize] = place as u8;
        }
        place += 1;
    }
    table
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
    // No memory holds so many bits.
    if precision > 1 << 56 {
        return Err(Error::Stopped(Stop::Memory));
    }
    let count = if base.is_power_of_two() {
        precision.saturating_sub(1).div_ceil(u64::from(base.ilog2()))
    } else {
        places_above(precision, base)?
    };
    usize::try_from(count + 1).map_err(|_| Error::Stopped(Stop::Memory))
}

/// The smallest count for which base^count is above 2^bits, if the base is not a power of two.
fn places_above(bits: u64, base: u8) -> Result<u64> {
    let quotient = bits as f64 / f64::from(base).log2();
    // The double is right to about 2^-51 of its size. Nearly always, both ends of that give the same count. Close to a
    // whole number they don't, as for 78,199,576 bits to the base 7. Then the powers themselves decide.
    let error = 2e-15 * quotient;
    let mut count = (quotient - error).ceil() as u64;
    let most = (quotient + error).ceil() as u64;
    while count < most && !is_above(base, count, bits)? {
        count += 1;
    }
    Ok(count)
}

/// Whether base^count is above 2^bits. This ends, because the two are never equal.
fn is_above(base: u8, count: u64, bits: u64) -> Result<bool> {
    let c = Context::new(1)?;
    let mut size = 3;
    loop {
        let (power, twos) = power_of(base, count as i64, size, &c)?;
        // If all numbers that it may stand for are rounded down to the same one, none of them is on the other side of
        // a power of two.
        if power.is_certain(1, Round::Down) {
            return Ok(power.part().exponent.saturating_add(twos) > bits as i64);
        }
        size += 1;
    }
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
    let plain = |digits: String| Text { kind: x.kind, is_negative, digits, exponent: 0, base };
    let word = |word: &str| plain(if base > 16 { format!("@{word}@") } else { word.into() });
    let count = match count {
        None => digits_needed(x.precision, base)?,
        Some(0) => return Err(Error::invalid("a text needs at least one digit")),
        Some(count) => count,
    };
    match x.kind {
        Kind::Nan => {
            c.flags.nan = true;
            // Its sign means nothing, and Python doesn't write it either.
            return Ok((Text { is_negative: false, ..word("nan") }, Equal));
        }
        Kind::Infinite => return Ok((word("inf"), Equal)),
        // No memory holds so many, and no list may have more than isize::MAX bytes, which is 2 GB on a 32-bit system.
        // Below that, there is room for sums and products with this count.
        _ if count as u64 > 1 << 56 || isize::try_from(count).is_err() => {
            return Err(Error::Stopped(Stop::Memory));
        }
        Kind::Zero => {
            let (mut places, _room) = c.limits.plain_list(count)?;
            places.resize(count, 0);
            return Ok((plain(in_letters(places, base)?), Equal));
        }
        Kind::Regular => {}
    }
    let before = places_before_the_point(x.part(), base);
    let (places, exponent, direction) = match quick_places(x.part(), base, count, before, c)? {
        Some(found) => found,
        None => places_of(x.part(), base, count, before, c)?,
    };
    c.flags.inexact |= direction != Equal;
    Ok((Text { exponent, ..plain(in_letters(places, base)?) }, direction))
}

/// How many digits a number has before the point. It is only a guess, from the logarithm of its first digits.
fn places_before_the_point(x: Part<'_>, base: u8) -> i64 {
    let top = x.digits.last().copied().unwrap_or(1 << 63) as f64;
    ((x.exponent as f64 - 64.0 + top.log2()) / f64::from(base).log2()).floor() as i64 + 1
}

/// Turns places into letters, in the same memory.
fn in_letters(mut places: Vec<u8>, base: u8) -> Result<String> {
    if base <= 10 {
        places.iter_mut().for_each(|place| *place += b'0');
    } else {
        let letters = letters(base);
        places.iter_mut().for_each(|place| *place = letters[usize::from(*place)]);
    }
    String::from_utf8(places).map_err(|_| Error::invalid("a digit is not an ASCII character"))
}

/// The first `count` digits as numbers, the exponent of the base, and the direction.
type Rounded = (Vec<u8>, i64, Ordering);

/// The digits of the fraction |x| / base^before, computed with a little more than `count` of them. They come out one
/// after the other, without a division. There is no result if `before` was guessed wrong, or if what follows after the
/// last digit is too close to 0, 1/2 or 1 to be sure. That includes everything that is exact.
fn quick_places(
    x: Part<'_>,
    base: u8,
    count: usize,
    before: i64,
    c: &Context,
) -> Result<Option<Rounded>> {
    let found = fraction_of(x, base, count, before, c)?;
    let is_sure = |found: &Places| found.is_certain() && found.rest > 0 && found.places[0] > 0;
    let Some(Places { mut places, rest, error }) = found.filter(is_sure) else { return Ok(None) };
    const HALF: u128 = 1 << 127;
    let grows = match c.rounding.grows(x.is_negative) {
        Some(grows) => grows,
        None if rest > HALF => true,
        None if rest + error <= HALF => false,
        None => return Ok(None),
    };
    let mut exponent = before;
    if grows && add_one_place(&mut places, base) {
        // 99.9 became 100.
        places[0] = 1;
        exponent += 1;
    }
    Ok(Some((places, exponent, direction(grows, x.is_negative))))
}

/// The first `count` places of |x| / base^before, unless that isn't below 1. Powers of two as a base are left to the
/// other way, which only has to shift.
fn fraction_of(
    x: Part<'_>,
    base: u8,
    count: usize,
    before: i64,
    c: &Context,
) -> Result<Option<Places>> {
    if base.is_power_of_two() {
        return Ok(None);
    }
    let size = fraction_digits(count, base);
    let (power, twos) = power_of(base, before.saturating_abs(), size, c)?;
    let twos = if before < 0 { twos } else { -twos };
    let x_part = Part { exponent: x.exponent.saturating_add(twos), ..x };
    let number = Approximation::from_part(x_part, size, c)?;
    let mut fraction = match before {
        0 => number,
        1.. => number.divided_by(&power, size, c)?,
        _ => number.times(&power, size, c)?,
    };
    let Some((digits, error)) = fraction.as_fraction() else { return Ok(None) };
    fraction_places(digits, error, base, count, &c.limits).map(Some)
}

/// The same for all numbers.
///
/// x * base^k is rounded to a whole number that has `count` digits, for a suitable k.
///
/// This ends. The power of the base is approximated with more and more digits, and rounding can only stay
/// uncertain if x * base^k is a whole number or one half more. Then the odd part of base^|k| divides the
/// digits of x or is at most 2 * base^count, so that at some point it is known exactly.
fn places_of(x: Part<'_>, base: u8, count: usize, mut before: i64, c: &Context) -> Result<Rounded> {
    // A wrong guess shows below, because then there are too many or too few digits.
    let bits_each = f64::from(base).log2();
    let mut size = digits_for(((count as f64 * bits_each) as u64).saturating_add(80));
    let shrinks = direction(false, x.is_negative);
    loop {
        c.limits.check()?;
        match scaled_to_whole(x, base, (count as i64).saturating_sub(before), size, c)? {
            Scaled::Uncertain => {}
            Scaled::BelowOne(zeros) => before -= 1 + (zeros as f64 / bits_each) as i64,
            Scaled::Whole(whole, _room, direction) => {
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
    /// Its digits, their memory, and the direction.
    Whole(Vec<u64>, Room, Ordering),
}

impl Scaled {
    /// From a number that was rounded to a whole one.
    fn whole(x: Float, direction: Ordering, c: &mut Context) -> Result<Scaled> {
        // For a moment there is one copy more than this counts: `to_integer` makes it.
        let room = c.limits.room(8 * x.digits().len())?;
        let ((_, digits), _) = to_integer(&x, c)?;
        Ok(Scaled::Whole(digits, room, direction))
    }
}

/// x * base^power as a whole number, from the first `size` digits of the power.
fn scaled_to_whole(x: Part<'_>, base: u8, power: i64, size: usize, c: &Context) -> Result<Scaled> {
    let (factor, twos) = power_of(base, power, size, c)?;
    let x = Part { exponent: x.exponent.saturating_add(twos), ..x };
    // A number rounded to as many bits as it has before the point is a whole number.
    let mut inner = c.inner((size as u64).saturating_mul(64))?;
    let mut whole = Float::default();
    if power < 0 && factor.is_exact() {
        // Everything is exact, so the remainder tells whether anything was cut off.
        inner.rounding = Round::Zero;
        let mut quotient = Float::default();
        let direction = divide_parts(&mut quotient, x, factor.part(), &mut inner)?;
        let _room = c.limits.room(8 * quotient.digits().len())?;
        let Part { is_negative, exponent, digits } = quotient.part();
        if exponent < 1 {
            return Ok(Scaled::BelowOne(-exponent));
        }
        (inner.precision, inner.rounding) = (exponent.unsigned_abs(), c.rounding);
        let raw = Raw { is_negative, exponent, digits, is_more: direction != Equal };
        let direction = inner.finish(&mut whole, raw)?;
        return Scaled::whole(whole, direction, &mut inner);
    }
    let is_exact = factor.is_exact() && power >= 0;
    let number = Approximation::from_part(x, if is_exact { x.digits.len() } else { size }, c)?;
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
    Scaled::whole(whole, direction, &mut inner)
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
    let enough = digits_needed(x.precision, base)?;
    if !x.is_regular() {
        return Ok(to_text(x, base, Some(1), &mut c.inner(x.precision)?)?.0);
    }
    match quick_shortest(x, base, enough, c)? {
        Some(text) => Ok(text),
        None => search_shortest(x, base, enough, c),
    }
}

/// The shortest text without trying one length after the other.
///
/// Rounding gives x back from every number that is closer to x than half the way to its neighbour. So `enough` places
/// are computed once, and then places are dropped from the end for as long as what is dropped, or what is missing to
/// the next multiple above, is less than that. Both only grow with each place, so the last length that works is the
/// shortest one.
///
/// Lengths are measured in units of the last of the `enough` places, as doubles. There is no result if two of them are
/// too close to tell which is larger. That includes every tie.
fn quick_shortest(x: &Float, base: u8, enough: usize, c: &Context) -> Result<Option<Text>> {
    let part = x.part();
    let before = places_before_the_point(part, base);
    let found = fraction_of(part, base, enough, before, c)?;
    // With an error below 2^-28 units and a precision below 2^30, all doubles here are right to 2^-21 of their size:
    // the exponent below is a multiple of log2(base) with an error of at most 2^30 * 2^-52, and the rest is far less.
    let is_exact = |found: &Places| found.error < 1 << 100 && x.precision < 1 << 30;
    let Some(Places { mut places, rest, .. }) = found.filter(is_exact) else { return Ok(None) };
    let is_unclear = |a: f64, b: f64| (a - b).abs() <= 1e-6 * (a + b);
    let fraction = rest as f64 / 2f64.powi(128);
    // x = top * 2^exponent, and half the way to the number above is 2^(exponent - precision - 1).
    let top = part.digits.last().copied().unwrap_or(1 << 63) as f64 / 2f64.powi(64);
    let first = enough.min(30);
    let size = places[..first].iter().fold(0.0, |x, &place| x * f64::from(base) + f64::from(place));
    let size = if first == enough { size + fraction } else { size };
    let scale = (enough - first) as f64 * f64::from(base).log2() - (x.precision + 1) as f64;
    let above = size / top * scale.exp2();
    // Below a power of two, numbers are twice as dense.
    let below = if is_power_of_two(part.digits) { above / 2.0 } else { above };

    // What is dropped, and what is missing. More than FAR is as good as FAR, since `above` is below base^2.
    const FAR: f64 = 1e9;
    let (mut dropped, mut missing, mut unit) = (fraction, 1.0 - fraction, 1.0);
    let mut best = None;
    for kept in (1..=enough).rev() {
        if is_unclear(dropped, below) || is_unclear(missing, above) {
            return Ok(None);
        }
        if dropped > below && missing > above {
            break;
        }
        best = Some((kept, dropped, missing));
        let place = f64::from(places[kept - 1]);
        dropped = (dropped + place * unit).min(FAR);
        missing = (missing + (f64::from(base) - 1.0 - place) * unit).min(FAR);
        unit = (unit * f64::from(base)).min(FAR);
    }
    let Some((kept, dropped, missing)) = best else { return Ok(None) };
    if is_unclear(dropped, missing) {
        return Ok(None);
    }
    places.truncate(kept);
    let mut exponent = before;
    // Upwards if that is closer, or if the number below is too far away.
    if (missing < dropped || dropped > below) && add_one_place(&mut places, base) {
        places[0] = 1;
        exponent += 1;
    }
    // The guess before the point can be one too high.
    let zeros = places.iter().take_while(|&&place| place == 0).count();
    places.drain(..zeros);
    let (digits, exponent) = (in_letters(places, base)?, exponent - zeros as i64);
    Ok(Some(Text { kind: x.kind, is_negative: x.is_negative, digits, exponent, base }))
}

fn is_power_of_two(digits: &[u64]) -> bool {
    let (&top, others) = digits.split_last().unwrap_or((&0, &[]));
    top == 1 << 63 && others.iter().all(|&digit| digit == 0)
}

/// The same for all numbers and bases. It reads texts back to see whether they are long enough: first ones that get
/// shorter in growing steps, and then those in the middle between a length that is enough and one that isn't.
fn search_shortest(x: &Float, base: u8, mut enough: usize, c: &Context) -> Result<Text> {
    let mut inner = c.inner(x.precision)?;
    let mut try_count = |count: usize| -> Result<Option<Text>> {
        // Below a power of two, numbers are twice as dense as above. So the nearest text can be too far
        // down although a text farther up is still close enough.
        for rounding in [Round::Nearest, Round::Away] {
            inner.rounding = rounding;
            let (text, _) = to_text(x, base, Some(count), &mut inner)?;
            inner.rounding = Round::Nearest;
            let mut back = Float::default();
            text.parsed(base, &inner.limits)?.round(&mut back, &mut inner)?;
            if back == *x {
                return Ok(Some(text));
            }
        }
        Ok(None)
    };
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
        None => try_count(enough)?.ok_or_else(|| Error::invalid("no text gives this number back")),
    }
}

impl Text {
    fn parsed(&self, base: u8, limits: &Limits) -> Result<Parsed> {
        let table = if base <= 36 { &LOWER_PLACES } else { &MIXED_PLACES };
        let mut places = limits.list(self.digits.len())?;
        places.extend(self.digits.bytes().map(|letter| table[usize::from(letter)]));
        let Text { is_negative, exponent, .. } = *self;
        Ok(Parsed { is_negative, base, kind: Kind::Regular, places, exponent, twos: 0 })
    }
}

/// A text of this length is not searched for the end of the number first.
const SHORT_TEXT: usize = 1 << 12;

/// What a text says before it becomes a number.
struct Parsed {
    is_negative: bool,
    base: u8,
    kind: Kind,
    /// The digits without zeros at both ends, as 0.places * base^exponent * 2^twos.
    places: Memory<u8>,
    exponent: i64,
    twos: i64,
}

/// Reads a number to a base from 2 to 62, and rounds it as the context says. The whole text has to be a number, but
/// spaces in front of it don't matter.
///
/// - Base 0 finds out by itself: `0x` means 16, `0b` means 2, and everything else is decimal.
/// - An exponent follows after `e` up to base 10, and after `@` for every base. It is decimal, and counts places of the
///   base. For the bases 2 and 16 there is also `p`, which counts bits.
/// - `inf`, `infinity` and `nan` are words up to base 16. Above that, they could be numbers, so it takes `@inf@` and
///   `@nan@`, which are allowed for every base.
/// - Up to base 36, `a` and `A` are the same digit. Above that, capital letters come first: `A` is 10, and `a` is 36.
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
        let rest = if start.len() < text.len() { "..." } else { "" };
        let base = if base == 0 { String::new() } else { format!(" in base {base}") };
        return Err(Error::invalid(format!("\"{start}{rest}\" is not a number{base}")));
    }
    Ok((x, direction))
}

/// Reads a number from the start of a text like [`from_text`], and says how many bytes belong to it. If the text starts
/// with something else, the number is 0, and so is the count.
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
    let Some((parsed, used)) = parse(text.as_bytes(), base, &c.limits)? else {
        let direction = c.zero(&mut out, false, Equal)?;
        return Ok((out, direction, 0));
    };
    let direction = match parsed.kind {
        Kind::Nan => c.not_a_number(&mut out),
        Kind::Infinite => c.infinite(&mut out, parsed.is_negative),
        Kind::Zero => c.zero(&mut out, parsed.is_negative, Equal),
        Kind::Regular => parsed.round(&mut out, c),
    };
    Ok((out, direction?, used))
}

/// Whether the text starts with these letters, which are given in lower case.
fn starts_with(text: &[u8], word: &str) -> bool {
    text.get(..word.len()).is_some_and(|start| start.eq_ignore_ascii_case(word.as_bytes()))
}

fn parse(text: &[u8], base: u8, limits: &Limits) -> Result<Option<(Parsed, usize)>> {
    let is_space = |letter: &&u8| matches!(letter, b' ' | b'\t'..=b'\r');
    let mut at = text.iter().take_while(is_space).count();
    let is_negative = text.get(at) == Some(&b'-');
    at += usize::from(matches!(text.get(at), Some(b'-' | b'+')));
    let rest = &text[at..];
    if let Some((kind, used)) = parse_word(rest, base) {
        let places = limits.list(0)?;
        let parsed = Parsed { is_negative, base, kind, places, exponent: 0, twos: 0 };
        return Ok(Some((parsed, at + used)));
    }
    let prefixed = [("0x", 16), ("0b", 2)]
        .into_iter()
        .find(|&(prefix, own)| (base == 0 || base == own) && starts_with(rest, prefix));
    // A prefix without a digit after it is the number 0, followed by a letter.
    let mut found = None;
    if let Some((_, own)) = prefixed {
        found = parse_places(&rest[2..], own, limits)?.map(|found| (own, 2, found));
    }
    if found.is_none() {
        let plain = if base == 0 { prefixed.map_or(10, |(_, own)| own) } else { base };
        found = parse_places(rest, plain, limits)?.map(|found| (plain, 0, found));
    }
    let Some((base, skipped, (places, point, used))) = found else { return Ok(None) };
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
    Ok(Some((parsed, at)))
}

/// NaN or infinity, and its length.
fn parse_word(text: &[u8], base: u8) -> Option<(Kind, usize)> {
    if matches!(text.first(), Some(b'0'..=b'9' | b'.')) {
        return None;
    }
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

/// Turns letters into places in blocks, which vectors can do, for a base up to 10. Stops before a block that has other
/// letters, and says how many it did.
fn read_blocks(places: &mut [u8], text: &[u8], base: u8) -> usize {
    let mut count = 0;
    for (places, text) in places.as_chunks_mut::<16>().0.iter_mut().zip(text.as_chunks::<16>().0) {
        let mut largest = 0;
        for (place, &letter) in places.iter_mut().zip(text) {
            *place = letter.wrapping_sub(b'0');
            largest = largest.max(*place);
        }
        if largest >= base {
            break;
        }
        count += 16;
    }
    count
}

/// The digits with at most one point, how many of them are before it, and how many letters that were.
type Digits = (Memory<u8>, i64, usize);

/// Finds the digits at the start of a text.
fn parse_places(text: &[u8], base: u8, limits: &Limits) -> Result<Option<Digits>> {
    let table = if base <= 36 { &LOWER_PLACES } else { &MIXED_PLACES };
    let mut text = text;
    if text.len() > SHORT_TEXT {
        // This may be a file with many numbers. Each of them should only take as much memory as it needs.
        let is_own = |letter: &u8| *letter == b'.' || table[usize::from(*letter)] < base;
        text = &text[..text.iter().position(|letter| !is_own(letter)).unwrap_or(text.len())];
    }
    // Turns letters into places as long as they are some, and counts them.
    let read = |places: &mut [u8], text: &[u8]| {
        let mut count = if base <= 10 { read_blocks(places, text, base) } else { 0 };
        for (place, &letter) in places[count..].iter_mut().zip(&text[count..]) {
            *place = table[usize::from(letter)];
            if *place >= base {
                break;
            }
            count += 1;
        }
        count
    };
    let mut places = limits.list(text.len())?;
    places.resize(text.len(), 0);
    let before = read(&mut places, text);
    let (mut count, mut used) = (before, before);
    if text.get(before) == Some(&b'.') {
        count += read(&mut places[before..], &text[before + 1..]);
        used = count + 1;
    }
    places.truncate(count);
    Ok((count > 0).then_some((places, before as i64, used)))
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

    /// 0.places * base^exponent * 2^twos, rounded as the context says.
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
        // At least 40 bits more than the result has.
        let mut size = c.digits()? + usize::from(unused_bits(c.precision) < 40);
        let is_negative = self.is_negative;
        // This ends, because at last all of the power is there, and then nothing is uncertain.
        loop {
            c.limits.check()?;
            let (factor, twos) = power_of(self.base, power, size, c)?;
            let twos = twos.saturating_add(self.twos);
            let part = factor.part();
            if power < 0 && factor.is_exact() {
                let exponent = twos.saturating_sub(part.exponent - 64 * part.digits.len() as i64);
                return divide_whole(out, &whole, part.digits, exponent, is_negative, c);
            }
            let _room = c.limits.room(8 * whole.len())?;
            let number = Float::whole(is_negative, &whole, twos)?;
            if factor.is_exact() {
                return multiply_parts(out, number.part(), part, c);
            }
            let number = Approximation::from_part(number.part(), size, c)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::from_integer;
    use plimsoll_base::Random;

    /// One pass finds the same shortest text as trying all lengths, and it nearly always finds one.
    #[test]
    fn quick_and_searched_shortest_texts() {
        let mut random = Random::new(11);
        let (mut quick, mut all) = (0, 0);
        for round in 0..100_000 {
            let base = [10, 10, 3, 7, 36, 62, 57][random.word() as usize % 7];
            let bits = [1, 2, 3, 5, 24, 53, 64, 65, 113, 256, 1000][random.word() as usize % 11];
            let c = Context::new(bits).unwrap();
            let exponent = (random.word() % 400) as i64 - 200 - bits as i64;
            let digits = random.digits(bits.div_ceil(64) as usize, 0);
            let mut inner = c.inner(bits).unwrap();
            let x = match round % 5 {
                // A power of two, whose neighbour below is closer
                0 => from_integer(false, &[1], exponent, &mut inner).unwrap().0,
                // The nearest number to a short text
                1 => {
                    let text = format!("{}e{}", random.word() % 1000 + 1, random.word() % 40);
                    from_text(&text, 10, &mut inner).unwrap().0
                }
                _ => from_integer(round % 2 == 0, &digits, exponent, &mut inner).unwrap().0,
            };
            let enough = digits_needed(bits, base).unwrap();
            all += 1;
            let Some(found) = quick_shortest(&x, base, enough, &c).unwrap() else { continue };
            quick += 1;
            let searched = search_shortest(&x, base, enough, &c).unwrap();
            assert_eq!(found, searched, "{x:?} with {bits} bits to the base {base}");
        }
        println!("{quick} of {all} without a search");
        assert!(quick * 100 > all * 95);
    }
}
