//! Questions and answers as lists of 64-bit words, the lowest byte first. The other side is
//! `benchmarks/judges/answer.c`.

use crate::{Answer, Question};
use plimsoll_number::{Context, Float, Round, from_integer};
use std::io::{Read, Result, Write};

fn put_float(words: &mut Vec<u64>, x: &Float) {
    use plimsoll_number::Kind::{Infinite, Nan, Regular, Zero};
    let kind = match x.kind() {
        Zero => 0,
        Infinite => 1,
        Nan => 2,
        Regular => 3,
    };
    words.extend([kind, x.is_negative().into(), x.precision(), x.exponent().unwrap_or(0) as u64]);
    words.extend(x.digits());
}

fn put_text(words: &mut Vec<u64>, text: &str) {
    words.push(text.len() as u64);
    for part in text.as_bytes().chunks(8) {
        let mut bytes = [0; 8];
        bytes[..part.len()].copy_from_slice(part);
        words.push(u64::from_le_bytes(bytes));
    }
}

/// Writes a question. The first word says how many follow.
pub fn write(to: &mut impl Write, question: &Question) -> Result<()> {
    let rounding = Round::ALL.iter().position(|&r| r == question.rounding).unwrap_or(0) as u64;
    let mut words = vec![0, question.operation as u64, rounding, question.precision];
    words.extend([question.range.min() as u64, question.range.max() as u64]);
    words.extend(question.integers.map(|x| x as u64));
    words.push(question.floats.len() as u64);
    question.floats.iter().for_each(|x| put_float(&mut words, x));
    put_text(&mut words, &question.text);
    words[0] = words.len() as u64 - 1;
    let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    to.write_all(&bytes)
}

fn take(from: &mut impl Read) -> Result<u64> {
    let mut bytes = [0; 8];
    from.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}

fn take_float(from: &mut impl Read) -> Result<Float> {
    let [kind, is_negative, precision, exponent] =
        [take(from)?, take(from)?, take(from)?, take(from)?];
    let mut digits = Vec::new();
    if kind == 3 {
        for _ in 0..precision.div_ceil(64) {
            digits.push(take(from)?);
        }
    }
    let make = || {
        let mut c = Context::new(precision)?;
        c.exponents = plimsoll_number::ExponentRange::WIDEST;
        let x = match kind {
            0 => Float::zero(is_negative == 1),
            1 => Float::infinity(is_negative == 1),
            2 => Float::nan(),
            _ => {
                let exponent = (exponent as i64).saturating_sub(64 * digits.len() as i64);
                return Ok(from_integer(is_negative == 1, &digits, exponent, &mut c)?.0);
            }
        };
        Ok(plimsoll_number::round(&x, &mut c)?.0)
    };
    make().map_err(|error: plimsoll_number::Error| std::io::Error::other(error.to_string()))
}

/// Reads an answer.
pub fn read(from: &mut impl Read) -> Result<Answer> {
    let mut answer = Answer::default();
    for _ in 0..take(from)? {
        let x = take_float(from)?;
        answer.floats.push((x, take(from)? as i64));
    }
    answer.flags = take(from)?;
    answer.integer = take(from)? as i64;
    let length = take(from)? as usize;
    let mut bytes = vec![0; length.next_multiple_of(8)];
    from.read_exact(&mut bytes)?;
    bytes.truncate(length);
    answer.text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(answer)
}
