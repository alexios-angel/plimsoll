/* The functions of MPFR, each in a form without arguments. */
TWO(add) TWO(sub) TWO(mul) TWO(div) TWO(hypot) TWO(dim) TWO(min) TWO(max) TWO(copysign)
TWO(fmod) TWO(remainder)
ONE(sqr) ONE(sqrt) ONE(rec_sqrt) ONE(set) ONE(neg) ONE(abs) ONE(rint) ONE(rint_ceil)
ONE(rint_floor) ONE(rint_trunc) ONE(rint_round) ONE(rint_roundeven) ONE(frac)
WITH_UI(add_ui) WITH_UI(sub_ui) WITH_UI(mul_ui) WITH_UI(div_ui) WITH_UI(fmod_ui)
WITH_SI(add_si) WITH_SI(sub_si) WITH_SI(mul_si) WITH_SI(div_si) WITH_SI(mul_2si) WITH_SI(div_2si)
WITH_D(add_d) WITH_D(sub_d) WITH_D(mul_d) WITH_D(div_d)
WITH_Q(add_q) WITH_Q(sub_q) WITH_Q(mul_q) WITH_Q(div_q)
ROUND(ui_sub, mpfr_ui_sub(out[0], UI, X, R))
ROUND(si_sub, mpfr_si_sub(out[0], SI, X, R))
ROUND(d_sub, mpfr_d_sub(out[0], given_double(), X, R))
ROUND(ui_div, mpfr_ui_div(out[0], UI, X, R))
ROUND(si_div, mpfr_si_div(out[0], SI, X, R))
ROUND(d_div, mpfr_d_div(out[0], given_double(), X, R))
ROUND(sqrt_ui, mpfr_sqrt_ui(out[0], UI, R))
ROUND(setsign, mpfr_setsign(out[0], X, integers[0] & 1, R))
ROUND(ceil, mpfr_ceil(out[0], X))
ROUND(floor, mpfr_floor(out[0], X))
ROUND(trunc, mpfr_trunc(out[0], X))
ROUND(round, mpfr_round(out[0], X))
ROUND(roundeven, mpfr_roundeven(out[0], X))
ROUND(fma, mpfr_fma(out[0], X, Y, in[2], R))
ROUND(fms, mpfr_fms(out[0], X, Y, in[2], R))
ROUND(fmma, mpfr_fmma(out[0], X, Y, in[2], in[3], R))
ROUND(fmms, mpfr_fmms(out[0], X, Y, in[2], in[3], R))
ROUND(sum, mpfr_sum(out[0], first, count, R))
ROUND(set_ui, mpfr_set_ui(out[0], UI, R))
ROUND(set_si, mpfr_set_si(out[0], SI, R))
ROUND(set_d, mpfr_set_d(out[0], given_double(), R))
ROUND(set_flt, mpfr_set_flt(out[0], (float)given_double(), R))
ROUND(set_ui_2exp, mpfr_set_ui_2exp(out[0], UI, integers[1], R))
ROUND(set_si_2exp, mpfr_set_si_2exp(out[0], SI, integers[1], R))
ROUND(set_q, mpfr_set_q(out[0], fraction, R))
WHOLE(min_prec, mpfr_min_prec(X))
WHOLE(integer_p, mpfr_integer_p(X) != 0)
WHOLE(get_ui, mpfr_get_ui(X, R))
WHOLE(get_si, mpfr_get_si(X, R))
WHOLE(sgn, mpfr_sgn(X))
FITS(fits_ulong_p) FITS(fits_slong_p) FITS(fits_uint_p) FITS(fits_sint_p) FITS(fits_ushort_p)
FITS(fits_sshort_p)
TEST(total_order_p) TEST(equal_p) TEST(less_p) TEST(lessequal_p) TEST(greater_p)
TEST(greaterequal_p) TEST(lessgreater_p) TEST(unordered_p)

static int64_t sign(int x)
{
	return (x > 0) - (x < 0);
}

WHOLE(cmp, sign(mpfr_cmp(X, Y)))
WHOLE(cmpabs, sign(mpfr_cmpabs(X, Y)))
WHOLE(cmp_ui, sign(mpfr_cmp_ui(X, UI)))
WHOLE(cmp_si, sign(mpfr_cmp_si(X, SI)))
WHOLE(cmpabs_ui, sign(mpfr_cmpabs_ui(X, UI)))
WHOLE(cmp_d, sign(mpfr_cmp_d(X, given_double())))
WHOLE(cmp_q, sign(mpfr_cmp_q(X, fraction)))
WHOLE(cmp_ui_2exp, sign(mpfr_cmp_ui_2exp(X, UI, integers[1])))
WHOLE(cmp_si_2exp, sign(mpfr_cmp_si_2exp(X, SI, integers[1])))

static void do_get_d(void)
{
	put_double(mpfr_get_d(X, R));
}

static void do_get_flt(void)
{
	put_double(mpfr_get_flt(X, R));
}

static void do_get_d_2exp(void)
{
	long exponent = 0;

	put_double(mpfr_get_d_2exp(&exponent, X, R));
	sprintf(reply, "%ld", mpfr_regular_p(X) ? exponent : 0);
}

static void do_frexp(void)
{
	mpfr_exp_t exponent = 0;

	outs = 1;
	direction[0] = mpfr_frexp(&exponent, out[0], X, R);
	integer = mpfr_number_p(X) ? exponent : 0;
}

static void do_nextabove(void)
{
	outs = 1;
	copy();
	mpfr_nextabove(out[0]);
}

static void do_nextbelow(void)
{
	outs = 1;
	copy();
	mpfr_nextbelow(out[0]);
}

static void do_nexttoward(void)
{
	outs = 1;
	copy();
	mpfr_nexttoward(out[0], Y);
}

static void do_check_range(void)
{
	outs = 1;
	mpfr_set_emin(mpfr_get_emin_min());
	mpfr_set_emax(mpfr_get_emax_max());
	copy();
	direction[0] = mpfr_check_range(out[0], integers[0] % 2, R);
}

static void do_subnormalize(void)
{
	outs = 1;
	copy();
	direction[0] = mpfr_subnormalize(out[0], integers[0] % 2, R);
}

static void do_set_z_2exp(void)
{
	mpz_set_str(whole, text, 16);
	outs = 1;
	direction[0] = mpfr_set_z_2exp(out[0], whole, integers[0], R);
}

static void do_get_z(void)
{
	integer = sign(mpfr_get_z(whole, X, R));
	mpz_get_str(reply, 16, whole);
}

static void do_get_z_2exp(void)
{
	integer = mpfr_get_z_2exp(whole, X);
	mpz_get_str(reply, 16, whole);
}

static void do_get_q(void)
{
	mpfr_get_q(fraction, X);
	gmp_sprintf(reply, "%Zx/%Zx", mpq_numref(fraction), mpq_denref(fraction));
}

static void do_modf(void)
{
	int both = mpfr_modf(out[0], out[1], X, R);

	outs = 2;
	direction[0] = both % 4 == 2 ? -1 : both % 4;
	direction[1] = both / 4 == 2 ? -1 : both / 4;
}

static void do_fmodquo(void)
{
	long quotient = 0;

	outs = 1;
	direction[0] = mpfr_fmodquo(out[0], &quotient, X, Y, R);
	integer = mpfr_nan_p(out[0]) ? 0 : quotient;
}

static void do_remquo(void)
{
	long quotient = 0;

	outs = 1;
	direction[0] = mpfr_remquo(out[0], &quotient, X, Y, R);
	integer = mpfr_nan_p(out[0]) ? 0 : quotient;
}

static void do_get_str(void)
{
	mpfr_exp_t exponent = 0;
	char *digits = mpfr_get_str(NULL, &exponent, integers[0], integers[1], X, R);
	const char *bare = digits;

	/* The name of NaN and infinity depends on the base there. */
	if (!mpfr_number_p(X))
		bare = mpfr_nan_p(X) ? "nan" : mpfr_signbit(X) ? "-inf" : "inf";
	strcpy(reply, bare);
	integer = mpfr_regular_p(X) ? exponent : 0;
	mpfr_free_str(digits);
}

static void do_strtofr(void)
{
	char *end = text;

	outs = 1;
	direction[0] = mpfr_strtofr(out[0], text, &end, integers[0], R);
	integer = end - text;
}

/* mpfr_dot stops the program when a product is out of the exponent range, as its manual says. So
 * the products are made here, without any limit, and MPFR adds them.
 */
static void do_dot(void)
{
	static mpfr_t product[MOST];
	mpfr_ptr list[MOST];
	int i, n = count / 2;

	outs = 1;
	if (least == 1 - (1 << 30) && largest == (1 << 30) - 1) {
		direction[0] = mpfr_dot(out[0], first, second, n, R);
		return;
	}
	mpfr_set_emin(mpfr_get_emin_min());
	mpfr_set_emax(mpfr_get_emax_max());
	for (i = 0; i < n; i++) {
		list[i] = product[i];
		mpfr_init2(product[i], mpfr_get_prec(first[i]) + mpfr_get_prec(second[i]));
		mpfr_mul(product[i], first[i], second[i], MPFR_RNDN);
	}
	mpfr_clear_flags();
	direction[0] = mpfr_sum(out[0], list, n, R);
	mpfr_set_emin(least);
	mpfr_set_emax(largest);
	direction[0] = mpfr_check_range(out[0], direction[0], R);
	for (i = 0; i < n; i++)
		mpfr_clear(product[i]);
}
