# Builds GMP, MPFR and MPC: libraries.sh NAME HOST MARCH
# GCC 15 reads C23 by default, which GMP's configure script is too old for.
prefix=/libraries/$1
flags="-O2 $3"

# Compiles and installs what is in this folder. If that fails, it shows why.
build() {
    { make -j2 && make install; } > log 2>&1 || { tail -n 50 log; exit 1; }
}

mkdir -p /build/$1/gmp /build/$1/mpfr /build/$1/mpc
cd /build/$1/gmp
CC="gcc -std=gnu17" /src/gmp-6.3.0/configure --build=$2 --disable-shared --with-pic --prefix=$prefix > log
build
# With GMP's build folder, MPFR also uses GMP's inner functions, which makes it faster.
cd ../mpfr
/src/mpfr-4.2.2/configure --disable-shared --with-pic --with-gmp-build=/build/$1/gmp \
    --prefix=$prefix CFLAGS="$flags" > log
build
cd ../mpc
/src/mpc-1.3.1/configure --disable-shared --with-pic --with-gmp=$prefix --with-mpfr=$prefix \
    --prefix=$prefix CFLAGS="$flags" > log
build
rm -rf /build/$1
