//! A call stops at whatever moment it is asked to, and asks often enough.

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
