//! A call stops at whatever moment it is asked to, and asks often enough. Sizes that no memory can hold are an error.

use plimsoll_base::{Error, Limits, Random, Result, Stop};
use plimsoll_number::*;
use std::cmp::Ordering;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

fn number(random: &mut Random, digits: usize) -> Float {
    Float::from_digits(false, &random.digits(digits, 0), -64 * digits as i64).unwrap()
}

/// Limits that stop a call when it asks for the time after so many others, and the number of times it has asked.
fn stop_after(questions: usize) -> (Limits, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    let interrupt = move || count.fetch_add(1, Relaxed) >= questions;
    (Limits::none().with_interrupt(Arc::new(interrupt)), asked)
}

#[test]
fn a_call_can_be_stopped_at_every_question() {
    let mut random = Random::new(8);
    let [a, b] = [9000, 9000].map(|digits| number(&mut random, digits));
    let far = scale(&b, 700_000, &mut Context::new(576_000).unwrap()).unwrap().0;
    let half = number(&mut random, 3000);
    let text = to_text(&half, 10, None, &mut Context::new(1).unwrap()).unwrap().0.digits;
    let list: Vec<Float> = (0..5000).map(|_| number(&mut random, 1)).collect();
    type Call<'a> = &'a dyn Fn(&mut Context) -> Result<(Float, Ordering)>;
    let calls: [(&str, Call); 9] = [
        ("mul", &|c| mul(&a, &b, c)),
        ("sqr", &|c| sqr(&a, c)),
        ("div", &|c| div(&a, &b, c)),
        ("sqrt", &|c| sqrt(&a, c)),
        ("rec_sqrt", &|c| rec_sqrt(&a, c)),
        ("fmod", &|c| fmod(&far, &a, c)),
        ("from_text", &|c| from_text(&text, 10, c)),
        ("sum", &|c| sum(&list, c)),
        ("to_text", &|c| from_text(&to_text(&half, 10, None, c)?.0.digits, 10, c)),
    ];
    for (name, call) in calls {
        let mut c = Context::new(576_000).unwrap();
        let expected = call(&mut c).unwrap();
        let mut questions = 0;
        loop {
            (c.limits, _) = stop_after(questions);
            match call(&mut c) {
                Err(Error::Stopped(Stop::Interrupted)) => questions += 1,
                found => break assert_eq!(found.unwrap(), expected, "{name}"),
            }
        }
        println!("{name}: stopped at {questions} places");
        assert!(questions > 0, "{name}");
    }
}

/// Getting the numbers into the transform and out of it takes about as long as the transform itself. If one of these
/// steps doesn't ask, there are at least 20 questions less.
#[test]
fn long_products_ask_all_the_time() {
    let mut random = Random::new(8);
    let [a, b] = [100_000; 2].map(|digits| number(&mut random, digits));
    let (limits, asked) = stop_after(usize::MAX);
    let mut c = Context::new(6_400_000).unwrap();
    c.limits = limits;
    mul(&a, &b, &mut c).unwrap();
    let questions = asked.load(Relaxed);
    assert!((200..220).contains(&questions), "{questions}");
}

/// None of these precisions fits into the memory that is allowed. So a result that has digits is an error, and all others
/// need no memory.
#[test]
fn absurd_precisions_are_refused() {
    let numbers = [0.0, 1.0, -0.1, 1e300, f64::INFINITY, f64::NAN].map(Float::from);
    let ratio = Fraction::new(true, &[1], &[3]).unwrap();
    let mut refused = 0;
    for precision in [1 << 24, 1 << 40, 1 << 62, (1 << 63) - 1, 1 << 63, u64::MAX - 63, u64::MAX] {
        let mut c = Context::new(precision).unwrap();
        c.limits = Limits::none().with_bytes(1 << 20);
        let c = &mut c;
        let mut look = |found: Result<Float>| match found {
            Ok(x) => assert!(!x.is_regular(), "{x:?}"),
            Err(error) => {
                assert_eq!(error, Error::Stopped(Stop::Memory));
                refused += 1;
            }
        };
        macro_rules! look {
            ($($call:expr;)*) => { $(look($call.map(|answer| answer.0));)* };
        }
        for (a, b) in numbers.iter().flat_map(|a| numbers.iter().map(move |b| (a, b))) {
            let list = [a.clone(), b.clone(), b.clone()];
            look! {
                add(a, b, c); sub(a, b, c); mul(a, b, c); div(a, b, c); hypot(a, b, c); dim(a, b, c);
                fma(a, b, a, c); fms(a, b, a, c); fmma(a, b, b, a, c); fmms(a, b, a, a, c);
                sum(&list, c); dot(&list, &list, c); fmod(a, b, c); remainder(a, b, c); copy_sign(a, b, c);
                min(a, b, c); max(a, b, c);
            }
        }
        for a in &numbers {
            look! {
                round(a, c); neg(a, c); abs(a, c); sqr(a, c); sqrt(a, c); rec_sqrt(a, c); scale(a, 5, c);
                to_whole(a, Whole::By(Round::Down), c); fraction_of(a, c); fraction_and_exponent(a, c);
                add_fraction(a, &ratio, c); sub_fraction(a, &ratio, c); mul_fraction(a, &ratio, c);
                div_fraction(a, &ratio, c); split(a, c).map(|[whole, _]| whole);
            }
        }
        look! {
            from_f64(0.1, c); from_integer(false, &[7], 3, c); from_fraction(true, &[7], &[9], c);
            from_text("0.1", 10, c); from_text("0x1.8p5", 0, c); from_text("nan", 10, c);
        }
    }
    println!("{refused} calls were refused");
    assert!(refused > 1000);
}

fn small() -> Context {
    Context::new(53).unwrap()
}

/// The same for numbers of places, to bases that are powers of two and to others.
#[test]
fn absurd_texts_are_refused() {
    let mut c = small();
    for count in [1 << 24, 1 << 30, usize::MAX / 2, usize::MAX / 2 + 1, usize::MAX - 1, usize::MAX]
    {
        c.limits = Limits::none().with_bytes(1 << 20);
        for x in [0.0, 1.0, 0.1, 1e-300, -1e300].map(Float::from) {
            for base in [2, 3, 10, 32, 62] {
                let found = to_text(&x, base, Some(count), &mut c);
                assert_eq!(found, Err(Error::Stopped(Stop::Memory)), "{x:?} {base} {count}");
            }
        }
        // These two have no digits, however many are asked for.
        assert!(to_text(&Float::nan(), 10, Some(count), &mut c).is_ok());
        assert!(to_text(&Float::infinity(true), 10, Some(count), &mut c).is_ok());
    }
    // Without a limit, the system says no.
    c.limits = Limits::none();
    assert!(to_text(&Float::from(0.1), 10, Some(usize::MAX), &mut c).is_err());
    assert!(to_text(&Float::from(0), 10, Some(usize::MAX), &mut c).is_err());
}
