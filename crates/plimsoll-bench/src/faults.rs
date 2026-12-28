//! Differences where MPFR 4.2.2 is wrong, each with its proof.
//!
//! A difference belongs here only if a second method shows that Plimsoll is right. They are counted and
//! printed apart from the others.

use crate::operations::OPERATIONS;
use crate::{Answer, Question};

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

/// One product is zero, the other one is not and lies outside of the exponent range, and MPFR doesn't notice
/// that.
fn ignores_the_range(question: &Question, ours: &Answer, theirs: &Answer) -> bool {
    let product = |i: usize| {
        let (a, b) = (&question.floats[i], &question.floats[i + 1]);
        Some(a.exponent()? + b.exponent()?)
    };
    let range = question.range;
    // A product of two fractions from 1/2 to 1 can have an exponent that is lower by one.
    let is_out = |e: i64| e - 1 < range.min() || e > range.max();
    let is_zero = |i: usize| question.floats[i].is_zero() || question.floats[i + 1].is_zero();
    let is_case = product(0).is_some_and(is_out) && is_zero(2)
        || product(2).is_some_and(is_out) && is_zero(0);
    is_case && ours.flags & OUT_OF_RANGE != 0 && theirs.flags & OUT_OF_RANGE == 0
}

const FMMA: &str = "A product that is not zero but smaller than the exponent range allows, plus zero, gives \
                    0 without the flag for underflow, even where the rounding goes away from 0. The product \
                    of two numbers other than 0 is not 0, and with a wider range MPFR agrees.";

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
    Fault { name: "fmma", proof: FMMA, explains: ignores_the_range },
    Fault { name: "fmms", proof: FMMA, explains: ignores_the_range },
];

/// The place of the fault in the list that explains this difference.
#[must_use]
pub fn find(question: &Question, ours: &Answer, theirs: &Answer) -> Option<usize> {
    let name = OPERATIONS[question.operation].name;
    FAULTS.iter().position(|fault| fault.name == name && (fault.explains)(question, ours, theirs))
}
