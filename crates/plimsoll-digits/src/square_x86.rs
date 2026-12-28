//! Squaring, for x86-64 processors with two chains of carries. rows_x86.rs says why that needs machine code.
//!
//! The rows of a square all have different lengths. With one loop for all of them, the processor would guess the
//! end of each row wrong, and that takes as long as the work itself for short numbers. Safe Rust with rows of
//! eight different fixed sizes was measured too, and took 1.6 times as long as GMP.
//!
//! This is GMP 6.3.0, mpn/x86_64/coreibwl/sqr_basecase.asm, from the second row on. The loop is written once here
//! instead of eight times, compares and jumps take the place of the jump table, and the first row is safe Rust.
//! Copyright 2015, 2017 Free Software Foundation, Inc. LGPL-3.0-or-later. Contributed to the GNU project by
//! Torbjörn Granlund.
#![allow(unsafe_code)]

use crate::basic::multiply_digit;
use std::arch::asm;

/// The end of a row, after which the next one starts. rcx is 0 here.
macro_rules! end_of_row {
    () => {
        concat!(
            "40:\n",
            "adox {w0}, [{out}]\n",
            "adox {w1}, rcx\n",
            "mov [{out}], {w0}\n",
            "adc {w1}, rcx\n",
            "mov [{out} + 8], {w1}\n",
        )
    };
}

/// The loop over eight digits. A row whose length isn't a multiple of eight enters it at one of the labels 70 to 77.
/// The last one has its own name in one place, because it is the only one that is jumped to from above.
macro_rules! loop_of_square {
    ($label:literal) => {
        concat!(
            ".p2align 4\n",
            "50:\n",
            "adox {w2}, [{out} - 8]\n",
            "adcx {w0}, {w3}\n",
            "mov [{out} - 8], {w2}\n",
            "jrcxz 40b\n",
            "71:\n",
            "mulx {w3}, {w2}, [{a} + 8]\n",
            "adox {w0}, [{out}]\n",
            "lea ecx, [rcx + 8]\n",
            "70:\n",
            "mov [{out}], {w0}\n",
            $label,
            "adcx {w2}, {w1}\n",
            "mulx {w1}, {w0}, [{a} + 16]\n",
            "adcx {w0}, {w3}\n",
            "adox {w2}, [{out} + 8]\n",
            "mov [{out} + 8], {w2}\n",
            "mulx {w3}, {w2}, [{a} + 24]\n",
            "lea {a}, [{a} + 64]\n",
            "76:\n",
            "adcx {w2}, {w1}\n",
            "adox {w0}, [{out} + 16]\n",
            "mov [{out} + 16], {w0}\n",
            "75:\n",
            "mulx {w1}, {w0}, [{a} - 32]\n",
            "adox {w2}, [{out} + 24]\n",
            "adcx {w0}, {w3}\n",
            "mov [{out} + 24], {w2}\n",
            "74:\n",
            "mulx {w3}, {w2}, [{a} - 24]\n",
            "adcx {w2}, {w1}\n",
            "adox {w0}, [{out} + 32]\n",
            "mov [{out} + 32], {w0}\n",
            "73:\n",
            "mulx {w1}, {w0}, [{a} - 16]\n",
            "adox {w2}, [{out} + 40]\n",
            "adcx {w0}, {w3}\n",
            "mov [{out} + 40], {w2}\n",
            "72:\n",
            "adox {w0}, [{out} + 48]\n",
            "mulx {w3}, {w2}, [{a} - 8]\n",
            "mov [{out} + 48], {w0}\n",
            "lea {out}, [{out} + 64]\n",
            "adcx {w2}, {w1}\n",
            "mulx {w1}, {w0}, [{a}]\n",
            "jmp 50b\n",
        )
    };
}

/// `out = a * a` for at least four digits. `out` has room for twice as many.
#[allow(clippy::too_many_lines, reason = "one block of machine code can't be cut into functions")]
pub(crate) fn square_rows(out: &mut [u64], a: &[u64]) {
    let n = a.len();
    // These lines are what makes the block sound.
    assert!((4..1 << 32).contains(&n));
    let out = &mut out[..2 * n];
    // The square of the first digit, and twice its products with all others. What the doubling cuts off, the next
    // row adds: its own digit, if the top bit of the one before is set.
    let (low, high) = a[0].carrying_mul(a[0], 0);
    out[0] = low;
    out[n] = multiply_digit(&mut out[1..n], &a[1..], a[0] << 1, high);
    let left = (((n - 3) & !7) as isize).wrapping_neg();
    // SAFETY: Row i, for i from 1 to n - 1, reads the digits of `a` from i - 1 on, reads and writes those of `out` from
    // 2 * i to n + i - 1, and writes the one at n + i, which is at most 2 * n - 1. `left` counts the rounds of eight
    // digits, which are one fewer after every eight rows. The counter has 32 bits, and n is below 2^32. The last three
    // rows are written out, and end the block. Nothing else is touched, not even the stack. This module is compiled
    // only for processors that are known to have `adx` and `bmi2`.
    unsafe {
        asm!(
            "xor ecx, ecx",
            "cmp {rest:e}, 7\n",
            "je 87f\n",
            "cmp {rest:e}, 0\n",
            "je 80f\n",
            "cmp {rest:e}, 1\n",
            "je 81f\n",
            "cmp {rest:e}, 2\n",
            "je 82f\n",
            "cmp {rest:e}, 3\n",
            "je 83f\n",
            "cmp {rest:e}, 4\n",
            "je 84f\n",
            "cmp {rest:e}, 5\n",
            "je 85f\n",
            "jmp 86f\n",
            end_of_row!(),
            "87:\n",
            "lea {a}, [{a} + 8 * {left} - 64]\n",
            "mov ecx, {left:e}\n",
            "lea {out}, [{out} + 8 * {left} - 56]\n",
            "mov {w1}, [{a} ]\n",
            "mov rdx, [{a} + 8]\n",
            "shrx {w0}, {w1}, {bit}\n",
            "sarx {w1}, {w1}, {bit}\n",
            "and {w1}, rdx\n",
            "mulx {w3}, {w2}, rdx\n",
            "lea rdx, [{w0} + 2 * rdx]\n",
            "jmp 77f\n",
            loop_of_square!(""),
            end_of_row!(),
            "80:\n",
            "lea {a}, [{a} + 8 * {left} - 64]\n",
            "mov ecx, {left:e}\n",
            "lea {out}, [{out} + 8 * {left} - 56]\n",
            "mov {w3}, [{a} - 8]\n",
            "mov rdx, [{a} ]\n",
            "shrx {w2}, {w3}, {bit}\n",
            "sarx {w3}, {w3}, {bit}\n",
            "and {w3}, rdx\n",
            "mulx {w1}, {w0}, rdx\n",
            "lea rdx, [{w2} + 2 * rdx]\n",
            "adcx {w0}, {w3}\n",
            "mulx {w3}, {w2}, [{a} + 8]\n",
            "adox {w0}, [{out}]\n",
            "jmp 70b\n",
            loop_of_square!(""),
            end_of_row!(),
            "81:\n",
            "lea {a}, [{a} + 8 * {left}]\n",
            "mov ecx, {left:e}\n",
            "lea {left}, [{left} + 8]\n",
            "lea {out}, [{out} + 8 * {left} - 56]\n",
            "mov {w1}, [{a} - 16]\n",
            "mov rdx, [{a} - 8]\n",
            "shrx {w0}, {w1}, {bit}\n",
            "sarx {w1}, {w1}, {bit}\n",
            "and {w1}, rdx\n",
            "mulx {w3}, {w2}, rdx\n",
            "lea rdx, [{w0} + 2 * rdx]\n",
            "adcx {w2}, {w1}\n",
            "mulx {w1}, {w0}, [{a}]\n",
            "adox {w2}, [{out} - 8]\n",
            "adcx {w0}, {w3}\n",
            "mov [{out} - 8], {w2}\n",
            "jmp 71b\n",
            loop_of_square!(""),
            end_of_row!(),
            "82:\n",
            "lea {a}, [{a} + 8 * {left}]\n",
            "or ecx, {left:e}\n",
            "jz 60f\n",
            "lea {out}, [{out} + 8 * {left} - 56]\n",
            "mov {w3}, [{a} - 24]\n",
            "mov rdx, [{a} - 16]\n",
            "shrx {w2}, {w3}, {bit}\n",
            "sarx {w3}, {w3}, {bit}\n",
            "and {w3}, rdx\n",
            "mulx {w1}, {w0}, rdx\n",
            "lea rdx, [{w2} + 2 * rdx]\n",
            "adcx {w0}, {w3}\n",
            "jmp 72b\n",
            loop_of_square!(""),
            end_of_row!(),
            "83:\n",
            "lea {a}, [{a} + 8 * {left}]\n",
            "mov ecx, {left:e}\n",
            "lea {out}, [{out} + 8 * {left} - 56]\n",
            "mov {w1}, [{a} - 32]\n",
            "mov rdx, [{a} - 24]\n",
            "shrx {w0}, {w1}, {bit}\n",
            "sarx {w1}, {w1}, {bit}\n",
            "and {w1}, rdx\n",
            "mulx {w3}, {w2}, rdx\n",
            "lea rdx, [{w0} + 2 * rdx]\n",
            "adcx {w2}, {w1}\n",
            "jmp 73b\n",
            loop_of_square!(""),
            end_of_row!(),
            "84:\n",
            "lea {a}, [{a} + 8 * {left}]\n",
            "mov ecx, {left:e}\n",
            "lea {out}, [{out} + 8 * {left} - 56]\n",
            "mov {w3}, [{a} - 40]\n",
            "mov rdx, [{a} - 32]\n",
            "shrx {w2}, {w3}, {bit}\n",
            "sarx {w3}, {w3}, {bit}\n",
            "and {w3}, rdx\n",
            "mulx {w1}, {w0}, rdx\n",
            "lea rdx, [{w2} + 2 * rdx]\n",
            "adcx {w0}, {w3}\n",
            "jmp 74b\n",
            loop_of_square!(""),
            end_of_row!(),
            "85:\n",
            "lea {a}, [{a} + 8 * {left}]\n",
            "mov ecx, {left:e}\n",
            "lea {out}, [{out} + 8 * {left} - 56]\n",
            "mov {w1}, [{a} - 48]\n",
            "mov rdx, [{a} - 40]\n",
            "shrx {w0}, {w1}, {bit}\n",
            "sarx {w1}, {w1}, {bit}\n",
            "and {w1}, rdx\n",
            "mulx {w3}, {w2}, rdx\n",
            "lea rdx, [{w0} + 2 * rdx]\n",
            "adcx {w2}, {w1}\n",
            "jmp 75b\n",
            loop_of_square!(""),
            end_of_row!(),
            "86:\n",
            "lea {a}, [{a} + 8 * {left}]\n",
            "mov ecx, {left:e}\n",
            "lea {out}, [{out} + 8 * {left} - 56]\n",
            "mov {w3}, [{a} - 56]\n",
            "mov rdx, [{a} - 48]\n",
            "shrx {w2}, {w3}, {bit}\n",
            "sarx {w3}, {w3}, {bit}\n",
            "and {w3}, rdx\n",
            "mulx {w1}, {w0}, rdx\n",
            "lea rdx, [{w2} + 2 * rdx]\n",
            "adcx {w0}, {w3}\n",
            "mulx {w3}, {w2}, [{a} - 40]\n",
            "jmp 76b\n",
            loop_of_square!("77:\n"),
            "60:\n",
            "lea {out}, [{out} - 64]\n",
            "mov {w3}, [{a} - 24]\n",
            "mov rdx, [{a} - 16]\n",
            "shrx {w2}, {w3}, {bit}\n",
            "sarx {w3}, {w3}, {bit}\n",
            "and {w3}, rdx\n",
            "mulx {w1}, {w0}, rdx\n",
            "lea rdx, [{w2} + 2 * rdx]\n",
            "adcx {w0}, {w3}\n",
            "adox {w0}, [{out} + 56]\n",
            "mulx {w3}, {w2}, [{a} - 8]\n",
            "mov [{out} + 56], {w0}\n",
            "adcx {w2}, {w1}\n",
            "mulx {w1}, {left}, [{a}]\n",
            "adox {w2}, [{out} + 64]\n",
            "adcx {left}, {w3}\n",
            "mov [{out} + 64], {w2}\n",
            "adox {left}, [{out} + 72]\n",
            "adox {w1}, rcx\n",
            "adc {w1}, rcx\n",
            "mov [{out} + 80], {w1}\n",
            "mov {w1}, [{a} - 16]\n",
            "mov rdx, [{a} - 8]\n",
            "shrx {w0}, {w1}, {bit}\n",
            "sarx {w1}, {w1}, {bit}\n",
            "and {w1}, rdx\n",
            "mulx {w3}, {w2}, rdx\n",
            "lea rdx, [{w0} + 2 * rdx]\n",
            "adcx {w2}, {w1}\n",
            "mulx {bit}, {w0}, [{a}]\n",
            "adox {w2}, {left}\n",
            "adcx {w0}, {w3}\n",
            "mov [{out} + 72], {w2}\n",
            "adox {w0}, [{out} + 80]\n",
            "adox {bit}, rcx\n",
            "mov [{out} + 80], {w0}\n",
            "adc {bit}, rcx\n",
            "mov {w3}, [{a} - 8]\n",
            "mov rdx, [{a}]\n",
            "sar {w3}, 63\n",
            "and {w3}, rdx\n",
            "mulx {w1}, {w0}, rdx\n",
            "adcx {w0}, {w3}\n",
            "adox {w0}, {bit}\n",
            "mov [{out} + 88], {w0}\n",
            "adcx {w1}, rcx\n",
            "adox {w1}, rcx\n",
            "mov [{out} + 96], {w1}\n",
            a = inout(reg) a.as_ptr().add(n - 1) => _,
            out = inout(reg) out.as_mut_ptr().add(n - 1) => _,
            left = inout(reg) left => _,
            rest = in(reg) (n + 6) % 8,
            bit = inout(reg) 63u64 => _,
            w0 = out(reg) _,
            w1 = out(reg) _,
            w2 = out(reg) _,
            w3 = out(reg) _,
            out("rcx") _,
            out("rdx") _,
            options(nostack),
        );
    }
}

#[cfg(test)]
mod tests {
    use crate::basic::add_rows;
    use plimsoll_base::Random;

    #[test]
    fn machine_code_agrees_with_the_safe_loops() {
        let mut random = Random::new(10);
        for i in 0..5_000 {
            let n = 4 + i % 61;
            let a = random.digits(n, i % 3);
            // One more digit shows whether something is written behind the end.
            let (mut fast, mut safe) = (random.digits(2 * n + 1, 0), vec![0; 2 * n + 1]);
            safe[2 * n] = fast[2 * n];
            super::square_rows(&mut fast, &a);
            add_rows(&mut safe, &a, &a);
            assert_eq!(fast, safe, "{n} digits");
        }
    }
}
