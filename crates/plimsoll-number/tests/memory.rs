//! A limit on memory counts what a call really takes, which is what the allocator says.

use peak_alloc::PeakAlloc;
use plimsoll_base::{Error, Limits, Random, Result, Stop};
use plimsoll_number::*;

#[global_allocator]
static MEMORY: PeakAlloc = PeakAlloc;

const DIGITS: usize = 1 << 15;

/// Something that a call gives back. It lives until the memory is measured.
type Answer = Box<dyn std::any::Any>;
type Call<'a> = Box<dyn Fn(&mut Context) -> Result<Answer> + 'a>;

/// The peak of the memory that a call takes within these limits, if they let it through.
fn peak(call: &Call<'_>, limits: Limits) -> Option<f64> {
    let mut c = Context::new(64 * DIGITS as u64 - 5).unwrap();
    c.limits = limits;
    MEMORY.reset_peak_usage();
    let before = MEMORY.current_usage();
    let answer = call(&mut c);
    let peak = (MEMORY.peak_usage() - before) as f64;
    match answer {
        Ok(_) => Some(peak),
        Err(Error::Stopped(Stop::Memory)) => None,
        Err(error) => panic!("{error}"),
    }
}

/// The smallest limit that lets a call through, to a few percent, and what it really takes then.
fn measure(call: &Call<'_>) -> (f64, f64) {
    let free = peak(call, Limits::none()).unwrap();
    let (mut too_few, mut enough, mut real) = (free / 16.0, free * 1.1, free);
    while enough > too_few * 1.02 {
        let bytes = (enough * too_few).sqrt();
        match peak(call, Limits::none().with_bytes(bytes as usize)) {
            Some(peak) => (enough, real) = (bytes, peak),
            None => too_few = bytes,
        }
    }
    (enough, real)
}

#[test]
fn limits_count_what_a_call_takes() {
    let mut random = Random::new(3);
    let mut some = |digits: usize, exponent: i64| {
        let x = Float::from_digits(false, &random.digits(digits, 0), exponent - 64 * digits as i64);
        x.unwrap()
    };
    let [a, b, far] = [1, 0, 32 * DIGITS as i64].map(|exponent| some(DIGITS, exponent));
    let short = some(DIGITS / 9, 5);
    // The numbers of this list differ too much in size to be added in any order.
    let list: Vec<Float> = (0..3000).map(|i| some(60, i % 7 * 5000)).collect();
    let factors: Vec<Float> = (0..3000).map(|_| some(60, 0)).collect();
    let text = to_text(&a, 10, None, &mut Context::new(1).unwrap()).unwrap().0.digits;
    let (whole, other) = (random.digits(DIGITS, 0), random.digits(DIGITS, 0));

    let mut calls: Vec<(&str, Call)> = Vec::new();
    macro_rules! call {
        ($($name:literal: $call:expr;)*) => {
            $(calls.push(($name, Box::new(|c| Ok(Box::new($call(c)?)))));)*
        };
    }
    call! {
        "add": |c| add(&a, &b, c);
        "sub": |c| sub(&a, &far, c);
        "mul": |c| mul(&a, &b, c);
        "mul short": |c| mul(&a, &short, c);
        "sqr": |c| sqr(&a, c);
        "div": |c| div(&a, &b, c);
        "div short": |c| div(&a, &short, c);
        "sqrt": |c| sqrt(&a, c);
        "rec_sqrt": |c| rec_sqrt(&a, c);
        "fma": |c| fma(&a, &b, &far, c);
        "fmma": |c| fmma(&a, &b, &far, &a, c);
        "hypot": |c| hypot(&a, &b, c);
        "sum": |c| sum(&list, c);
        "dot": |c| dot(&list, &factors, c);
        "fmod": |c| fmod(&far, &b, c);
        "round": |c| round(&a, c);
        "next_above": |c| next_above(&a, c);
        "fraction_of": |c| fraction_of(&far, c);
        "to_whole": |c| to_whole(&far, Whole::By(Round::Nearest), c);
        "to_integer": |c| to_integer(&far, c);
        "to_fraction": |c| to_fraction(&far, c);
        "from_integer": |c| from_integer(false, &whole, 3, c);
        "from_fraction": |c| from_fraction(false, &whole, &other, c);
        "to_text": |c| to_text(&a, 10, None, c);
        "to_text 32": |c| to_text(&a, 32, None, c);
        "from_text": |c| from_text(&text, 10, c);
    }
    let mut wrong = String::new();
    for (name, call) in &calls {
        let (limit, real) = measure(call);
        let line = format!("{name}: {:.2} MB with a limit of {:.2} MB", real / 1e6, limit / 1e6);
        println!("{line}");
        // A few short lists don't count, and a limit shouldn't be hit long before it is reached.
        if !(0.8 * limit..1.02 * limit + 2e5).contains(&real) {
            wrong += &format!("{line}\n");
        }
    }
    assert!(wrong.is_empty(), "\n{wrong}");
}
