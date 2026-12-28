//! Differences where MPFR 4.2.2 is wrong, each with its proof.
//!
//! A difference belongs here only if a second method shows that Plimsoll is right. They are counted and
//! printed apart from the others.

use crate::operations::OPERATIONS;
use crate::{Answer, Question};
use plimsoll_number::{Context, ExponentRange, Float, Round, from_text, mul, round, sub, sum};

/// A fault of the judge.
pub struct Fault {
    /// The function.
    pub name: &'static str,
    /// What is wrong, and how that is known.
    pub proof: &'static str,
    /// Whether a difference is this fault, and nothing else.
    pub explains: fn(&Question, &Answer, &Answer) -> bool,
}

const NAN_FLAG: u64 = 4;
const INEXACT_FLAG: u64 = 8;
/// Underflow or overflow.
const OUT_OF_RANGE: u64 = 3;

/// Whether the answers differ only in that MPFR has not raised this flag.
fn lacks_only(ours: &Answer, theirs: &Answer, flag: u64) -> bool {
    theirs.flags & flag == 0 && *ours == Answer { flags: theirs.flags | flag, ..theirs.clone() }
}

fn lacks_nan(_: &Question, ours: &Answer, theirs: &Answer) -> bool {
    ours.floats[0].0.is_nan() && lacks_only(ours, theirs, NAN_FLAG)
}

/// One product is zero, the other one is not and lies outside of the exponent range, and MPFR says that the sum is
/// zero without a flag for that.
fn ignores_the_range(question: &Question, ours: &Answer, theirs: &Answer) -> bool {
    let product = |i: usize| {
        let (a, b) = (&question.floats[i], &question.floats[i + 1]);
        Some(a.exponent()? + b.exponent()?)
    };
    // A product of two fractions from 1/2 to 1 can have an exponent that is lower by one.
    let range = question.range;
    let is_out = |e: i64| e - 1 < range.min() || e > range.max();
    let is_zero = |i: usize| question.floats[i].is_zero() || question.floats[i + 1].is_zero();
    let is_case = product(0).is_some_and(is_out) && is_zero(2)
        || product(2).is_some_and(is_out) && is_zero(0);
    let (our, their) = (&ours.floats[0].0, &theirs.floats[0].0);
    is_case
        // Rounding can bring a tiny sum back into the range.
        && (ours.flags & OUT_OF_RANGE != 0 || our.is_regular())
        && theirs.flags & OUT_OF_RANGE == 0
        && their.is_zero()
        && their.precision() == our.precision()
        && (theirs.integer, &theirs.text) == (ours.integer, &ours.text)
}

/// The sum of two products lies close to the middle between 0 and the smallest number. Ours is the neighbour on its own
/// side of the middle, and MPFR's is the other one.
fn takes_the_wrong_side(question: &Question, ours: &Answer, theirs: &Answer) -> bool {
    let with = |x: (Float, i64)| Answer { floats: vec![x], ..ours.clone() };
    question.rounding == Round::Nearest
        && question.floats.iter().all(Float::is_regular)
        && sides(question)
            .is_some_and(|[right, wrong]| *ours == with(right) && *theirs == with(wrong))
}

/// If rounding without a limit for exponents makes this sum of two products the middle between 0 and the smallest
/// number: the neighbour on the side of the exact sum, and the other one, with their directions.
fn sides(question: &Question) -> Option<[(Float, i64); 2]> {
    let unlimited = |precision: u64| {
        let mut c = Context::new(precision).ok()?;
        c.exponents = ExponentRange::WIDEST;
        Some(c)
    };
    let exact_product = |x: &Float, y: &Float| {
        mul(x, y, &mut unlimited(x.precision() + y.precision())?).ok().map(|(product, _)| product)
    };
    let [a, b, c, d] = question.floats.as_slice() else { return None };
    let (first, mut second) = (exact_product(a, b)?, exact_product(c, d)?);
    if OPERATIONS[question.operation].name == "fmms" {
        second = second.negated();
    }

    let c = &mut unlimited(question.precision)?;
    let (near, direction) = sum(&[first.clone(), second.clone()], c).ok()?;
    let is_negative = near.is_negative();
    // The smallest number is 1/2 * 2^min.
    let power = |exponent: i64| Float::from_digits(is_negative, &[1], exponent).ok();
    let (smallest, middle) = (power(question.range.min() - 1)?, power(question.range.min() - 2)?);
    if near != middle || direction.is_eq() {
        return None;
    }
    let rest = sum(&[first, second, middle.negated()], c).ok()?.0;
    let is_beyond = rest.is_negative() == is_negative;
    let away = (round(&smallest, c).ok()?.0, if is_negative { -1 } else { 1 });
    let zero = (round(&Float::zero(is_negative), c).ok()?.0, -away.1);
    Some(if is_beyond { [away, zero] } else { [zero, away] })
}

/// The number is halfway between two texts to an odd base, ours is the even one, and MPFR's is beside it.
fn rounds_a_tie_twice(question: &Question, ours: &Answer, theirs: &Answer) -> bool {
    let (x, base) = (&question.floats[0], question.integers[0].unsigned_abs() as u8);
    let (Some(exponent), true) = (x.exponent(), base % 2 == 1) else { return false };
    let mut c = Context::new(1 << 16).expect("not 0");
    let mut whole =
        |text: &str| Some(from_text(text.trim_start_matches('-'), base, &mut c).ok()?.0);
    let (Some(our), Some(their)) = (whole(&ours.text), whole(&theirs.text)) else { return false };
    let gap = sub(&our, &their, &mut c).map(|(gap, _)| gap.to_f64(Round::Nearest));
    // The last bit of x stands for 1/2, and a power of an odd base doesn't change that.
    let is_tie = exponent - x.min_precision() as i64 == -1
        && ours.text.trim_start_matches('-').len() as i64 >= ours.integer;
    let is_even = our.exponent().is_some_and(|exponent| exponent > our.min_precision() as i64);
    question.rounding == Round::Nearest
        && is_tie
        && is_even
        && matches!(gap, Ok(1.0 | -1.0))
        && *ours == Answer { text: ours.text.clone(), ..theirs.clone() }
}

/// An integer minus the same number is exactly 0, and only the sign of this 0 is different.
fn turns_the_sign_of_zero(question: &Question, ours: &Answer, theirs: &Answer) -> bool {
    let (zero, direction) = &ours.floats[0];
    question.integers[0] < 0
        && zero.is_zero()
        && !zero.is_negative()
        && *direction == 0
        && *theirs == Answer { floats: vec![(zero.clone().negated(), 0)], ..ours.clone() }
}

const FMMA: &str = "A product that is not zero but lies outside of the exponent range, plus zero, gives 0 without a \
                    flag for overflow or underflow. This happens with tiny products and with huge ones, for \
                    which 0 is even called exact. The product of two numbers other than 0 is not 0, and with \
                    a wider range MPFR agrees.";

const SIDE: &str = "The sum is so close to the middle between 0 and the smallest number that rounding leads to the \
                    middle first. MPFR then takes the neighbour on the other side of it, if both products have the \
                    same sign in the sum and its inner sum is negative: add1.c tests `inex >= 0` without the sign \
                    of the sum, which sub1.c and mpfr_check_range look at. Exact fractions show which side is right, \
                    and MPFR agrees if it computes in a wider range and mpfr_check_range follows.";

/// All that are known.
pub const FAULTS: &[Fault] = &[
    Fault {
        name: "fmod_ui",
        proof: "The result is NaN, but the flag for NaN is not raised. MPFR's manual promises it for \
                every result that is NaN, and mpfr_fmod raises it for the same operands. fmod_ui.c \
                restores the flags from before the inner call.",
        explains: lacks_nan,
    },
    Fault {
        name: "mul_q",
        proof: "As with fmod_ui: mpfr_muldiv_z in gmp_op.c restores the old flags after the inner call. \
                mpfr_add_q and mpfr_mul_z raise the flag for the same operands.",
        explains: lacks_nan,
    },
    Fault { name: "div_q", proof: "The same function as for mul_q.", explains: lacks_nan },
    Fault {
        name: "get_str",
        proof: "The text was rounded, but the flag for inexact results is not raised if the base is a \
                power of two. For all other bases get_str.c raises it.",
        explains: |question, ours, theirs| {
            question.integers[0].count_ones() == 1 && lacks_only(ours, theirs, INEXACT_FLAG)
        },
    },
    Fault {
        name: "get_str",
        proof: "The number is exactly in the middle between two texts to an odd base. The manual promises the one \
                that is an even number. MPFR first rounds to one digit more and then again, so it can give the \
                other one: 3/2 with three digits to the base 3 is 13.5 / 9, and it gives 111 = 13 and not \
                112 = 14.",
        explains: rounds_a_tie_twice,
    },
    Fault {
        name: "remquo",
        proof: "The quotient has 63 or more low bits that are all 1 before it is rounded up. MPFR adds 1 to \
                the largest long, which gives the smallest one. Its manual says that low bits that are all \
                0 give 0.",
        explains: |_, ours, theirs| {
            ours.integer == 0
                && theirs.integer == i64::MIN
                && *ours == Answer { integer: 0, ..theirs.clone() }
        },
    },
    Fault {
        name: "si_sub",
        proof: "A negative integer minus the same number gives -0. The manual promises the rules of IEEE 754, \
                with which it is +0 unless the result is rounded down, and mpfr_sub gives +0 for the same two \
                numbers. si_op.c adds and then changes the sign, also that of a zero.",
        explains: turns_the_sign_of_zero,
    },
    Fault { name: "fmma", proof: FMMA, explains: ignores_the_range },
    Fault { name: "fmms", proof: FMMA, explains: ignores_the_range },
    Fault { name: "fmma", proof: SIDE, explains: takes_the_wrong_side },
    Fault { name: "fmms", proof: SIDE, explains: takes_the_wrong_side },
];

/// The place of the fault in the list that explains this difference.
#[must_use]
pub fn find(question: &Question, ours: &Answer, theirs: &Answer) -> Option<usize> {
    let name = OPERATIONS[question.operation].name;
    FAULTS.iter().position(|fault| fault.name == name && (fault.explains)(question, ours, theirs))
}
