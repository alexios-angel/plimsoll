/* Answers questions with MPFR. They come on standard input as 64-bit words, and the answers go to
 * standard output in the same form. The other side is crates/plimsoll-bench/src/wire.rs.
 *
 * Before the first question comes a list of names, one on each line, and an empty line. A question
 * gives the place of its operation in this list. A number in front of each group of questions says
 * how many there are.
 */
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <gmp.h>
#include <mpfr.h>

#define MOST 4096

static mpfr_t in[MOST], out[2];
static mpfr_ptr first[MOST], second[MOST];
static int count, outs;
static int64_t direction[2], integers[2], integer;
static mpfr_rnd_t rounding;
static mpfr_exp_t least, largest;
static mpz_t whole;
static mpq_t fraction;
static char text[1 << 20], reply[1 << 22];

static void *checked(const void *result)
{
	if (!result) {
		fprintf(stderr, "answer: the questions make no sense\n");
		exit(2);
	}
	return (void *)result;
}

static uint64_t take(void)
{
	uint64_t word = 0;

	if (fread(&word, 8, 1, stdin) != 1)
		exit(0);
	return word;
}

static void put(uint64_t word)
{
	fwrite(&word, 8, 1, stdout);
}

static double given_double(void)
{
	double x;

	memcpy(&x, &integers[0], 8);
	return x;
}

static void put_double(double x)
{
	if (x != x)
		integer = INT64_C(0x7ff8) << 48;
	else
		memcpy(&integer, &x, 8);
}

/* An operation that works on a number itself needs a copy of it. */
static void copy(void)
{
	mpfr_set_prec(out[0], mpfr_get_prec(in[0]));
	mpfr_set(out[0], in[0], MPFR_RNDN);
	mpfr_clear_flags();
	mpfr_set_emin(least);
	mpfr_set_emax(largest);
}

#define R rounding
#define X in[0]
#define Y in[1]
#define UI ((unsigned long)integers[0])
#define SI ((long)integers[0])
#define ROUND(name, call) static void do_##name(void) { outs = 1; direction[0] = call; }
#define WHOLE(name, call) static void do_##name(void) { integer = call; }
#define ONE(name) ROUND(name, mpfr_##name(out[0], X, R))
#define TWO(name) ROUND(name, mpfr_##name(out[0], X, Y, R))
#define WITH_UI(name) ROUND(name, mpfr_##name(out[0], X, UI, R))
#define WITH_SI(name) ROUND(name, mpfr_##name(out[0], X, SI, R))
#define WITH_D(name) ROUND(name, mpfr_##name(out[0], X, given_double(), R))
#define WITH_Q(name) ROUND(name, mpfr_##name(out[0], X, fraction, R))
#define TEST(name) WHOLE(name, mpfr_##name(X, Y) != 0)
#define FITS(name) WHOLE(name, mpfr_##name(X, R) != 0)

#include "answer.inc"

static const struct function {
	const char *name;
	void (*work)(void);
} functions[] = {
#define F(name) {#name, do_##name},
#include "answer.def"
#undef F
};

static const struct function *chosen[1024];

static void read_names(void)
{
	char line[100];
	size_t i, n = 0;

	while (fgets(line, sizeof(line), stdin) && *line != '\n') {
		line[strcspn(line, "\n")] = 0;
		for (i = 0; i < sizeof(functions) / sizeof(*functions); i++)
			if (!strcmp(functions[i].name, line))
				chosen[n] = &functions[i];
		if (!chosen[n])
			fprintf(stderr, "answer: %s is missing\n", line);
		checked(chosen[n++]);
	}
}

static void read_float(mpfr_ptr x)
{
	uint64_t kind = take(), is_negative = take(), precision = take(), i;
	int64_t exponent = take();

	mpfr_init2(x, precision);
	if (kind == 0)
		mpfr_set_zero(x, 1);
	if (kind == 1)
		mpfr_set_inf(x, 1);
	if (kind == 3) {
		mpfr_set_ui(x, 1, MPFR_RNDN);
		for (i = 0; i < (precision + 63) / 64; i++)
			x->_mpfr_d[i] = take();
		mpfr_set_exp(x, exponent);
	}
	mpfr_setsign(x, x, is_negative, MPFR_RNDN);
}

static void write_float(mpfr_srcptr x, int64_t its_direction)
{
	uint64_t i, is_regular = mpfr_regular_p(x) != 0;

	put(is_regular ? 3 : mpfr_nan_p(x) ? 2 : mpfr_inf_p(x) ? 1 : 0);
	put(mpfr_signbit(x) != 0);
	put(mpfr_get_prec(x));
	put(is_regular ? mpfr_get_exp(x) : 0);
	for (i = 0; is_regular && i < (uint64_t)(mpfr_get_prec(x) + 63) / 64; i++)
		put(x->_mpfr_d[i]);
	put((its_direction > 0) - (its_direction < 0));
}

/* Reads a question, and gives its operation. */
static const struct function *read_question(void)
{
	static const mpfr_rnd_t all[] = {MPFR_RNDN, MPFR_RNDZ, MPFR_RNDU, MPFR_RNDD, MPFR_RNDA};
	const struct function *function;
	uint64_t length, i;
	int64_t precision;

	take();
	function = checked(chosen[take() % 1024]);
	rounding = all[take() % 5];
	precision = take();
	least = take();
	largest = take();
	integers[0] = take();
	integers[1] = take();
	count = take();
	checked(count <= MOST ? function : NULL);
	mpfr_set_emin(mpfr_get_emin_min());
	mpfr_set_emax(mpfr_get_emax_max());
	for (i = 0; i < (uint64_t)count; i++) {
		read_float(in[i]);
		first[i] = in[i];
		second[i] = in[count / 2 + i];
	}
	length = take();
	checked(length < sizeof(text) - 8 ? function : NULL);
	for (i = 0; i < length; i += 8) {
		uint64_t word = take();

		memcpy(text + i, &word, 8);
	}
	text[length] = 0;
	mpfr_set_prec(out[0], precision);
	mpfr_set_prec(out[1], precision);
	return function;
}

int main(void)
{
	uint64_t left = 0;
	int i;

	mpfr_inits(out[0], out[1], (mpfr_ptr)0);
	mpz_init(whole);
	mpq_init(fraction);
	read_names();
	for (;;) {
		const struct function *function;
		size_t length;

		/* Questions come in groups. The other side waits for all answers after each one. */
		if (!left) {
			fflush(stdout);
			left = take();
		}
		left--;
		function = read_question();
		mpfr_set_emin(least);
		mpfr_set_emax(largest);
		if (strchr(text, '/'))
			mpq_set_str(fraction, text, 16);
		outs = integer = direction[0] = direction[1] = 0;
		*reply = 0;
		mpfr_clear_flags();
		function->work();
		put(outs);
		{
			uint64_t flags = mpfr_flags_save();

			for (i = 0; i < outs; i++)
				write_float(out[i], direction[i]);
			put(flags);
		}
		put(integer);
		length = strlen(reply);
		put(length);
		fwrite(reply, 1, (length + 7) / 8 * 8, stdout);
		for (i = 0; i < count; i++)
			mpfr_clear(in[i]);
		mpfr_free_cache();
	}
	return 0;
}
