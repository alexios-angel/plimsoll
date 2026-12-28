# The functions of MPFR 4.2.2

MPFR's manual describes 349 functions and macros. A script made this list from it, and it fails when one is left over. In C, all names start with `mpfr_`.

| Where they stand | Functions |
|---|---|
| [✅ They work in Rust](#-they-work-in-rust) | 188 |
| [⛵ Next: constants and elementary functions](#-next-constants-and-elementary-functions) | 70 |
| [🌊 Then: special functions](#-then-special-functions) | 20 |
| [🧭 After that: output, files and random numbers](#-after-that-output-files-and-random-numbers) | 21 |
| [🐚 Perhaps one day](#-perhaps-one-day) | 6 |
| [⚓ Not needed here](#-not-needed-here) | 44 |

- **Many C names become one function here.** C needs `add`, `add_ui`, `add_d` and `add_z` for different kinds of numbers. In Rust, all of them become a `Float` without any error, so one `add` is enough.
- **In Python,** functions are methods of a `Context`, with mpmath's names: `add` is `c.fadd`, `to_text` is `c.nstr`, `sum` is `c.fsum`. What mpmath doesn't have keeps MPFR's name.
- **A sixth rounding mode, "faithful" (`MPFR_RNDF`), is refused too.** MPFR calls it experimental, and its results aren't fully defined, so nothing could check them.
- **Random numbers** take their random bits from the caller. MPFR takes them from GMP's generators, so the tests need a copy of one of those to compare the results bit by bit.

## ✅ They work in Rust

| Group | Used for | In Plimsoll | In MPFR |
|---|---|---|---|
| Create, copy, swap (12) | making numbers, zeros, infinities, NaN | `Float::from`, `from_f64`, `from_integer`, `from_fraction`, `from_text`, `round`, `Float::nan`, `Float::infinity`, `Float::zero`; Rust's `clone` and `std::mem::swap` | `init_set` `init_set_d` `init_set_q` `init_set_si` `init_set_str` `init_set_ui` `init_set_z` `set` `set_inf` `set_nan` `set_zero` `swap` |
| Precision of a number (9) | asking for or changing precision, exponent and sign | `Float::precision`, `min_precision`, `exponent`, `is_negative`; `round`, `with_exponent`, `with_sign`, `copy_sign` | `copysign` `get_exp` `get_prec` `min_prec` `prec_round` `set_exp` `set_prec` `setsign` `signbit` |
| From whole numbers, doubles, fractions, text (15) | getting values in | `from_f64`, `Float::from`, `from_integer` (which takes a power of two as well), `from_fraction`, `from_text`, `from_text_start` | `set_d` `set_flt` `set_q` `set_si` `set_si_2exp` `set_sj` `set_sj_2exp` `set_str` `set_ui` `set_ui_2exp` `set_uj` `set_uj_2exp` `set_z` `set_z_2exp` `strtofr` |
| To whole numbers, doubles, fractions, text (21) | getting values out | `Float::to_f64`, `to_f32`; `to_f64_and_exponent`, `fraction_and_exponent`, `to_integer`, `to_integer_and_exponent`, `to_i64` and `fits_i64` and the same for other types, `to_fraction`, `to_text`, `digits_needed` | `fits_intmax_p` `fits_sint_p` `fits_slong_p` `fits_sshort_p` `fits_uint_p` `fits_uintmax_p` `fits_ulong_p` `fits_ushort_p` `frexp` `get_d` `get_d_2exp` `get_flt` `get_q` `get_si` `get_sj` `get_str` `get_str_ndigits` `get_ui` `get_uj` `get_z` `get_z_2exp` |
| Add, subtract, multiply, divide (39) | everything; most are one operation for several argument types | `add`, `sub`, `mul`, `sqr`, `div`, `abs`, `neg`, `dim`, `scale` (by a power of two), `add_fraction`, `sub_fraction`, `mul_fraction`, `div_fraction` | `abs` `add` `add_d` `add_q` `add_si` `add_ui` `add_z` `d_div` `d_sub` `dim` `div` `div_2si` `div_2ui` `div_d` `div_q` `div_si` `div_ui` `div_z` `mul` `mul_2si` `mul_2ui` `mul_d` `mul_q` `mul_si` `mul_ui` `mul_z` `neg` `si_div` `si_sub` `sqr` `sub` `sub_d` `sub_q` `sub_si` `sub_ui` `sub_z` `ui_div` `ui_sub` `z_sub` |
| Roots (3) | geometry, norms, and inside other functions | `sqrt`, `rec_sqrt` | `rec_sqrt` `sqrt` `sqrt_ui` |
| Several operations, rounded once (7) | linear algebra and exact error terms | `fma`, `fms`, `fmma`, `fmms`, `hypot`, `sum`, `dot` | `dot` `fma` `fmma` `fmms` `fms` `hypot` `sum` |
| Compare (26) | sorting, branching, tests for NaN and zero | `==`, `<` and so on; `compare`, `compare_abs`, `compare_fraction`, `total_order`, `min`, `max`, `Float::is_nan`, `is_infinite`, `is_finite`, `is_regular`, `is_zero` | `cmp` `cmp_d` `cmp_q` `cmp_si` `cmp_si_2exp` `cmp_ui` `cmp_ui_2exp` `cmp_z` `cmpabs` `cmpabs_ui` `equal_p` `greater_p` `greaterequal_p` `inf_p` `less_p` `lessequal_p` `lessgreater_p` `max` `min` `nan_p` `number_p` `regular_p` `sgn` `total_order_p` `unordered_p` `zero_p` |
| Neighbours (3) | the next number up or down; interval bounds | `next_above`, `next_below`, `next_toward` | `nextabove` `nextbelow` `nexttoward` |
| Whole and fractional part, remainders (19) | rounding to whole numbers, periodic arguments | `to_whole` rounds once, `to_whole_first` like `rint_floor` and its relatives, `is_whole`, `fraction_of`, `split`, `fmod`, `fmod_quotient`, `remainder`, `remainder_quotient` | `ceil` `floor` `fmod` `fmod_ui` `fmodquo` `frac` `integer_p` `modf` `remainder` `remquo` `rint` `rint_ceil` `rint_floor` `rint_round` `rint_roundeven` `rint_trunc` `round` `roundeven` `trunc` |
| Flags, exponent range, subnormals (34) | noticing overflow and the like; imitating IEEE formats | `c.flags`, `c.exponents`, `ExponentRange::WIDEST`, `check_range`, `subnormalize` | `check_range` `clear_divby0` `clear_erangeflag` `clear_flags` `clear_inexflag` `clear_nanflag` `clear_overflow` `clear_underflow` `divby0_p` `erangeflag_p` `flags_clear` `flags_restore` `flags_save` `flags_set` `flags_test` `get_emax` `get_emax_max` `get_emax_min` `get_emin` `get_emin_max` `get_emin_min` `inexflag_p` `nanflag_p` `overflow_p` `set_divby0` `set_emax` `set_emin` `set_erangeflag` `set_inexflag` `set_nanflag` `set_overflow` `set_underflow` `subnormalize` `underflow_p` |

## ⛵ Next: constants and elementary functions

| Group | Used for | Functions |
|---|---|---|
| Constants (4) | pi, log 2, Euler's and Catalan's constant | `const_catalan` `const_euler` `const_log2` `const_pi` |
| Exponentials (6) | growth, probabilities; the -1 variants stay exact near 0 | `exp` `exp10` `exp10m1` `exp2` `exp2m1` `expm1` |
| Logarithms (7) | the inverse; the +1 variants stay exact near 1 | `log` `log10` `log10p1` `log1p` `log2` `log2p1` `log_ui` |
| Powers and other roots (15) | powers with real and whole exponents, compound interest | `cbrt` `compound_si` `pow` `pow_si` `pow_sj` `pow_ui` `pow_uj` `pow_z` `pown` `powr` `root` `rootn_si` `rootn_ui` `ui_pow` `ui_pow_ui` |
| Trigonometric, in radians, turns and half turns (25) | angles, waves, rotations | `acos` `acospi` `acosu` `asin` `asinpi` `asinu` `atan` `atan2` `atan2pi` `atan2u` `atanpi` `atanu` `cos` `cospi` `cosu` `cot` `csc` `sec` `sin` `sin_cos` `sinpi` `sinu` `tan` `tanpi` `tanu` |
| Hyperbolic (10) | catenaries, relativity, statistics | `acosh` `asinh` `atanh` `cosh` `coth` `csch` `sech` `sinh` `sinh_cosh` `tanh` |
| Arithmetic-geometric mean (1) | elliptic integrals, fast logarithms | `agm` |
| Can this be rounded? (2) | for people who write their own functions | `can_round` `print_rnd_mode` |

## 🌊 Then: special functions

| Group | Used for | Functions |
|---|---|---|
| Gamma and relatives (7) | factorials, statistics | `beta` `digamma` `fac_ui` `gamma` `gamma_inc` `lgamma` `lngamma` |
| Zeta, Ei, Li2 (4) | number theory, physics | `eint` `li2` `zeta` `zeta_ui` |
| Error functions (2) | the normal distribution | `erf` `erfc` |
| Bessel and Airy (7) | waves in drums, pipes and optics | `ai` `j0` `j1` `jn` `y0` `y1` `yn` |

## 🧭 After that: output, files and random numbers

| Group | Used for | Functions |
|---|---|---|
| Formatted output (10) | printf; becomes one formatting function | `asprintf` `fprintf` `printf` `snprintf` `sprintf` `vasprintf` `vfprintf` `vprintf` `vsnprintf` `vsprintf` |
| Numbers in files and streams (5) | the portable binary format, and text in streams | `dump` `fpif_export` `fpif_import` `inp_str` `out_str` |
| Random numbers (5) | uniform, normal and exponential | `erandom` `grandom` `nrandom` `urandom` `urandomb` |
| Halfway cases away from zero (1) | a sixth rounding, wrapped around any function | `round_nearest_away` |

## 🐚 Perhaps one day

| Group | Used for | Functions |
|---|---|---|
| float128 and IEEE decimal formats (6) | stable Rust has no such types yet; text and fractions do the job | `get_decimal128` `get_decimal64` `get_float128` `set_decimal128` `set_decimal64` `set_float128` |

## ⚓ Not needed here

| Group | Used for | Functions |
|---|---|---|
| long double (5) | Rust has no such type | `cmp_ld` `get_ld` `get_ld_2exp` `init_set_ld` `set_ld` |
| GMP's old mpf numbers (9) | they belong to GMP | `cmp_f` `div_2exp` `eq` `get_f` `init_set_f` `mul_2exp` `reldiff` `set_f` `set_prec_raw` |
| Memory (18) | Rust does this by itself; the caches belong to the context | `clear` `clears` `custom_get_exp` `custom_get_kind` `custom_get_significand` `custom_get_size` `custom_init` `custom_init_set` `custom_move` `free_cache` `free_cache2` `free_pool` `free_str` `init` `init2` `inits` `inits2` `mp_memory_cleanup` |
| Settings for the whole program (4) | there are none; the context has them | `get_default_prec` `get_default_rounding_mode` `set_default_prec` `set_default_rounding_mode` |
| About the C library (8) | how the C library was built | `buildopt_decimal_p` `buildopt_float128_p` `buildopt_gmpinternals_p` `buildopt_sharedcache_p` `buildopt_tls_p` `buildopt_tune_case` `get_patches` `get_version` |
