/* SPDX-License-Identifier: GPL-2.0-or-later
   Gehört zu sprache.cpp und wird zweimal übersetzt: einmal für das alte Rechenwerk, einmal für SSE. */
#include <math.h>
#define JOIN2(a, b) a##b
#define JOIN(a, b) JOIN2(a, b)
void JOIN(calculate_, UNIT)(double x, double y, double* to) {
    double small = x > 1 || x < -1 ? 1 / x : x, positive = fabs(x);
    to[0] = sin(x); to[1] = cos(x); to[2] = tan(x); to[3] = asin(small); to[4] = acos(small); to[5] = atan(x); to[6] = atan2(x, y);
    to[7] = exp(small); to[8] = log(positive); to[9] = log10(positive); to[10] = pow(positive, y); to[11] = sqrt(positive);
    to[12] = fmod(x, y); to[13] = sinh(small); to[14] = cosh(small); to[15] = tanh(x); to[16] = pow(x, 2) + floor(x);
}
long long JOIN(whole_, UNIT)(double x) { return (long long)x; }
float JOIN(small_, UNIT)(float x, float y) { return sinf(x) + powf(x, y) + expf(x) + logf(y) + sqrtf(y); }
