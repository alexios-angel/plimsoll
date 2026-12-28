//! The questions, the answers, and what is known about MPFR's.

use plimsoll_base::Random;
use plimsoll_bench::operations::OPERATIONS;
use plimsoll_bench::{Answer, Question, faults, hard, wire};
use plimsoll_number::{Context, ExponentRange, Float, Round, round, sub};

fn place(name: &str) -> usize {
    OPERATIONS.iter().position(|what| what.name == name).unwrap()
}

fn question(name: &str, precision: u64, floats: &[f64], integers: [i64; 2]) -> Question {
    Question {
        operation: place(name),
        rounding: Round::Nearest,
        precision,
        range: ExponentRange::default(),
        integers,
        floats: floats.iter().map(|&x| Float::from(x)).collect(),
        text: String::new(),
    }
}

/// The words of a message, the lowest byte first.
fn bytes(words: &[u64]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

#[test]
fn a_question_is_sent_word_by_word() {
    let mut asked = question("add", 7, &[-0.75], [-1, 2]);
    asked.range = ExponentRange::new(-5, 6).unwrap();
    asked.text = "123456789".into();
    let mut sent = Vec::new();
    wire::write(&mut sent, &asked).unwrap();
    let minus = |x: i64| x as u64;
    let expected = [
        // How many words follow, the function, the rounding, the precision and the range.
        vec![16, place("add") as u64, 0, 7, minus(-5), 6],
        // Two whole numbers, and one float: regular, negative, 53 bits, 0.11 * 2^0.
        vec![minus(-1), 2, 1, 3, 1, 53, 0, 3 << 62],
        // Nine letters.
        vec![9, u64::from_le_bytes(*b"12345678"), u64::from(b'9')],
    ];
    assert_eq!(sent, bytes(&expected.concat()));
}

#[test]
fn an_answer_is_read_word_by_word() {
    let words = [
        [2, 3, 1, 2, 5, 3 << 62, 1].as_slice(),
        &[1, 1, 9, 0, u64::MAX, 8, u64::MAX, 2, u64::from_le_bytes(*b"ok\0\0\0\0\0\0")],
    ];
    let answer = wire::read(&mut bytes(&words.concat()).as_slice()).unwrap();
    let minus_24 = round(&Float::from(-24), &mut Context::new(2).unwrap()).unwrap().0;
    let infinity = round(&Float::infinity(true), &mut Context::new(9).unwrap()).unwrap().0;
    let floats = vec![(minus_24, 1), (infinity, -1)];
    assert_eq!(answer, Answer { floats, flags: 8, integer: -1, text: "ok".into() });
}

#[test]
fn every_part_of_an_answer_counts() {
    let with = |x: Float, direction| Answer { floats: vec![(x, direction)], ..Answer::default() };
    let zero = with(Float::zero(false), 0);
    assert_eq!(zero, zero.clone());
    let longer = round(&Float::zero(false), &mut Context::new(99).unwrap()).unwrap().0;
    let others = [
        with(Float::zero(true), 0),
        with(Float::zero(false), 1),
        with(longer, 0),
        with(Float::from(1), 0),
        Answer { flags: 1, ..zero.clone() },
        Answer { integer: 1, ..zero.clone() },
        Answer { text: "0".into(), ..zero.clone() },
        Answer::default(),
    ];
    for other in others {
        assert_ne!(zero, other);
    }
    assert_eq!(with(Float::nan(), 0), with(Float::nan().negated(), 0));
}

/// The processor computes the same in double precision.
#[test]
fn names_belong_to_their_operations() {
    let (a, b, d) = (1.1f64, 0.7, -3.3);
    let expected = [
        ("add", a + b),
        ("sub", a - b),
        ("mul", a * b),
        ("div", a / b),
        ("sqr", a * a),
        ("sqrt", a.sqrt()),
        ("fma", f64::mul_add(a, b, d)),
        ("neg", -a),
        ("fmod", a % b),
        ("min", b),
        ("max", a),
        ("nextabove", a.next_up()),
        ("nextbelow", a.next_down()),
    ];
    for (name, expected) in expected {
        let answer = question(name, 53, &[a, b, d], [0; 2]).answer();
        assert_eq!(answer.floats[0].0.to_f64(Round::Nearest), expected, "{name}");
    }
    // Below zero, all of these are different.
    for (name, expected) in [("floor", -2), ("ceil", -1), ("round", -2), ("frac", 0)] {
        let answer = question(name, 1, &[-1.5], [0; 2]).answer();
        let expected = if expected == 0 { Float::from(-0.5) } else { Float::from(expected) };
        assert_eq!(answer.floats[0].0, expected, "{name}");
    }
}

/// Whether a result is a number of the wanted precision, halfway between two or very close to one of these. It is
/// computed twice with more bits.
fn is_hard(question: &Question) -> bool {
    let with = |precision| {
        let range = ExponentRange::WIDEST;
        let asked = Question { precision, range, rounding: Round::Nearest, ..question.clone() };
        asked.answer().floats[0].clone()
    };
    let (near, direction) = with(question.precision + 1);
    direction == 0 || near == with(question.precision + 30).0
}

/// Whether a number is hard for a conversion to a type that has so many bits.
fn is_hard_for(question: &Question, precision: u64) -> bool {
    is_hard(&Question { operation: place("set"), precision, ..question.clone() })
}

/// Whether eight more decimal digits are all 0, or 5 and then only 0.
fn is_hard_text(question: &Question) -> bool {
    let [_, count] = question.integers;
    let mut asked = Question { integers: [10, count + 8], ..question.clone() };
    asked.rounding = Round::Nearest;
    let digits = asked.answer().text;
    digits.ends_with("00000000") || digits.ends_with("50000000")
}

/// Only decimal texts of a given length can be judged from their digits, so this counts nothing else.
#[test]
fn hard_texts_are_hard() {
    let mut random = Random::new(1);
    let made = (0..9000).map(|_| hard::make(&mut random, place("get_str")));
    let made = made.filter(|made| made.is_hard && made.question.integers[0] == 10);
    let made: Vec<_> = made.map(|made| made.question).filter(|x| x.integers[1] > 0).collect();
    let close = made.iter().filter(|question| is_hard_text(question)).count();
    println!("{close} of {} are hard", made.len());
    assert!(made.len() > 500 && close * 10 > made.len() * 8, "{close} of {}", made.len());
}

/// Whether two numbers are equal, or the longer one differs from the shorter one only behind its last bit.
fn is_hard_pair(question: &Question) -> bool {
    let [x, y] = question.floats.as_slice() else { return false };
    let bits = x.precision().min(y.precision());
    let (gap, _) = sub(x, y, &mut Context::new(1).unwrap()).unwrap();
    let Some((gap, first)) = gap.exponent().zip(y.exponent()) else { return x == y };
    gap <= first - bits as i64 + 1
}

#[test]
fn hard_questions_are_hard() {
    let mut random = Random::new(1);
    let mut easy = Vec::new();
    for (i, what) in OPERATIONS.iter().enumerate() {
        let measure = match (what.area, what.name) {
            (_, "get_d" | "get_d_2exp") => |question: &Question| is_hard_for(question, 53),
            (_, "get_flt") => |question: &Question| is_hard_for(question, 24),
            (_, "cmp" | "less_p" | "min" | "nexttoward") => is_hard_pair,
            // A test above looks at texts. The others have no result that is rounded, or are hard in another way.
            (_, "get_str") => continue,
            ("compare" | "remainders" | "round to whole numbers" | "text", _) => continue,
            (_, "min_prec" | "check_range" | "subnormalize" | "cmp_q") => continue,
            (_, name) if ["get", "fits", "next"].iter().any(|word| name.starts_with(word)) => {
                continue;
            }
            _ => is_hard,
        };
        let made = (0..900).map(|_| hard::make(&mut random, i)).filter(|made| made.is_hard);
        let made: Vec<Question> = made.map(|made| made.question).collect();
        let (hard, close) = (made.len(), made.iter().filter(|question| measure(question)).count());
        println!("{}: {close} of {hard} are hard", what.name);
        assert!((230..370).contains(&hard), "{hard} of 900 for {} should be hard", what.name);
        // Up to a third may differ from a hard case in one of the 30 bits that this looks at.
        if close * 3 < hard * 2 {
            easy.push(what.name);
        }
    }
    assert!(easy.is_empty(), "too few are hard for {easy:?}");
}

/// What MPFR does to the right answer.
type Change = fn(&mut Answer);

/// The answer that MPFR gives, as a change to the right one.
fn mpfr(right: &Answer, change: impl Fn(&mut Answer)) -> Answer {
    let mut answer = right.clone();
    change(&mut answer);
    answer
}

#[test]
fn the_faults_of_mpfr_are_told_apart_from_ours() {
    let modulo_zero = question("fmod_ui", 53, &[5.0], [0; 2]);
    let tie = question("get_str", 53, &[1.5], [3, 3]);
    let binary = question("get_str", 53, &[0.3], [2, 3]);
    let same = question("si_sub", 53, &[-7.0], [-7, 0]);
    let mut tiny = question("fmma", 53, &[0.5, 0.5, 0.0, 1.0], [0; 2]);
    tiny.range = ExponentRange::new(1, 9).unwrap();
    // The product is a little less than 1/4, and rounds up to it.
    let mut back = question("fmma", 1, &[0.5, 0.499, 0.0, 1.0], [0; 2]);
    back.range = ExponentRange::new(-1, 9).unwrap();
    back.rounding = Round::Away;
    let mut huge = question("fmma", 53, &[8.0, 8.0, 0.0, 1.0], [0; 2]);
    huge.range = ExponentRange::new(-9, 4).unwrap();
    // A little beyond the middle between 0 and the smallest number, and 3/4 of it, which has the middle as its only
    // neighbour above. For the second one, MPFR turns the signs around, because the second product is the larger one.
    let power = |exponent| 2f64.powi(exponent);
    let mut beyond =
        question("fmms", 1, &[power(-77), -power(-120), -power(-15), -power(-188)], [0; 2]);
    beyond.range = ExponentRange::new(-195, 5001).unwrap();
    let mut before =
        question("fmms", 1, &[power(-28), power(-22), -0.75 * power(-20), power(-22)], [0; 2]);
    before.range = ExponentRange::new(-40, 1000).unwrap();
    let cases: [(Question, Change); 9] = [
        (modulo_zero, |answer| answer.flags = 0),
        (tie, |answer| answer.text = "111".into()),
        (binary, |answer| answer.flags = 0),
        (same, |answer| answer.floats[0].0 = answer.floats[0].0.clone().negated()),
        (tiny, |answer| answer.flags = 0),
        (back, |answer| set_zero(answer, 1)),
        (huge, |answer| set_zero(answer, 53)),
        (beyond, |answer| answer.floats[0] = (one_bit(&Float::zero(true)), 1)),
        (before, |answer| answer.floats[0] = (one_bit(&Float::from(2f64.powi(-41))), 1)),
    ];
    for (question, change) in cases {
        let ours = question.answer();
        let theirs = mpfr(&ours, change);
        assert_ne!(ours, theirs, "{question}");
        let fault = faults::find(&question, &ours, &theirs).expect("it is known");
        assert_eq!(faults::FAULTS[fault].name, OPERATIONS[question.operation].name);
        // Anything else that is different would be a fault of ours, or a new one of MPFR's.
        assert_eq!(faults::find(&question, &theirs, &ours), None, "{question}");
        let worse = mpfr(&theirs, |answer| answer.integer += 7);
        assert_eq!(faults::find(&question, &ours, &worse), None, "{question}");
        let other = question_with_another_name(&question);
        assert_eq!(faults::find(&other, &ours, &theirs), None, "{question}");
    }
}

fn one_bit(x: &Float) -> Float {
    round(x, &mut Context::new(1).unwrap()).unwrap().0
}

fn set_zero(answer: &mut Answer, precision: u64) {
    let c = &mut Context::new(precision).unwrap();
    answer.floats[0].0 = round(&Float::zero(false), c).unwrap().0;
    answer.flags = 0;
}

fn question_with_another_name(question: &Question) -> Question {
    Question { operation: place("add"), ..question.clone() }
}
