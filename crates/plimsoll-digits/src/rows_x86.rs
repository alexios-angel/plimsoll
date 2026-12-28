//! Adding and subtracting a multiple of a list, for x86-64 processors with two chains of carries.
//!
//! Since Broadwell (2014) and Zen (2017), `mulx` leaves the flags alone, while `adcx` and `adox` each use a flag
//! of their own. So one chain adds the upper halves of the products to the lower ones, and another adds the list,
//! at the same time. Rust has no way to say that: the safe loops, which are in basic.rs, take 1.5 to 2.5 times
//! as long. They stay for all other processors, and the test compares the two.
//!
//! The loops are those of GMP 6.3.0, mpn/x86_64/alderlake/addmul_1.asm and submul_1.asm, with the instructions in
//! the same order. The code around them is new. `add_rows` and `add_multiple` leave short lists to the safe loops.
//! Copyright 2012, 2013, 2022 Free Software Foundation, Inc. LGPL-3.0-or-later. Contributed to the GNU project by
//! Torbjörn Granlund.
#![allow(unsafe_code)]

use std::arch::asm;

/// The first digits of a row, as many as don't fill a round of four, and the way into the loop.
macro_rules! start_of_add {
    (0) => {
        concat!(
            "mulx {a1}, {a0}, [{a}]\n",
            "mulx {b1}, {b0}, [{a} + 8]\n",
            "mulx {c1}, {c0}, [{a} + 16]\n",
            "lea {sum}, [{sum} - 16]\n",
            "jmp 32f\n",
        )
    };
    (1) => {
        concat!(
            "mulx {d1}, {d0}, [{a}]\n",
            "mulx {a1}, {a0}, [{a} + 8]\n",
            "mulx {b1}, {b0}, [{a} + 16]\n",
            "lea rcx, [rcx - 1]\n",
            "lea {a}, [{a} + 8]\n",
            "lea {sum}, [{sum} - 8]\n",
            "jmp 31f\n",
        )
    };
    (2) => {
        concat!(
            "mulx {c1}, {c0}, [{a}]\n",
            "mulx {d1}, {d0}, [{a} + 8]\n",
            "mulx {a1}, {a0}, [{a} + 16]\n",
            "lea rcx, [rcx - 2]\n",
            "lea {a}, [{a} + 16]\n",
            "jmp 30f\n",
        )
    };
    (3) => {
        concat!(
            "mulx {b1}, {b0}, [{a}]\n",
            "mulx {c1}, {c0}, [{a} + 8]\n",
            "mulx {d1}, {d0}, [{a} + 16]\n",
            "lea rcx, [rcx + 1]\n",
            "lea {a}, [{a} - 8]\n",
            "lea {sum}, [{sum} - 24]\n",
            "jmp 33f\n",
        )
    };
}

/// The loop over four digits, and the end of the row. The top digit is then in d1, rcx is 0, `a` is behind the last
/// digit, and `sum` is two digits before that.
macro_rules! loop_of_add {
    () => {
        concat!(
            ".p2align 4\n",
            "50:\n",
            "mulx {a1}, {a0}, [{a}]\n",
            "adcx {c0}, {b1}\n",
            "mov [{sum} - 8], {b0}\n",
            "30:\n",
            "adox {c0}, [{sum}]\n",
            "mulx {b1}, {b0}, [{a} + 8]\n",
            "adcx {d0}, {c1}\n",
            "mov [{sum}], {c0}\n",
            "31:\n",
            "adox {d0}, [{sum} + 8]\n",
            "mulx {c1}, {c0}, [{a} + 16]\n",
            "adcx {a0}, {d1}\n",
            "mov [{sum} + 8], {d0}\n",
            "32:\n",
            "adox {a0}, [{sum} + 16]\n",
            "mulx {d1}, {d0}, [{a} + 24]\n",
            "adcx {b0}, {a1}\n",
            "mov [{sum} + 16], {a0}\n",
            "33:\n",
            "adox {b0}, [{sum} + 24]\n",
            "lea {a}, [{a} + 32]\n",
            "lea {sum}, [{sum} + 32]\n",
            "lea rcx, [rcx - 4]\n",
            "jrcxz 40f\n",
            "jmp 50b\n",
            "40:\n",
            "adcx {c0}, {b1}\n",
            "mov [{sum} - 8], {b0}\n",
            "adox {c0}, [{sum}]\n",
            "adcx {d0}, {c1}\n",
            "mov [{sum}], {c0}\n",
            "adox {d0}, [{sum} + 8]\n",
            "adcx {d1}, rcx\n",
            "adox {d1}, rcx\n",
            "mov [{sum} + 8], {d0}\n",
        )
    };
}

/// All rows of [`add_rows`] for lists whose length is `$rest` more than a multiple of four.
macro_rules! rows {
    ($rest:tt, $sum:expr, $a:expr, $state:expr) => {
        asm!(
            "60:",
            "mov rdx, [{state}]",
            "mov rdx, [rdx]",
            // This clears both carry flags, and nothing after it changes them but adcx and adox.
            "xor ecx, ecx",
            "mov rcx, [{state} + 24]",
            start_of_add!($rest),
            loop_of_add!(),
            "mov [{sum} + 16], {d1}",
            "add {a}, [{state} + 16]",
            "add {sum}, [{state} + 16]",
            "lea {sum}, [{sum} + 24]",
            "mov rcx, [{state}]",
            "lea rcx, [rcx + 8]",
            "mov [{state}], rcx",
            "cmp rcx, [{state} + 8]",
            "jne 60b",
            a = inout(reg) $a => _,
            sum = inout(reg) $sum => _,
            state = in(reg) $state,
            a0 = out(reg) _,
            a1 = out(reg) _,
            b0 = out(reg) _,
            b1 = out(reg) _,
            c0 = out(reg) _,
            c1 = out(reg) _,
            d0 = out(reg) _,
            d1 = out(reg) _,
            out("rcx") _,
            out("rdx") _,
            options(nostack),
        )
    };
}

/// `out += a * b`, row by row. The digits of `out` from `a.len()` on are overwritten, so they have to be 0 or not
/// yet used.
#[inline]
pub(crate) fn add_rows(out: &mut [u64], a: &[u64], b: &[u64]) {
    if a.len() < 3 {
        return crate::basic::add_rows(out, a, b);
    }
    if b.is_empty() {
        return;
    }
    // This line is what makes the blocks sound: they write exactly these digits.
    let out = &mut out[..a.len() + b.len()];
    // Too few registers are free to hold these: the place in b, its end, how far to go back after a row, in bytes,
    // and the counter of the loop.
    let ends = b.as_ptr_range();
    let back = (8 * a.len()).wrapping_neg();
    let mut state = [ends.start.expose_provenance(), ends.end.addr(), back, a.len()];
    let (rest, a) = (a.len() % 4, a.as_ptr());
    let (sum, state) = (out.as_mut_ptr(), state.as_mut_ptr());
    // SAFETY: Row i is `add_multiple` for the digits of `out` from i on, and also writes the digit a.len() above.
    // There are b.len() rows, because the pointer into `b` moves by one digit and has not reached its end when a
    // row begins. So nothing outside of `out[..a.len() + b.len()]` is written, and nothing outside of `a` and `b`
    // is read. The four numbers in `state` belong to this call.
    unsafe {
        match rest {
            0 => rows!(0, sum, a, state),
            1 => rows!(1, sum, a, state),
            2 => rows!(2, sum, a, state),
            _ => rows!(3, sum, a, state),
        }
    }
}

/// `sum += a * digit` over the length of `a`. The top digit comes back.
///
/// ```
/// let mut sum = [1, 0];
/// assert_eq!(plimsoll_digits::add_multiple(&mut sum, &[u64::MAX, 1], 2), 0);
/// assert_eq!(sum, [u64::MAX, 3]);
/// ```
#[inline]
pub fn add_multiple(sum: &mut [u64], a: &[u64], digit: u64) -> u64 {
    if a.len() < 3 {
        return crate::basic::add_multiple(sum, a, digit);
    }
    // The block reads and writes as many digits of `sum` as `a` has, so this line is what makes it sound.
    let sum = &mut sum[..a.len()];
    let carry;
    // SAFETY: The block goes once over the a.len() digits of `a`, which it only reads, and of `sum`, which has the
    // same length and is borrowed mutably. It enters the loop, which does four digits, at the place that leaves a
    // multiple of four: the counter in rcx is then such a multiple, goes down by 4 each time, and ends the loop at
    // 0. Digits are read ahead, but only in a round that also uses them. Nothing else is touched, not even the
    // stack. This module is compiled only for processors that are known to have `adx` and `bmi2`.
    unsafe {
        asm!(
            "mov {t:e}, ecx",
            "and {t:e}, 3",
            "jz 20f",
            "cmp {t:e}, 2",
            "jb 21f",
            "je 22f",
            // Three digits first. Each xor clears both carry flags, and nothing after it changes them but adcx
            // and adox.
            "xor {t:e}, {t:e}",
            start_of_add!(3),
            "20:",
            "xor {t:e}, {t:e}",
            start_of_add!(0),
            "22:",
            "xor {t:e}, {t:e}",
            start_of_add!(2),
            "21:",
            "xor {t:e}, {t:e}",
            start_of_add!(1),
            loop_of_add!(),
            a = inout(reg) a.as_ptr() => _,
            sum = inout(reg) sum.as_mut_ptr() => _,
            t = out(reg) _,
            a0 = out(reg) _,
            a1 = out(reg) _,
            b0 = out(reg) _,
            b1 = out(reg) _,
            c0 = out(reg) _,
            c1 = out(reg) _,
            d0 = out(reg) _,
            d1 = out(reg) carry,
            inout("rcx") a.len() => _,
            in("rdx") digit,
            options(nostack),
        );
    }
    carry
}

/// `rest -= a * digit` over the length of `a`. What has to be borrowed above comes back.
///
/// ```
/// let mut rest = [0, 5];
/// assert_eq!(plimsoll_digits::subtract_multiple(&mut rest, &[1, 1], 2), 0);
/// assert_eq!(rest, [u64::MAX - 1, 2]);
/// ```
#[inline]
pub fn subtract_multiple(rest: &mut [u64], a: &[u64], digit: u64) -> u64 {
    if a.is_empty() {
        return 0;
    }
    // As above, this line is what makes the block sound.
    let rest = &mut rest[..a.len()];
    let borrow;
    // SAFETY: As in `add_multiple`: one pass over the a.len() digits of both, with a counter that is a multiple of
    // four when the loop first looks at it, and ends it at 0.
    //
    // It adds the inverted product and 1, which is the same as subtracting. The 1 is the carry that `stc` sets.
    unsafe {
        asm!(
            "xor {low:e}, {low:e}",
            "test cl, 1",
            "jz 20f",
            "mulx {one}, {low}, [{a}]",
            "test cl, 2",
            "stc",
            "jz 21f",
            "lea rcx, [rcx + 1]",
            "lea {a}, [{a} + 16]",
            "lea {rest}, [{rest} + 16]",
            "jmp 31f",
            "21:",
            "lea rcx, [rcx + 3]",
            "jmp 33f",
            "20:",
            "mulx {two}, {low}, [{a}]",
            "test cl, 2",
            "stc",
            "jz 22f",
            "lea {a}, [{a} + 8]",
            "lea {rest}, [{rest} + 8]",
            "lea rcx, [rcx + 2]",
            "jmp 32f",
            "22:",
            "lea {a}, [{a} + 24]",
            "lea {rest}, [{rest} + 24]",
            "jmp 30f",
            ".p2align 4",
            "50:",
            "lea {a}, [{a} + 32]",
            "lea {rest}, [{rest} + 32]",
            "mulx {two}, {low}, [{a} - 24]",
            "adox {low}, {one}",
            "30:",
            "not {low}",
            "adcx {low}, [{rest} - 24]",
            "mov [{rest} - 24], {low}",
            "mulx {one}, {low}, [{a} - 16]",
            "adox {low}, {two}",
            "31:",
            "not {low}",
            "adcx {low}, [{rest} - 16]",
            "mov [{rest} - 16], {low}",
            "mulx {two}, {low}, [{a} - 8]",
            "adox {low}, {one}",
            "32:",
            "not {low}",
            "adcx {low}, [{rest} - 8]",
            "mov [{rest} - 8], {low}",
            "mulx {one}, {low}, [{a}]",
            "adox {low}, {two}",
            "33:",
            "not {low}",
            "adcx {low}, [{rest}]",
            "mov [{rest}], {low}",
            "lea rcx, [rcx - 4]",
            "jrcxz 40f",
            "jmp 50b",
            "40:",
            "adox {one}, rcx",
            "sbb {one}, -1",
            a = inout(reg) a.as_ptr() => _,
            rest = inout(reg) rest.as_mut_ptr() => _,
            low = out(reg) _,
            one = out(reg) borrow,
            two = out(reg) _,
            inout("rcx") a.len() => _,
            in("rdx") digit,
            options(nostack),
        );
    }
    borrow
}

#[cfg(test)]
mod tests {
    use crate::basic;
    use plimsoll_base::Random;

    #[test]
    fn machine_code_agrees_with_the_safe_loops() {
        let mut random = Random::new(9);
        for i in 0..20_000 {
            let count = i % 41;
            let a = random.digits(count, i % 3);
            let digit = [random.word(), u64::MAX, 0, 1][i % 7 % 4];
            // Two more digits show whether something is written behind the end.
            let start = random.digits(count + 2, i / 3 % 3);
            let (mut fast, mut safe) = (start.clone(), start.clone());
            let carries = (
                super::add_multiple(&mut fast, &a, digit),
                basic::add_multiple(&mut safe, &a, digit),
            );
            assert_eq!((carries.0, &fast), (carries.1, &safe), "{count} digits, sum");
            let (mut fast, mut safe) = (start.clone(), start);
            let borrows = (
                super::subtract_multiple(&mut fast, &a, digit),
                basic::subtract_multiple(&mut safe, &a, digit),
            );
            assert_eq!((borrows.0, &fast), (borrows.1, &safe), "{count} digits, difference");
            let b = random.digits(1 + i % 11, i / 5 % 3);
            let mut fast = random.digits(count + b.len() + 1, 0);
            let mut safe = fast.clone();
            super::add_rows(&mut fast, &a, &b);
            basic::add_rows(&mut safe, &a, &b);
            assert_eq!(fast, safe, "{count} by {} digits", b.len());
        }
    }
}
