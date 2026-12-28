//! Times one operation of Plimsoll. It makes the same operands as `benchmarks/judges/time.c`, number for number.
#![forbid(unsafe_code)]

use clap::{arg, value_parser};
use plimsoll_base::Random;
use plimsoll_number::*;
use std::cmp::Ordering;
use std::hint::black_box;
use std::process::ExitCode;
use std::time::Instant;

const MOST: usize = 1000;

/// Everything that an operation may read or write.
struct Data {
    count: usize,
    c: Context,
    a: Vec<Float>,
    b: Vec<Float>,
    z: Vec<Float>,
    out: Vec<Float>,
    integers: Vec<Integer>,
    fractions: Vec<(bool, Vec<u64>, Vec<u64>)>,
    doubles: Vec<f64>,
    texts: Vec<Text>,
    lines: Vec<String>,
    sum: i64,
}

/// Which operands an operation has, as far as the size of the numbers depends on it.
#[derive(Clone, Copy, PartialEq)]
enum Sizes {
    Floats,
    Lists,
    Whole,
    Texts,
}

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Results,
    Result,
    Integers,
    Fractions,
    Doubles,
    Sum,
    Texts,
}

type Work = fn(&mut Data) -> Result<()>;

/// Does something with every operand.
macro_rules! each {
    (|$d:ident, $i:ident| $work:expr) => {
        |$d: &mut Data| {
            for $i in 0..$d.count {
                $work;
            }
            Ok(())
        }
    };
}

fn find(name: &str) -> Option<(Work, Sizes, Shown)> {
    use Sizes::{Floats, Lists, Whole};
    let add: Work = each!(|d, i| add_to(&mut d.out[i], &d.a[i], &d.b[i], &mut d.c)?);
    let mul: Work = each!(|d, i| mul_to(&mut d.out[i], &d.a[i], &d.b[i], &mut d.c)?);
    Some(match name {
        "add" => (add, Floats, Shown::Results),
        "sub" => (
            each!(|d, i| sub_to(&mut d.out[i], &d.a[i], &d.b[i], &mut d.c)?),
            Floats,
            Shown::Results,
        ),
        "mul" => (mul, Floats, Shown::Results),
        "div" => (
            each!(|d, i| div_to(&mut d.out[i], &d.a[i], &d.b[i], &mut d.c)?),
            Floats,
            Shown::Results,
        ),
        "sqr" => (each!(|d, i| sqr_to(&mut d.out[i], &d.a[i], &mut d.c)?), Floats, Shown::Results),
        "sqrt" => {
            (each!(|d, i| sqrt_to(&mut d.out[i], &d.a[i], &mut d.c)?), Floats, Shown::Results)
        }
        "rec_sqrt" => {
            (each!(|d, i| rec_sqrt_to(&mut d.out[i], &d.a[i], &mut d.c)?), Floats, Shown::Results)
        }
        "fma" => (
            each!(|d, i| fma_to(&mut d.out[i], &d.a[i], &d.b[i], &d.z[i], &mut d.c)?),
            Floats,
            Shown::Results,
        ),
        "list_add" => (add, Lists, Shown::Results),
        "list_mul" => (mul, Lists, Shown::Results),
        "sum" => (one_sum, Lists, Shown::Result),
        "dot" => (one_dot, Lists, Shown::Result),
        "to_decimal" => (
            each!(|d, i| d.texts[i] = to_text(&d.a[i], 10, None, &mut d.c)?.0),
            Sizes::Texts,
            Shown::Texts,
        ),
        "from_decimal" => (
            each!(|d, i| d.out[i] = from_text(&d.lines[i], 10, &mut d.c)?.0),
            Sizes::Texts,
            Shown::Results,
        ),
        "from_integer" => (
            each!(|d, i| from_integer_to(&mut d.out[i], false, &d.integers[i].1, 0, &mut d.c)?),
            Floats,
            Shown::Results,
        ),
        "to_integer" => {
            (each!(|d, i| d.integers[i] = to_integer(&d.a[i], &mut d.c)?.0), Whole, Shown::Integers)
        }
        "from_fraction" => (from_fractions, Floats, Shown::Results),
        "to_fraction" => (
            each!(|d, i| d.fractions[i] = to_fraction(&d.a[i], &mut d.c)?),
            Floats,
            Shown::Fractions,
        ),
        "from_double" => (
            each!(|d, i| round_to(&mut d.out[i], &Float::from(d.doubles[i]), &mut d.c)?),
            Floats,
            Shown::Results,
        ),
        "to_double" => {
            (each!(|d, i| d.doubles[i] = d.a[i].to_f64(Round::Nearest)), Floats, Shown::Doubles)
        }
        "compare" => (compare_all, Floats, Shown::Sum),
        "to_whole" => (
            each!(|d, i| {
                to_whole_to(
                    &mut d.out[i],
                    &d.a[i],
                    plimsoll_number::Whole::By(Round::Nearest),
                    &mut d.c,
                )?
            }),
            Whole,
            Shown::Results,
        ),
        _ => return None,
    })
}

fn one_sum(d: &mut Data) -> Result<()> {
    d.out[0] = sum(&d.a, &mut d.c)?.0;
    Ok(())
}

fn one_dot(d: &mut Data) -> Result<()> {
    d.out[0] = dot(&d.a, &d.b, &mut d.c)?.0;
    Ok(())
}

fn from_fractions(d: &mut Data) -> Result<()> {
    for i in 0..d.count {
        let (is_negative, above, below) = &d.fractions[i];
        from_fraction_to(&mut d.out[i], *is_negative, above, below, &mut d.c)?;
    }
    Ok(())
}

fn compare_all(d: &mut Data) -> Result<()> {
    d.sum = 0;
    for i in 0..d.count {
        d.sum += match compare(&d.a[i], &d.b[i], &mut d.c) {
            Ordering::Less => -1,
            Ordering::Equal => 0,
            Ordering::Greater => 1,
        };
    }
    Ok(())
}

fn small_exponent(random: &mut Random) -> i64 {
    (random.word() % 9) as i64 - 4
}

/// A number with this exponent, all of whose bits are random.
fn random_float(random: &mut Random, bits: u64, exponent: i64, is_negative: bool) -> Result<Float> {
    let count = bits.div_ceil(64) as usize;
    let mut digits: Vec<u64> = (0..count).map(|_| random.word()).collect();
    digits[0] &= u64::MAX << (bits.wrapping_neg() & 63);
    digits[count - 1] |= 1 << 63;
    let mut c = Context::new(bits)?;
    Ok(from_integer(is_negative, &digits, exponent - 64 * count as i64, &mut c)?.0)
}

fn random_integer(random: &mut Random, bits: u64) -> Vec<u64> {
    let count = bits.div_ceil(64) as usize;
    let mut digits: Vec<u64> = (0..count).map(|_| random.word()).collect();
    digits[count - 1] >>= bits.wrapping_neg() & 63;
    digits[count - 1] |= 1 << ((bits - 1) & 63);
    digits
}

/// The first `bits` bits of a number are cut off at the bottom.
fn shifted_down(digits: &[u64], bits: u64) -> Vec<u64> {
    let (skip, shift) = ((bits / 64) as usize, bits % 64);
    let high = |i: usize| {
        digits.get(i + 1).map_or(0, |&digit| if shift == 0 { 0 } else { digit << (64 - shift) })
    };
    (skip..digits.len()).map(|i| digits[i] >> shift | high(i)).collect()
}

fn prepare(name: &str, bits: u64, kind: Sizes) -> Result<Data> {
    let start = |seed: u64, letter: u8| (seed ^ u64::from(letter)).wrapping_mul(0x100_0000_01b3);
    let mut random = Random::new(name.bytes().fold(bits, start));
    let count = match (kind, bits) {
        (Sizes::Lists, _) => MOST,
        (_, ..=4096) => 64,
        (_, ..=65536) => 4,
        _ => 1,
    };
    let shift = if kind == Sizes::Whole { bits as i64 / 2 } else { 0 };
    let mut data = Data {
        count,
        c: Context::new(bits)?,
        a: vec![],
        b: vec![],
        z: vec![],
        out: vec![Float::default(); count],
        integers: vec![],
        fractions: vec![],
        doubles: vec![],
        texts: vec![],
        lines: vec![],
        sum: 0,
    };
    for _ in 0..count {
        for (list, shift) in [(&mut data.a, shift), (&mut data.b, 0)] {
            let exponent = shift + small_exponent(&mut random);
            let is_negative = kind == Sizes::Lists && random.word() & 1 == 1;
            list.push(random_float(&mut random, bits, exponent, is_negative)?);
        }
        let exponent = small_exponent(&mut random);
        data.z.push(random_float(&mut random, bits, exponent, false)?);
        let integer = random_integer(&mut random, 2 * bits);
        let other = random_integer(&mut random, bits);
        data.fractions.push((false, shifted_down(&integer, bits), other));
        data.integers.push((false, integer));
        let exponent = small_exponent(&mut random);
        data.doubles.push(random_float(&mut random, 53, exponent, false)?.to_f64(Round::Nearest));
    }
    if kind == Sizes::Texts {
        for x in &data.a {
            let (text, _) = to_text(x, 10, None, &mut data.c)?;
            data.lines.push(format!("0.{}e{}", text.digits, text.exponent));
            data.texts.push(text);
        }
    }
    Ok(data)
}

fn best_time(work: Work, data: &mut Data, each: usize, seconds: f64) -> Result<f64> {
    let (mut best, mut spent, mut group) = (f64::INFINITY, 0.0, 1);
    while spent < seconds || best.is_infinite() {
        let start = Instant::now();
        for _ in 0..group {
            work(black_box(data))?;
        }
        let taken = start.elapsed().as_secs_f64();
        spent += taken;
        if taken < 2e-5 {
            group *= 2;
        } else {
            best = best.min(taken / f64::from(group));
        }
    }
    Ok(best / each as f64)
}

/// A hash of words.
struct Hash(u64);

impl Hash {
    fn word(&mut self, word: u64) {
        self.0 = (self.0 ^ word).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 ^= self.0 >> 32;
    }

    fn digits(&mut self, digits: &[u64]) {
        self.word(digits.len() as u64);
        digits.iter().for_each(|&digit| self.word(digit));
    }

    fn float(&mut self, x: &Float) {
        self.word(x.is_negative().into());
        self.word(x.exponent().unwrap_or(0) as u64);
        self.digits(x.digits());
    }
}

fn hash(data: &Data, shown: Shown) -> u64 {
    let mut hash = Hash(0xcbf2_9ce4_8422_2325);
    match shown {
        Shown::Results => data.out.iter().for_each(|x| hash.float(x)),
        Shown::Result => hash.float(&data.out[0]),
        Shown::Integers => data.integers.iter().for_each(|x| hash.digits(&x.1)),
        Shown::Fractions => data.fractions.iter().for_each(|x| {
            hash.digits(&x.1);
            hash.digits(&x.2);
        }),
        Shown::Doubles => data.doubles.iter().for_each(|x| hash.word(x.to_bits())),
        Shown::Sum => hash.word(data.sum as u64),
        Shown::Texts => data.texts.iter().for_each(|text| {
            hash.word(text.exponent as u64);
            text.digits.bytes().for_each(|letter| hash.word(letter.into()));
        }),
    }
    hash.0
}

/// The peak of memory in KiB since the kernel was told to forget the last one. Only Linux tells it.
fn peak_memory() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
    line.and_then(|line| line.split_whitespace().next()?.parse().ok()).unwrap_or(0)
}

fn command_line() -> clap::Command {
    clap::Command::new("time")
        .about(
            "Times one operation, and prints its best time in seconds, the peak memory in KiB while it worked, and \
             a hash of the results. Stops with the number 3 if there is no such operation yet",
        )
        .arg(arg!(<NAME> "The name of the operation, as in benchmarks/questions.py"))
        .arg(arg!(<BITS> "The precision of all numbers").value_parser(value_parser!(u64)))
        .arg(arg!(<SECONDS> "How long to go on measuring").value_parser(value_parser!(f64)))
}

fn run() -> Result<Option<String>> {
    let arguments = command_line().get_matches();
    let missing = || Error::invalid("an argument is missing");
    let name = arguments.get_one::<String>("NAME").ok_or_else(missing)?;
    let bits = *arguments.get_one::<u64>("BITS").ok_or_else(missing)?;
    let seconds = *arguments.get_one::<f64>("SECONDS").ok_or_else(missing)?;
    let Some((work, kind, shown)) = find(name) else { return Ok(None) };
    let mut data = prepare(name, bits, kind)?;
    // Where this doesn't work, the peak is that of the whole run.
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let each = if shown == Shown::Result { 1 } else { data.count };
    let best = best_time(work, &mut data, each, seconds)?;
    let memory = peak_memory();
    Ok(Some(format!("{best:.9e} {memory} {:016x}", hash(&data, shown))))
}

fn main() -> ExitCode {
    match run() {
        Ok(Some(line)) => {
            println!("{line}");
            ExitCode::SUCCESS
        }
        // The operation doesn't exist yet.
        Ok(None) => ExitCode::from(3),
        Err(error) => {
            eprintln!("time: {error}");
            ExitCode::from(2)
        }
    }
}
