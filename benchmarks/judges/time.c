/* Times one operation of MPFR: time NAME BITS SECONDS
 *
 * It prints the best time of one operation in seconds, the peak memory in KiB while it worked, and
 * a hash of the results.
 */
#include "judge.h"

#define MOST 1000

static uint64_t bits;
static int count;
static mpfr_t a[MOST], b[MOST], c[MOST], result[MOST];
static mpfr_ptr a_list[MOST], b_list[MOST];
static mpz_t integer[MOST], other[MOST];
static mpq_t fraction[MOST];
static double number[MOST];
static char *text[MOST];
static mpfr_exp_t exponent[MOST];
static volatile int64_t sink;

/* Each function does the operation once for every operand. */
#define EACH(name, work)			\
	static void name(void)			\
	{					\
		int i;				\
						\
		for (i = 0; i < count; i++)	\
			work;			\
	}

EACH(add, mpfr_add(result[i], a[i], b[i], MPFR_RNDN))
EACH(sub, mpfr_sub(result[i], a[i], b[i], MPFR_RNDN))
EACH(mul, mpfr_mul(result[i], a[i], b[i], MPFR_RNDN))
EACH(quotient, mpfr_div(result[i], a[i], b[i], MPFR_RNDN))
EACH(sqr, mpfr_sqr(result[i], a[i], MPFR_RNDN))
EACH(root, mpfr_sqrt(result[i], a[i], MPFR_RNDN))
EACH(rec_sqrt, mpfr_rec_sqrt(result[i], a[i], MPFR_RNDN))
EACH(fused, mpfr_fma(result[i], a[i], b[i], c[i], MPFR_RNDN))
EACH(from_integer, mpfr_set_z(result[i], integer[i], MPFR_RNDN))
EACH(to_integer, mpfr_get_z(integer[i], a[i], MPFR_RNDN))
EACH(from_fraction, mpfr_set_q(result[i], fraction[i], MPFR_RNDN))
EACH(to_fraction, mpfr_get_q(fraction[i], a[i]))
EACH(from_double, mpfr_set_d(result[i], number[i], MPFR_RNDN))
EACH(to_double, number[i] = mpfr_get_d(a[i], MPFR_RNDN))
EACH(to_whole, mpfr_rint(result[i], a[i], MPFR_RNDN))
EACH(from_decimal, mpfr_set_str(result[i], text[i], 10, MPFR_RNDN))

static void compare(void)
{
	int64_t sum = 0;
	int i;

	for (i = 0; i < count; i++)
		sum += mpfr_cmp(a[i], b[i]);
	sink = sum;
}

static void to_decimal(void)
{
	int i;

	for (i = 0; i < count; i++) {
		mpfr_free_str(text[i]);
		text[i] = mpfr_get_str(NULL, &exponent[i], 10, 0, a[i], MPFR_RNDN);
	}
}

static void sum(void)
{
	mpfr_sum(result[0], a_list, count, MPFR_RNDN);
}

static void dot(void)
{
	mpfr_dot(result[0], a_list, b_list, count, MPFR_RNDN);
}

enum kind { FLOATS, LISTS, INTEGERS, TO_INTEGERS, FRACTIONS, DOUBLES, WHOLE, TEXTS };
enum answer { RESULTS, RESULT, INTEGER, FRACTION, DOUBLE, SIGNS, TEXT };

static const struct operation {
	const char *name;
	void (*work)(void);
	enum kind kind;
	enum answer answer;
} operations[] = {
	{"add", add, FLOATS, RESULTS},
	{"sub", sub, FLOATS, RESULTS},
	{"mul", mul, FLOATS, RESULTS},
	{"div", quotient, FLOATS, RESULTS},
	{"sqr", sqr, FLOATS, RESULTS},
	{"sqrt", root, FLOATS, RESULTS},
	{"rec_sqrt", rec_sqrt, FLOATS, RESULTS},
	{"fma", fused, FLOATS, RESULTS},
	{"list_add", add, LISTS, RESULTS},
	{"list_mul", mul, LISTS, RESULTS},
	{"sum", sum, LISTS, RESULT},
	{"dot", dot, LISTS, RESULT},
	{"to_decimal", to_decimal, TEXTS, TEXT},
	{"from_decimal", from_decimal, TEXTS, RESULTS},
	{"from_integer", from_integer, INTEGERS, RESULTS},
	{"to_integer", to_integer, TO_INTEGERS, INTEGER},
	{"from_fraction", from_fraction, FRACTIONS, RESULTS},
	{"to_fraction", to_fraction, FRACTIONS, FRACTION},
	{"from_double", from_double, DOUBLES, RESULTS},
	{"to_double", to_double, DOUBLES, DOUBLE},
	{"compare", compare, FLOATS, SIGNS},
	{"to_whole", to_whole, WHOLE, RESULTS},
};

static void random_integer(mpz_ptr x, uint64_t size)
{
	uint64_t length = (size + 63) / 64, i;
	mp_limb_t *digits;

	mpz_init(x);
	digits = mpz_limbs_write(x, length);
	for (i = 0; i < length; i++)
		digits[i] = random_word();
	digits[length - 1] >>= -size & 63;
	digits[length - 1] |= UINT64_C(1) << ((size - 1) & 63);
	mpz_limbs_finish(x, length);
}

static int64_t small_exponent(void)
{
	return (int64_t)(random_word() % 9) - 4;
}

static void prepare(const struct operation *what)
{
	int is_list = what->kind == LISTS, i;
	int64_t shift = what->kind == TO_INTEGERS || what->kind == WHOLE ? bits / 2 : 0;
	mpfr_t given;

	count = is_list ? MOST : bits <= 4096 ? 64 : bits <= 65536 ? 4 : 1;
	for (i = 0; i < count; i++) {
		int64_t e = shift + small_exponent();

		random_float(a[i], bits, e, is_list && random_word() & 1);
		e = small_exponent();
		random_float(b[i], bits, e, is_list && random_word() & 1);
		e = small_exponent();
		random_float(c[i], bits, e, 0);
		random_integer(integer[i], 2 * bits);
		random_integer(other[i], bits);
		mpq_init(fraction[i]);
		mpz_tdiv_q_2exp(mpq_numref(fraction[i]), integer[i], bits);
		mpz_set(mpq_denref(fraction[i]), other[i]);
		random_float(given, 53, small_exponent(), 0);
		number[i] = mpfr_get_d(given, MPFR_RNDN);
		mpfr_clear(given);
		mpfr_init2(result[i], bits);
		a_list[i] = a[i];
		b_list[i] = b[i];
	}
	if (what->kind == TEXTS) {
		for (i = 0; i < count; i++) {
			char *digits = mpfr_get_str(NULL, &exponent[i], 10, 0, a[i], MPFR_RNDN);

			text[i] = malloc(strlen(digits) + 40);
			if (what->answer == RESULTS)
				sprintf(text[i], "0.%se%ld", digits, (long)exponent[i]);
			else
				strcpy(text[i], digits);
			mpfr_free_str(digits);
		}
	}
}

static double best_time(void (*work)(void), int operations_each, double seconds)
{
	double best = 1e300, spent = 0;
	uint64_t group = 1, i;

	while (spent < seconds || best > 1e200) {
		double start = now(), taken;

		for (i = 0; i < group; i++)
			work();
		taken = now() - start;
		spent += taken;
		if (taken < 2e-5)
			group *= 2;
		else if (taken / group < best)
			best = taken / group;
	}
	return best / operations_each;
}

static void put_integer(mpz_srcptr x)
{
	put_digits(mpz_limbs_read(x), mpz_size(x));
}

static void put_answer(enum answer answer)
{
	int i;

	if (answer == SIGNS)
		put_word(sink);
	for (i = 0; i < count && answer != SIGNS; i++) {
		uint64_t pattern;
		const char *letter;

		if (answer == RESULTS || (answer == RESULT && !i))
			put_float(result[i]);
		if (answer == INTEGER)
			put_integer(integer[i]);
		if (answer == FRACTION) {
			put_integer(mpq_numref(fraction[i]));
			put_integer(mpq_denref(fraction[i]));
		}
		if (answer == DOUBLE) {
			memcpy(&pattern, &number[i], 8);
			put_word(pattern);
		}
		if (answer == TEXT) {
			put_word(exponent[i]);
			for (letter = text[i]; *letter; letter++)
				put_word(*letter);
		}
	}
}

/* Tells the kernel to forget the peak so far. */
static void forget_peak(void)
{
	FILE *file = fopen("/proc/self/clear_refs", "w");

	if (file) {
		fputs("5", file);
		fclose(file);
	}
}

static long peak_memory(void)
{
	FILE *file = fopen("/proc/self/status", "r");
	char line[256];
	long peak = 0;

	while (file && fgets(line, sizeof(line), file))
		if (sscanf(line, "VmHWM: %ld", &peak) == 1)
			break;
	if (file)
		fclose(file);
	return peak;
}

int main(int argc, char **argv)
{
	size_t i;

	if (argc != 4) {
		fprintf(stderr, "usage: time NAME BITS SECONDS\n");
		return 2;
	}
	bits = strtoull(argv[2], NULL, 10);
	for (i = 0; i < sizeof(operations) / sizeof(*operations); i++) {
		const struct operation *what = &operations[i];

		if (!strcmp(what->name, argv[1])) {
			double best;
			long memory;

			start_random(argv[1], bits);
			prepare(what);
			forget_peak();
			best = best_time(what->work, what->answer == RESULT ? 1 : count, atof(argv[3]));
			memory = peak_memory();
			put_answer(what->answer);
			printf("%.9e %ld %016llx\n", best, memory, (unsigned long long)hash);
			return 0;
		}
	}
	return 3;
}
