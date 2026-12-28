/* What both programs with MPFR share: numbers that look random, a hash, and a clock.
 *
 * Plimsoll's own programs do the same in crates/plimsoll-bench, number for number.
 */
#ifndef JUDGE_H
#define JUDGE_H

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include <gmp.h>
#include <mpfr.h>

static uint64_t seed;

/* Steele, Lea and Flood, "Fast splittable pseudorandom number generators", 2014. */
static inline uint64_t random_word(void)
{
	uint64_t z = seed += 0x9e3779b97f4a7c15;

	z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9;
	z = (z ^ (z >> 27)) * 0x94d049bb133111eb;
	return z ^ (z >> 31);
}

static inline void start_random(const char *name, uint64_t bits)
{
	seed = bits;
	while (*name)
		seed = (seed ^ (unsigned char)*name++) * 0x100000001b3;
}

/* A number with this exponent, all of whose bits are random. */
static inline void random_float(mpfr_ptr x, uint64_t bits, int64_t exponent, int is_negative)
{
	uint64_t count = (bits + 63) / 64, i;

	mpfr_init2(x, bits);
	mpfr_set_ui(x, 1, MPFR_RNDN);
	for (i = 0; i < count; i++)
		x->_mpfr_d[i] = random_word();
	x->_mpfr_d[0] &= -(UINT64_C(1) << (-bits & 63));
	x->_mpfr_d[count - 1] |= UINT64_C(1) << 63;
	mpfr_set_exp(x, exponent);
	mpfr_setsign(x, x, is_negative, MPFR_RNDN);
}

static uint64_t hash = 0xcbf29ce484222325;

static inline void put_word(uint64_t word)
{
	hash = (hash ^ word) * 0x9e3779b97f4a7c15;
	hash ^= hash >> 32;
}

static inline void put_digits(const mp_limb_t *digits, uint64_t count)
{
	put_word(count);
	while (count--)
		put_word(*digits++);
}

static inline void put_float(mpfr_srcptr x)
{
	put_word(mpfr_signbit(x) != 0);
	put_word(mpfr_get_exp(x));
	put_digits(x->_mpfr_d, (mpfr_get_prec(x) + 63) / 64);
}

static inline double now(void)
{
	struct timespec time;

	clock_gettime(CLOCK_MONOTONIC, &time);
	return time.tv_sec + time.tv_nsec * 1e-9;
}

#endif
