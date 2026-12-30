/* `math.sin`, `cos`, `tan`, `atan2`, `exp`, `ln` and `pow`: the same result, to the last bit, on
 * every system. C libraries round these differently: macOS's `tan` differs from Linux's in four of
 * ten arguments. Included in a program that uses one of them.
 *
 * Written by third_party/musl/make_math.py from musl 1.2.4 (MIT, third_party/musl/COPYRIGHT): do
 * not change it here. The code for `exp`, `log` and `pow` is Arm's (MIT), the rest FreeBSD's msun,
 * by Sun Microsystems; their notices are kept below. It uses no fused multiply-add, which not every
 * processor has and which rounds once where two operations round twice.
 */
#include <float.h>
#ifndef UNI_MATH /* a program built in parts has these once, in the runtime's object file */
#define UNI_MATH UNI_UNUSED static
#endif
#define uni_m_bits(f) ((union { double d; uint64_t i; }){(f)}).i
#define uni_m_double(b) ((union { uint64_t i; double d; }){(b)}).d
UNI_UNUSED static inline double uni_m_barrier(double x) {
    volatile double y = x;
    return y;
}
UNI_UNUSED static inline void uni_m_force(double x) {
    volatile double y = x;
    (void)y;
}

#define UNI_M_EXTRACT_WORDS(hi,lo,d)                    \
do {                                              \
  uint64_t bits = uni_m_bits(d);                     \
  (hi) = bits >> 32;                               \
  (lo) = (uint32_t)bits;                           \
} while (0)
#define UNI_M_GET_HIGH_WORD(hi,d)                       \
do {                                              \
  (hi) = uni_m_bits(d) >> 32;                       \
} while (0)
#define UNI_M_GET_LOW_WORD(lo,d)                        \
do {                                              \
  (lo) = (uint32_t)uni_m_bits(d);                   \
} while (0)
#define UNI_M_INSERT_WORDS(d,hi,lo)                     \
do {                                              \
  (d) = uni_m_double(((uint64_t)(hi)<<32) | (uint32_t)(lo)); \
} while (0)
#define UNI_M_SET_LOW_WORD(d,lo)                        \
  UNI_M_INSERT_WORDS(d, uni_m_bits(d)>>32, lo)

#define UNI_M_EXP_TABLE_BITS 7
#define UNI_M_EXP_POLY_ORDER 5
#define UNI_M_EXP_USE_TOINT_NARROW 0
#define UNI_M_EXP2_POLY_ORDER 5
struct uni_m_exp_table {
    double invln2N;
    double shift;
    double negln2hiN;
    double negln2loN;
    double poly[4]; /* Last four coefficients.  */
    double exp2_shift;
    double exp2_poly[UNI_M_EXP2_POLY_ORDER];
    uint64_t tab[2*(1 << UNI_M_EXP_TABLE_BITS)];
};
/*
 * Shared data between uni_m_exp, exp2 and uni_m_pow.
 *
 * Copyright (c) 2018, Arm Limited.
 * SPDX-License-Identifier: MIT
 */

static const struct uni_m_exp_table uni_m_exp_data = {
// (1 << UNI_M_EXP_TABLE_BITS)/ln2
.invln2N = 0x1.71547652b82fep0 * (1 << UNI_M_EXP_TABLE_BITS),
// -ln2/(1 << UNI_M_EXP_TABLE_BITS)
.negln2hiN = -0x1.62e42fefa0000p-8,
.negln2loN = -0x1.cf79abc9e3b3ap-47,
// Used for rounding when !TOINT_INTRINSICS
.shift = 0x1.8p52,
// uni_m_exp polynomial coefficients.
.poly = {
// abs error: 1.555*2^-66
// ulp error: 0.509 (0.511 without fma)
// if |x| < ln2/256+eps
// abs error if |x| < ln2/256+0x1p-15: 1.09*2^-65
// abs error if |x| < ln2/128: 1.7145*2^-56
0x1.ffffffffffdbdp-2,
0x1.555555555543cp-3,
0x1.55555cf172b91p-5,
0x1.1111167a4d017p-7,
},
.exp2_shift = 0x1.8p52 / (1 << UNI_M_EXP_TABLE_BITS),
// exp2 polynomial coefficients.
.exp2_poly = {
// abs error: 1.2195*2^-65
// ulp error: 0.507 (0.511 without fma)
// if |x| < 1/256
// abs error if |x| < 1/128: 1.9941*2^-56
0x1.62e42fefa39efp-1,
0x1.ebfbdff82c424p-3,
0x1.c6b08d70cf4b5p-5,
0x1.3b2abd24650ccp-7,
0x1.5d7e09b4e3a84p-10,
},
// 2^(k/(1 << UNI_M_EXP_TABLE_BITS)) ~= H[k]*(1 + T[k]) for int k in [0,(1 << UNI_M_EXP_TABLE_BITS))
// tab[2*k] = asuint64(T[k])
// tab[2*k+1] = asuint64(H[k]) - (k << 52)/(1 << UNI_M_EXP_TABLE_BITS)
.tab = {
0x0, 0x3ff0000000000000,
0x3c9b3b4f1a88bf6e, 0x3feff63da9fb3335,
0xbc7160139cd8dc5d, 0x3fefec9a3e778061,
0xbc905e7a108766d1, 0x3fefe315e86e7f85,
0x3c8cd2523567f613, 0x3fefd9b0d3158574,
0xbc8bce8023f98efa, 0x3fefd06b29ddf6de,
0x3c60f74e61e6c861, 0x3fefc74518759bc8,
0x3c90a3e45b33d399, 0x3fefbe3ecac6f383,
0x3c979aa65d837b6d, 0x3fefb5586cf9890f,
0x3c8eb51a92fdeffc, 0x3fefac922b7247f7,
0x3c3ebe3d702f9cd1, 0x3fefa3ec32d3d1a2,
0xbc6a033489906e0b, 0x3fef9b66affed31b,
0xbc9556522a2fbd0e, 0x3fef9301d0125b51,
0xbc5080ef8c4eea55, 0x3fef8abdc06c31cc,
0xbc91c923b9d5f416, 0x3fef829aaea92de0,
0x3c80d3e3e95c55af, 0x3fef7a98c8a58e51,
0xbc801b15eaa59348, 0x3fef72b83c7d517b,
0xbc8f1ff055de323d, 0x3fef6af9388c8dea,
0x3c8b898c3f1353bf, 0x3fef635beb6fcb75,
0xbc96d99c7611eb26, 0x3fef5be084045cd4,
0x3c9aecf73e3a2f60, 0x3fef54873168b9aa,
0xbc8fe782cb86389d, 0x3fef4d5022fcd91d,
0x3c8a6f4144a6c38d, 0x3fef463b88628cd6,
0x3c807a05b0e4047d, 0x3fef3f49917ddc96,
0x3c968efde3a8a894, 0x3fef387a6e756238,
0x3c875e18f274487d, 0x3fef31ce4fb2a63f,
0x3c80472b981fe7f2, 0x3fef2b4565e27cdd,
0xbc96b87b3f71085e, 0x3fef24dfe1f56381,
0x3c82f7e16d09ab31, 0x3fef1e9df51fdee1,
0xbc3d219b1a6fbffa, 0x3fef187fd0dad990,
0x3c8b3782720c0ab4, 0x3fef1285a6e4030b,
0x3c6e149289cecb8f, 0x3fef0cafa93e2f56,
0x3c834d754db0abb6, 0x3fef06fe0a31b715,
0x3c864201e2ac744c, 0x3fef0170fc4cd831,
0x3c8fdd395dd3f84a, 0x3feefc08b26416ff,
0xbc86a3803b8e5b04, 0x3feef6c55f929ff1,
0xbc924aedcc4b5068, 0x3feef1a7373aa9cb,
0xbc9907f81b512d8e, 0x3feeecae6d05d866,
0xbc71d1e83e9436d2, 0x3feee7db34e59ff7,
0xbc991919b3ce1b15, 0x3feee32dc313a8e5,
0x3c859f48a72a4c6d, 0x3feedea64c123422,
0xbc9312607a28698a, 0x3feeda4504ac801c,
0xbc58a78f4817895b, 0x3feed60a21f72e2a,
0xbc7c2c9b67499a1b, 0x3feed1f5d950a897,
0x3c4363ed60c2ac11, 0x3feece086061892d,
0x3c9666093b0664ef, 0x3feeca41ed1d0057,
0x3c6ecce1daa10379, 0x3feec6a2b5c13cd0,
0x3c93ff8e3f0f1230, 0x3feec32af0d7d3de,
0x3c7690cebb7aafb0, 0x3feebfdad5362a27,
0x3c931dbdeb54e077, 0x3feebcb299fddd0d,
0xbc8f94340071a38e, 0x3feeb9b2769d2ca7,
0xbc87deccdc93a349, 0x3feeb6daa2cf6642,
0xbc78dec6bd0f385f, 0x3feeb42b569d4f82,
0xbc861246ec7b5cf6, 0x3feeb1a4ca5d920f,
0x3c93350518fdd78e, 0x3feeaf4736b527da,
0x3c7b98b72f8a9b05, 0x3feead12d497c7fd,
0x3c9063e1e21c5409, 0x3feeab07dd485429,
0x3c34c7855019c6ea, 0x3feea9268a5946b7,
0x3c9432e62b64c035, 0x3feea76f15ad2148,
0xbc8ce44a6199769f, 0x3feea5e1b976dc09,
0xbc8c33c53bef4da8, 0x3feea47eb03a5585,
0xbc845378892be9ae, 0x3feea34634ccc320,
0xbc93cedd78565858, 0x3feea23882552225,
0x3c5710aa807e1964, 0x3feea155d44ca973,
0xbc93b3efbf5e2228, 0x3feea09e667f3bcd,
0xbc6a12ad8734b982, 0x3feea012750bdabf,
0xbc6367efb86da9ee, 0x3fee9fb23c651a2f,
0xbc80dc3d54e08851, 0x3fee9f7df9519484,
0xbc781f647e5a3ecf, 0x3fee9f75e8ec5f74,
0xbc86ee4ac08b7db0, 0x3fee9f9a48a58174,
0xbc8619321e55e68a, 0x3fee9feb564267c9,
0x3c909ccb5e09d4d3, 0x3feea0694fde5d3f,
0xbc7b32dcb94da51d, 0x3feea11473eb0187,
0x3c94ecfd5467c06b, 0x3feea1ed0130c132,
0x3c65ebe1abd66c55, 0x3feea2f336cf4e62,
0xbc88a1c52fb3cf42, 0x3feea427543e1a12,
0xbc9369b6f13b3734, 0x3feea589994cce13,
0xbc805e843a19ff1e, 0x3feea71a4623c7ad,
0xbc94d450d872576e, 0x3feea8d99b4492ed,
0x3c90ad675b0e8a00, 0x3feeaac7d98a6699,
0x3c8db72fc1f0eab4, 0x3feeace5422aa0db,
0xbc65b6609cc5e7ff, 0x3feeaf3216b5448c,
0x3c7bf68359f35f44, 0x3feeb1ae99157736,
0xbc93091fa71e3d83, 0x3feeb45b0b91ffc6,
0xbc5da9b88b6c1e29, 0x3feeb737b0cdc5e5,
0xbc6c23f97c90b959, 0x3feeba44cbc8520f,
0xbc92434322f4f9aa, 0x3feebd829fde4e50,
0xbc85ca6cd7668e4b, 0x3feec0f170ca07ba,
0x3c71affc2b91ce27, 0x3feec49182a3f090,
0x3c6dd235e10a73bb, 0x3feec86319e32323,
0xbc87c50422622263, 0x3feecc667b5de565,
0x3c8b1c86e3e231d5, 0x3feed09bec4a2d33,
0xbc91bbd1d3bcbb15, 0x3feed503b23e255d,
0x3c90cc319cee31d2, 0x3feed99e1330b358,
0x3c8469846e735ab3, 0x3feede6b5579fdbf,
0xbc82dfcd978e9db4, 0x3feee36bbfd3f37a,
0x3c8c1a7792cb3387, 0x3feee89f995ad3ad,
0xbc907b8f4ad1d9fa, 0x3feeee07298db666,
0xbc55c3d956dcaeba, 0x3feef3a2b84f15fb,
0xbc90a40e3da6f640, 0x3feef9728de5593a,
0xbc68d6f438ad9334, 0x3feeff76f2fb5e47,
0xbc91eee26b588a35, 0x3fef05b030a1064a,
0x3c74ffd70a5fddcd, 0x3fef0c1e904bc1d2,
0xbc91bdfbfa9298ac, 0x3fef12c25bd71e09,
0x3c736eae30af0cb3, 0x3fef199bdd85529c,
0x3c8ee3325c9ffd94, 0x3fef20ab5fffd07a,
0x3c84e08fd10959ac, 0x3fef27f12e57d14b,
0x3c63cdaf384e1a67, 0x3fef2f6d9406e7b5,
0x3c676b2c6c921968, 0x3fef3720dcef9069,
0xbc808a1883ccb5d2, 0x3fef3f0b555dc3fa,
0xbc8fad5d3ffffa6f, 0x3fef472d4a07897c,
0xbc900dae3875a949, 0x3fef4f87080d89f2,
0x3c74a385a63d07a7, 0x3fef5818dcfba487,
0xbc82919e2040220f, 0x3fef60e316c98398,
0x3c8e5a50d5c192ac, 0x3fef69e603db3285,
0x3c843a59ac016b4b, 0x3fef7321f301b460,
0xbc82d52107b43e1f, 0x3fef7c97337b9b5f,
0xbc892ab93b470dc9, 0x3fef864614f5a129,
0x3c74b604603a88d3, 0x3fef902ee78b3ff6,
0x3c83c5ec519d7271, 0x3fef9a51fbc74c83,
0xbc8ff7128fd391f0, 0x3fefa4afa2a490da,
0xbc8dae98e223747d, 0x3fefaf482d8e67f1,
0x3c8ec3bc41aa2008, 0x3fefba1bee615a27,
0x3c842b94c3a9eb32, 0x3fefc52b376bba97,
0x3c8a64a931d185ee, 0x3fefd0765b6e4540,
0xbc8e37bae43be3ed, 0x3fefdbfdad9cbe14,
0x3c77893b4d91cd9d, 0x3fefe7c1819e90d8,
0x3c5305c14160cc89, 0x3feff3c22b8f71f1,
},
};

#define UNI_M_LOG_TABLE_BITS 7
#define UNI_M_LOG_POLY_ORDER 6
#define UNI_M_LOG_POLY1_ORDER 12
struct uni_m_log_table {
    double ln2hi;
    double ln2lo;
    double poly[UNI_M_LOG_POLY_ORDER - 1]; /* First coefficient is 1.  */
    double poly1[UNI_M_LOG_POLY1_ORDER - 1];
    struct {
        double invc, logc;
    } tab[1 << UNI_M_LOG_TABLE_BITS];
    struct {
        double chi, clo;
    } tab2[1 << UNI_M_LOG_TABLE_BITS];
};
/*
 * Data for uni_m_log.
 *
 * Copyright (c) 2018, Arm Limited.
 * SPDX-License-Identifier: MIT
 */

static const struct uni_m_log_table uni_m_log_data = {
.ln2hi = 0x1.62e42fefa3800p-1,
.ln2lo = 0x1.ef35793c76730p-45,
.poly1 = {
// relative error: 0x1.c04d76cp-63
// in -0x1p-4 0x1.09p-4 (|uni_m_log(1+x)| > 0x1p-4 outside the interval)
-0x1p-1,
0x1.5555555555577p-2,
-0x1.ffffffffffdcbp-3,
0x1.999999995dd0cp-3,
-0x1.55555556745a7p-3,
0x1.24924a344de3p-3,
-0x1.fffffa4423d65p-4,
0x1.c7184282ad6cap-4,
-0x1.999eb43b068ffp-4,
0x1.78182f7afd085p-4,
-0x1.5521375d145cdp-4,
},
.poly = {
// relative error: 0x1.926199e8p-56
// abs error: 0x1.882ff33p-65
// in -0x1.fp-9 0x1.fp-9
-0x1.0000000000001p-1,
0x1.555555551305bp-2,
-0x1.fffffffeb459p-3,
0x1.999b324f10111p-3,
-0x1.55575e506c89fp-3,
},
/* Algorithm:

    x = 2^k z
    uni_m_log(x) = k ln2 + uni_m_log(c) + uni_m_log(z/c)
    uni_m_log(z/c) = poly(z/c - 1)

where z is in [1.6p-1; 1.6p0] which is split into (1 << UNI_M_LOG_TABLE_BITS) subintervals and z falls
into the ith one, then table entries are computed as

    tab[i].invc = 1/c
    tab[i].logc = (double)uni_m_log(c)
    tab2[i].chi = (double)c
    tab2[i].clo = (double)(c - (double)c)

where c is near the center of the subinterval and is chosen by trying +-2^29
floating point invc candidates around 1/center and selecting one for which

    1) the rounding error in 0x1.8p9 + logc is 0,
    2) the rounding error in z - chi - clo is < 0x1p-66 and
    3) the rounding error in (double)uni_m_log(c) is minimized (< 0x1p-66).

Note: 1) ensures that k*ln2hi + logc can be computed without rounding error,
2) ensures that z/c - 1 can be computed as (z - chi - clo)*invc with close to
a single rounding error when there is no fast fma for z*invc - 1, 3) ensures
that logc + poly(z/c - 1) has small error, however near x == 1 when
|uni_m_log(x)| < 0x1p-4, this is not enough so that is special cased.  */
.tab = {
{0x1.734f0c3e0de9fp+0, -0x1.7cc7f79e69000p-2},
{0x1.713786a2ce91fp+0, -0x1.76feec20d0000p-2},
{0x1.6f26008fab5a0p+0, -0x1.713e31351e000p-2},
{0x1.6d1a61f138c7dp+0, -0x1.6b85b38287800p-2},
{0x1.6b1490bc5b4d1p+0, -0x1.65d5590807800p-2},
{0x1.69147332f0cbap+0, -0x1.602d076180000p-2},
{0x1.6719f18224223p+0, -0x1.5a8ca86909000p-2},
{0x1.6524f99a51ed9p+0, -0x1.54f4356035000p-2},
{0x1.63356aa8f24c4p+0, -0x1.4f637c36b4000p-2},
{0x1.614b36b9ddc14p+0, -0x1.49da7fda85000p-2},
{0x1.5f66452c65c4cp+0, -0x1.445923989a800p-2},
{0x1.5d867b5912c4fp+0, -0x1.3edf439b0b800p-2},
{0x1.5babccb5b90dep+0, -0x1.396ce448f7000p-2},
{0x1.59d61f2d91a78p+0, -0x1.3401e17bda000p-2},
{0x1.5805612465687p+0, -0x1.2e9e2ef468000p-2},
{0x1.56397cee76bd3p+0, -0x1.2941b3830e000p-2},
{0x1.54725e2a77f93p+0, -0x1.23ec58cda8800p-2},
{0x1.52aff42064583p+0, -0x1.1e9e129279000p-2},
{0x1.50f22dbb2bddfp+0, -0x1.1956d2b48f800p-2},
{0x1.4f38f4734ded7p+0, -0x1.141679ab9f800p-2},
{0x1.4d843cfde2840p+0, -0x1.0edd094ef9800p-2},
{0x1.4bd3ec078a3c8p+0, -0x1.09aa518db1000p-2},
{0x1.4a27fc3e0258ap+0, -0x1.047e65263b800p-2},
{0x1.4880524d48434p+0, -0x1.feb224586f000p-3},
{0x1.46dce1b192d0bp+0, -0x1.f474a7517b000p-3},
{0x1.453d9d3391854p+0, -0x1.ea4443d103000p-3},
{0x1.43a2744b4845ap+0, -0x1.e020d44e9b000p-3},
{0x1.420b54115f8fbp+0, -0x1.d60a22977f000p-3},
{0x1.40782da3ef4b1p+0, -0x1.cc00104959000p-3},
{0x1.3ee8f5d57fe8fp+0, -0x1.c202956891000p-3},
{0x1.3d5d9a00b4ce9p+0, -0x1.b81178d811000p-3},
{0x1.3bd60c010c12bp+0, -0x1.ae2c9ccd3d000p-3},
{0x1.3a5242b75dab8p+0, -0x1.a45402e129000p-3},
{0x1.38d22cd9fd002p+0, -0x1.9a877681df000p-3},
{0x1.3755bc5847a1cp+0, -0x1.90c6d69483000p-3},
{0x1.35dce49ad36e2p+0, -0x1.87120a645c000p-3},
{0x1.34679984dd440p+0, -0x1.7d68fb4143000p-3},
{0x1.32f5cceffcb24p+0, -0x1.73cb83c627000p-3},
{0x1.3187775a10d49p+0, -0x1.6a39a9b376000p-3},
{0x1.301c8373e3990p+0, -0x1.60b3154b7a000p-3},
{0x1.2eb4ebb95f841p+0, -0x1.5737d76243000p-3},
{0x1.2d50a0219a9d1p+0, -0x1.4dc7b8fc23000p-3},
{0x1.2bef9a8b7fd2ap+0, -0x1.4462c51d20000p-3},
{0x1.2a91c7a0c1babp+0, -0x1.3b08abc830000p-3},
{0x1.293726014b530p+0, -0x1.31b996b490000p-3},
{0x1.27dfa5757a1f5p+0, -0x1.2875490a44000p-3},
{0x1.268b39b1d3bbfp+0, -0x1.1f3b9f879a000p-3},
{0x1.2539d838ff5bdp+0, -0x1.160c8252ca000p-3},
{0x1.23eb7aac9083bp+0, -0x1.0ce7f57f72000p-3},
{0x1.22a012ba940b6p+0, -0x1.03cdc49fea000p-3},
{0x1.2157996cc4132p+0, -0x1.f57bdbc4b8000p-4},
{0x1.201201dd2fc9bp+0, -0x1.e370896404000p-4},
{0x1.1ecf4494d480bp+0, -0x1.d17983ef94000p-4},
{0x1.1d8f5528f6569p+0, -0x1.bf9674ed8a000p-4},
{0x1.1c52311577e7cp+0, -0x1.adc79202f6000p-4},
{0x1.1b17c74cb26e9p+0, -0x1.9c0c3e7288000p-4},
{0x1.19e010c2c1ab6p+0, -0x1.8a646b372c000p-4},
{0x1.18ab07bb670bdp+0, -0x1.78d01b3ac0000p-4},
{0x1.1778a25efbcb6p+0, -0x1.674f145380000p-4},
{0x1.1648d354c31dap+0, -0x1.55e0e6d878000p-4},
{0x1.151b990275fddp+0, -0x1.4485cdea1e000p-4},
{0x1.13f0ea432d24cp+0, -0x1.333d94d6aa000p-4},
{0x1.12c8b7210f9dap+0, -0x1.22079f8c56000p-4},
{0x1.11a3028ecb531p+0, -0x1.10e4698622000p-4},
{0x1.107fbda8434afp+0, -0x1.ffa6c6ad20000p-5},
{0x1.0f5ee0f4e6bb3p+0, -0x1.dda8d4a774000p-5},
{0x1.0e4065d2a9fcep+0, -0x1.bbcece4850000p-5},
{0x1.0d244632ca521p+0, -0x1.9a1894012c000p-5},
{0x1.0c0a77ce2981ap+0, -0x1.788583302c000p-5},
{0x1.0af2f83c636d1p+0, -0x1.5715e67d68000p-5},
{0x1.09ddb98a01339p+0, -0x1.35c8a49658000p-5},
{0x1.08cabaf52e7dfp+0, -0x1.149e364154000p-5},
{0x1.07b9f2f4e28fbp+0, -0x1.e72c082eb8000p-6},
{0x1.06ab58c358f19p+0, -0x1.a55f152528000p-6},
{0x1.059eea5ecf92cp+0, -0x1.63d62cf818000p-6},
{0x1.04949cdd12c90p+0, -0x1.228fb8caa0000p-6},
{0x1.038c6c6f0ada9p+0, -0x1.c317b20f90000p-7},
{0x1.02865137932a9p+0, -0x1.419355daa0000p-7},
{0x1.0182427ea7348p+0, -0x1.81203c2ec0000p-8},
{0x1.008040614b195p+0, -0x1.0040979240000p-9},
{0x1.fe01ff726fa1ap-1, 0x1.feff384900000p-9},
{0x1.fa11cc261ea74p-1, 0x1.7dc41353d0000p-7},
{0x1.f6310b081992ep-1, 0x1.3cea3c4c28000p-6},
{0x1.f25f63ceeadcdp-1, 0x1.b9fc114890000p-6},
{0x1.ee9c8039113e7p-1, 0x1.1b0d8ce110000p-5},
{0x1.eae8078cbb1abp-1, 0x1.58a5bd001c000p-5},
{0x1.e741aa29d0c9bp-1, 0x1.95c8340d88000p-5},
{0x1.e3a91830a99b5p-1, 0x1.d276aef578000p-5},
{0x1.e01e009609a56p-1, 0x1.07598e598c000p-4},
{0x1.dca01e577bb98p-1, 0x1.253f5e30d2000p-4},
{0x1.d92f20b7c9103p-1, 0x1.42edd8b380000p-4},
{0x1.d5cac66fb5ccep-1, 0x1.606598757c000p-4},
{0x1.d272caa5ede9dp-1, 0x1.7da76356a0000p-4},
{0x1.cf26e3e6b2ccdp-1, 0x1.9ab434e1c6000p-4},
{0x1.cbe6da2a77902p-1, 0x1.b78c7bb0d6000p-4},
{0x1.c8b266d37086dp-1, 0x1.d431332e72000p-4},
{0x1.c5894bd5d5804p-1, 0x1.f0a3171de6000p-4},
{0x1.c26b533bb9f8cp-1, 0x1.067152b914000p-3},
{0x1.bf583eeece73fp-1, 0x1.147858292b000p-3},
{0x1.bc4fd75db96c1p-1, 0x1.2266ecdca3000p-3},
{0x1.b951e0c864a28p-1, 0x1.303d7a6c55000p-3},
{0x1.b65e2c5ef3e2cp-1, 0x1.3dfc33c331000p-3},
{0x1.b374867c9888bp-1, 0x1.4ba366b7a8000p-3},
{0x1.b094b211d304ap-1, 0x1.5933928d1f000p-3},
{0x1.adbe885f2ef7ep-1, 0x1.66acd2418f000p-3},
{0x1.aaf1d31603da2p-1, 0x1.740f8ec669000p-3},
{0x1.a82e63fd358a7p-1, 0x1.815c0f51af000p-3},
{0x1.a5740ef09738bp-1, 0x1.8e92954f68000p-3},
{0x1.a2c2a90ab4b27p-1, 0x1.9bb3602f84000p-3},
{0x1.a01a01393f2d1p-1, 0x1.a8bed1c2c0000p-3},
{0x1.9d79f24db3c1bp-1, 0x1.b5b515c01d000p-3},
{0x1.9ae2505c7b190p-1, 0x1.c2967ccbcc000p-3},
{0x1.9852ef297ce2fp-1, 0x1.cf635d5486000p-3},
{0x1.95cbaeea44b75p-1, 0x1.dc1bd3446c000p-3},
{0x1.934c69de74838p-1, 0x1.e8c01b8cfe000p-3},
{0x1.90d4f2f6752e6p-1, 0x1.f5509c0179000p-3},
{0x1.8e6528effd79dp-1, 0x1.00e6c121fb800p-2},
{0x1.8bfce9fcc007cp-1, 0x1.071b80e93d000p-2},
{0x1.899c0dabec30ep-1, 0x1.0d46b9e867000p-2},
{0x1.87427aa2317fbp-1, 0x1.13687334bd000p-2},
{0x1.84f00acb39a08p-1, 0x1.1980d67234800p-2},
{0x1.82a49e8653e55p-1, 0x1.1f8ffe0cc8000p-2},
{0x1.8060195f40260p-1, 0x1.2595fd7636800p-2},
{0x1.7e22563e0a329p-1, 0x1.2b9300914a800p-2},
{0x1.7beb377dcb5adp-1, 0x1.3187210436000p-2},
{0x1.79baa679725c2p-1, 0x1.377266dec1800p-2},
{0x1.77907f2170657p-1, 0x1.3d54ffbaf3000p-2},
{0x1.756cadbd6130cp-1, 0x1.432eee32fe000p-2},
},
.tab2 = {
{0x1.61000014fb66bp-1, 0x1.e026c91425b3cp-56},
{0x1.63000034db495p-1, 0x1.dbfea48005d41p-55},
{0x1.650000d94d478p-1, 0x1.e7fa786d6a5b7p-55},
{0x1.67000074e6fadp-1, 0x1.1fcea6b54254cp-57},
{0x1.68ffffedf0faep-1, -0x1.c7e274c590efdp-56},
{0x1.6b0000763c5bcp-1, -0x1.ac16848dcda01p-55},
{0x1.6d0001e5cc1f6p-1, 0x1.33f1c9d499311p-55},
{0x1.6efffeb05f63ep-1, -0x1.e80041ae22d53p-56},
{0x1.710000e86978p-1, 0x1.bff6671097952p-56},
{0x1.72ffffc67e912p-1, 0x1.c00e226bd8724p-55},
{0x1.74fffdf81116ap-1, -0x1.e02916ef101d2p-57},
{0x1.770000f679c9p-1, -0x1.7fc71cd549c74p-57},
{0x1.78ffffa7ec835p-1, 0x1.1bec19ef50483p-55},
{0x1.7affffe20c2e6p-1, -0x1.07e1729cc6465p-56},
{0x1.7cfffed3fc9p-1, -0x1.08072087b8b1cp-55},
{0x1.7efffe9261a76p-1, 0x1.dc0286d9df9aep-55},
{0x1.81000049ca3e8p-1, 0x1.97fd251e54c33p-55},
{0x1.8300017932c8fp-1, -0x1.afee9b630f381p-55},
{0x1.850000633739cp-1, 0x1.9bfbf6b6535bcp-55},
{0x1.87000204289c6p-1, -0x1.bbf65f3117b75p-55},
{0x1.88fffebf57904p-1, -0x1.9006ea23dcb57p-55},
{0x1.8b00022bc04dfp-1, -0x1.d00df38e04b0ap-56},
{0x1.8cfffe50c1b8ap-1, -0x1.8007146ff9f05p-55},
{0x1.8effffc918e43p-1, 0x1.3817bd07a7038p-55},
{0x1.910001efa5fc7p-1, 0x1.93e9176dfb403p-55},
{0x1.9300013467bb9p-1, 0x1.f804e4b980276p-56},
{0x1.94fffe6ee076fp-1, -0x1.f7ef0d9ff622ep-55},
{0x1.96fffde3c12d1p-1, -0x1.082aa962638bap-56},
{0x1.98ffff4458a0dp-1, -0x1.7801b9164a8efp-55},
{0x1.9afffdd982e3ep-1, -0x1.740e08a5a9337p-55},
{0x1.9cfffed49fb66p-1, 0x1.fce08c19bep-60},
{0x1.9f00020f19c51p-1, -0x1.a3faa27885b0ap-55},
{0x1.a10001145b006p-1, 0x1.4ff489958da56p-56},
{0x1.a300007bbf6fap-1, 0x1.cbeab8a2b6d18p-55},
{0x1.a500010971d79p-1, 0x1.8fecadd78793p-55},
{0x1.a70001df52e48p-1, -0x1.f41763dd8abdbp-55},
{0x1.a90001c593352p-1, -0x1.ebf0284c27612p-55},
{0x1.ab0002a4f3e4bp-1, -0x1.9fd043cff3f5fp-57},
{0x1.acfffd7ae1ed1p-1, -0x1.23ee7129070b4p-55},
{0x1.aefffee510478p-1, 0x1.a063ee00edea3p-57},
{0x1.b0fffdb650d5bp-1, 0x1.a06c8381f0ab9p-58},
{0x1.b2ffffeaaca57p-1, -0x1.9011e74233c1dp-56},
{0x1.b4fffd995badcp-1, -0x1.9ff1068862a9fp-56},
{0x1.b7000249e659cp-1, 0x1.aff45d0864f3ep-55},
{0x1.b8ffff987164p-1, 0x1.cfe7796c2c3f9p-56},
{0x1.bafffd204cb4fp-1, -0x1.3ff27eef22bc4p-57},
{0x1.bcfffd2415c45p-1, -0x1.cffb7ee3bea21p-57},
{0x1.beffff86309dfp-1, -0x1.14103972e0b5cp-55},
{0x1.c0fffe1b57653p-1, 0x1.bc16494b76a19p-55},
{0x1.c2ffff1fa57e3p-1, -0x1.4feef8d30c6edp-57},
{0x1.c4fffdcbfe424p-1, -0x1.43f68bcec4775p-55},
{0x1.c6fffed54b9f7p-1, 0x1.47ea3f053e0ecp-55},
{0x1.c8fffeb998fd5p-1, 0x1.383068df992f1p-56},
{0x1.cb0002125219ap-1, -0x1.8fd8e64180e04p-57},
{0x1.ccfffdd94469cp-1, 0x1.e7ebe1cc7ea72p-55},
{0x1.cefffeafdc476p-1, 0x1.ebe39ad9f88fep-55},
{0x1.d1000169af82bp-1, 0x1.57d91a8b95a71p-56},
{0x1.d30000d0ff71dp-1, 0x1.9c1906970c7dap-55},
{0x1.d4fffea790fc4p-1, -0x1.80e37c558fe0cp-58},
{0x1.d70002edc87e5p-1, -0x1.f80d64dc10f44p-56},
{0x1.d900021dc82aap-1, -0x1.47c8f94fd5c5cp-56},
{0x1.dafffd86b0283p-1, 0x1.c7f1dc521617ep-55},
{0x1.dd000296c4739p-1, 0x1.8019eb2ffb153p-55},
{0x1.defffe54490f5p-1, 0x1.e00d2c652cc89p-57},
{0x1.e0fffcdabf694p-1, -0x1.f8340202d69d2p-56},
{0x1.e2fffdb52c8ddp-1, 0x1.b00c1ca1b0864p-56},
{0x1.e4ffff24216efp-1, 0x1.2ffa8b094ab51p-56},
{0x1.e6fffe88a5e11p-1, -0x1.7f673b1efbe59p-58},
{0x1.e9000119eff0dp-1, -0x1.4808d5e0bc801p-55},
{0x1.eafffdfa51744p-1, 0x1.80006d54320b5p-56},
{0x1.ed0001a127fa1p-1, -0x1.002f860565c92p-58},
{0x1.ef00007babcc4p-1, -0x1.540445d35e611p-55},
{0x1.f0ffff57a8d02p-1, -0x1.ffb3139ef9105p-59},
{0x1.f30001ee58ac7p-1, 0x1.a81acf2731155p-55},
{0x1.f4ffff5823494p-1, 0x1.a3f41d4d7c743p-55},
{0x1.f6ffffca94c6bp-1, -0x1.202f41c987875p-57},
{0x1.f8fffe1f9c441p-1, 0x1.77dd1f477e74bp-56},
{0x1.fafffd2e0e37ep-1, -0x1.f01199a7ca331p-57},
{0x1.fd0001c77e49ep-1, 0x1.181ee4bceacb1p-56},
{0x1.feffff7e0c331p-1, -0x1.e05370170875ap-57},
{0x1.00ffff465606ep+0, -0x1.a7ead491c0adap-55},
{0x1.02ffff3867a58p+0, -0x1.77f69c3fcb2ep-54},
{0x1.04ffffdfc0d17p+0, 0x1.7bffe34cb945bp-54},
{0x1.0700003cd4d82p+0, 0x1.20083c0e456cbp-55},
{0x1.08ffff9f2cbe8p+0, -0x1.dffdfbe37751ap-57},
{0x1.0b000010cda65p+0, -0x1.13f7faee626ebp-54},
{0x1.0d00001a4d338p+0, 0x1.07dfa79489ff7p-55},
{0x1.0effffadafdfdp+0, -0x1.7040570d66bcp-56},
{0x1.110000bbafd96p+0, 0x1.e80d4846d0b62p-55},
{0x1.12ffffae5f45dp+0, 0x1.dbffa64fd36efp-54},
{0x1.150000dd59ad9p+0, 0x1.a0077701250aep-54},
{0x1.170000f21559ap+0, 0x1.dfdf9e2e3deeep-55},
{0x1.18ffffc275426p+0, 0x1.10030dc3b7273p-54},
{0x1.1b000123d3c59p+0, 0x1.97f7980030188p-54},
{0x1.1cffff8299eb7p+0, -0x1.5f932ab9f8c67p-57},
{0x1.1effff48ad4p+0, 0x1.37fbf9da75bebp-54},
{0x1.210000c8b86a4p+0, 0x1.f806b91fd5b22p-54},
{0x1.2300003854303p+0, 0x1.3ffc2eb9fbf33p-54},
{0x1.24fffffbcf684p+0, 0x1.601e77e2e2e72p-56},
{0x1.26ffff52921d9p+0, 0x1.ffcbb767f0c61p-56},
{0x1.2900014933a3cp+0, -0x1.202ca3c02412bp-56},
{0x1.2b00014556313p+0, -0x1.2808233f21f02p-54},
{0x1.2cfffebfe523bp+0, -0x1.8ff7e384fdcf2p-55},
{0x1.2f0000bb8ad96p+0, -0x1.5ff51503041c5p-55},
{0x1.30ffffb7ae2afp+0, -0x1.10071885e289dp-55},
{0x1.32ffffeac5f7fp+0, -0x1.1ff5d3fb7b715p-54},
{0x1.350000ca66756p+0, 0x1.57f82228b82bdp-54},
{0x1.3700011fbf721p+0, 0x1.000bac40dd5ccp-55},
{0x1.38ffff9592fb9p+0, -0x1.43f9d2db2a751p-54},
{0x1.3b00004ddd242p+0, 0x1.57f6b707638e1p-55},
{0x1.3cffff5b2c957p+0, 0x1.a023a10bf1231p-56},
{0x1.3efffeab0b418p+0, 0x1.87f6d66b152bp-54},
{0x1.410001532aff4p+0, 0x1.7f8375f198524p-57},
{0x1.4300017478b29p+0, 0x1.301e672dc5143p-55},
{0x1.44fffe795b463p+0, 0x1.9ff69b8b2895ap-55},
{0x1.46fffe80475ep+0, -0x1.5c0b19bc2f254p-54},
{0x1.48fffef6fc1e7p+0, 0x1.b4009f23a2a72p-54},
{0x1.4afffe5bea704p+0, -0x1.4ffb7bf0d7d45p-54},
{0x1.4d000171027dep+0, -0x1.9c06471dc6a3dp-54},
{0x1.4f0000ff03ee2p+0, 0x1.77f890b85531cp-54},
{0x1.5100012dc4bd1p+0, 0x1.004657166a436p-57},
{0x1.530001605277ap+0, -0x1.6bfcece233209p-54},
{0x1.54fffecdb704cp+0, -0x1.902720505a1d7p-55},
{0x1.56fffef5f54a9p+0, 0x1.bbfe60ec96412p-54},
{0x1.5900017e61012p+0, 0x1.87ec581afef9p-55},
{0x1.5b00003c93e92p+0, -0x1.f41080abf0ccp-54},
{0x1.5d0001d4919bcp+0, -0x1.8812afb254729p-54},
{0x1.5efffe7b87a89p+0, -0x1.47eb780ed6904p-54},
},
};

#define UNI_M_POW_LOG_TABLE_BITS 7
#define UNI_M_POW_LOG_POLY_ORDER 8
struct uni_m_pow_log_table {
    double ln2hi;
    double ln2lo;
    double poly[UNI_M_POW_LOG_POLY_ORDER - 1]; /* First coefficient is 1.  */
    /* Note: the pad field is unused, but allows slightly faster indexing.  */
    struct {
        double invc, pad, logc, logctail;
    } tab[1 << UNI_M_POW_LOG_TABLE_BITS];
};
/*
 * Data for the uni_m_log part of uni_m_pow.
 *
 * Copyright (c) 2018, Arm Limited.
 * SPDX-License-Identifier: MIT
 */

static const struct uni_m_pow_log_table uni_m_pow_log_data = {
.ln2hi = 0x1.62e42fefa3800p-1,
.ln2lo = 0x1.ef35793c76730p-45,
.poly = {
// relative error: 0x1.11922ap-70
// in -0x1.6bp-8 0x1.6bp-8
// Coefficients are scaled to match the scaling during evaluation.
-0x1p-1,
0x1.555555555556p-2 * -2,
-0x1.0000000000006p-2 * -2,
0x1.999999959554ep-3 * 4,
-0x1.555555529a47ap-3 * 4,
0x1.2495b9b4845e9p-3 * -8,
-0x1.0002b8b263fc3p-3 * -8,
},
/* Algorithm:

    x = 2^k z
    uni_m_log(x) = k ln2 + uni_m_log(c) + uni_m_log(z/c)
    uni_m_log(z/c) = poly(z/c - 1)

where z is in [0x1.69555p-1; 0x1.69555p0] which is split into (1 << UNI_M_POW_LOG_TABLE_BITS) subintervals
and z falls into the ith one, then table entries are computed as

    tab[i].invc = 1/c
    tab[i].logc = round(0x1p43*uni_m_log(c))/0x1p43
    tab[i].logctail = (double)(uni_m_log(c) - logc)

where c is chosen near the center of the subinterval such that 1/c has only a
few precision bits so z/c - 1 is exactly representible as double:

    1/c = center < 1 ? round((1 << UNI_M_POW_LOG_TABLE_BITS)/center)/(1 << UNI_M_POW_LOG_TABLE_BITS) : round(2*(1 << UNI_M_POW_LOG_TABLE_BITS)/center)/(1 << UNI_M_POW_LOG_TABLE_BITS)/2

Note: |z/c - 1| < 1/(1 << UNI_M_POW_LOG_TABLE_BITS) for the chosen c, |uni_m_log(c) - logc - logctail| < 0x1p-97,
the last few bits of logc are rounded away so k*ln2hi + logc has no rounding
error and the interval for z is selected such that near x == 1, where uni_m_log(x)
is tiny, large cancellation error is avoided in logc + poly(z/c - 1).  */
.tab = {
#define UNI_M_A(a, b, c) {a, 0, b, c},
UNI_M_A(0x1.6a00000000000p+0, -0x1.62c82f2b9c800p-2, 0x1.ab42428375680p-48)
UNI_M_A(0x1.6800000000000p+0, -0x1.5d1bdbf580800p-2, -0x1.ca508d8e0f720p-46)
UNI_M_A(0x1.6600000000000p+0, -0x1.5767717455800p-2, -0x1.362a4d5b6506dp-45)
UNI_M_A(0x1.6400000000000p+0, -0x1.51aad872df800p-2, -0x1.684e49eb067d5p-49)
UNI_M_A(0x1.6200000000000p+0, -0x1.4be5f95777800p-2, -0x1.41b6993293ee0p-47)
UNI_M_A(0x1.6000000000000p+0, -0x1.4618bc21c6000p-2, 0x1.3d82f484c84ccp-46)
UNI_M_A(0x1.5e00000000000p+0, -0x1.404308686a800p-2, 0x1.c42f3ed820b3ap-50)
UNI_M_A(0x1.5c00000000000p+0, -0x1.3a64c55694800p-2, 0x1.0b1c686519460p-45)
UNI_M_A(0x1.5a00000000000p+0, -0x1.347dd9a988000p-2, 0x1.5594dd4c58092p-45)
UNI_M_A(0x1.5800000000000p+0, -0x1.2e8e2bae12000p-2, 0x1.67b1e99b72bd8p-45)
UNI_M_A(0x1.5600000000000p+0, -0x1.2895a13de8800p-2, 0x1.5ca14b6cfb03fp-46)
UNI_M_A(0x1.5600000000000p+0, -0x1.2895a13de8800p-2, 0x1.5ca14b6cfb03fp-46)
UNI_M_A(0x1.5400000000000p+0, -0x1.22941fbcf7800p-2, -0x1.65a242853da76p-46)
UNI_M_A(0x1.5200000000000p+0, -0x1.1c898c1699800p-2, -0x1.fafbc68e75404p-46)
UNI_M_A(0x1.5000000000000p+0, -0x1.1675cababa800p-2, 0x1.f1fc63382a8f0p-46)
UNI_M_A(0x1.4e00000000000p+0, -0x1.1058bf9ae4800p-2, -0x1.6a8c4fd055a66p-45)
UNI_M_A(0x1.4c00000000000p+0, -0x1.0a324e2739000p-2, -0x1.c6bee7ef4030ep-47)
UNI_M_A(0x1.4a00000000000p+0, -0x1.0402594b4d000p-2, -0x1.036b89ef42d7fp-48)
UNI_M_A(0x1.4a00000000000p+0, -0x1.0402594b4d000p-2, -0x1.036b89ef42d7fp-48)
UNI_M_A(0x1.4800000000000p+0, -0x1.fb9186d5e4000p-3, 0x1.d572aab993c87p-47)
UNI_M_A(0x1.4600000000000p+0, -0x1.ef0adcbdc6000p-3, 0x1.b26b79c86af24p-45)
UNI_M_A(0x1.4400000000000p+0, -0x1.e27076e2af000p-3, -0x1.72f4f543fff10p-46)
UNI_M_A(0x1.4200000000000p+0, -0x1.d5c216b4fc000p-3, 0x1.1ba91bbca681bp-45)
UNI_M_A(0x1.4000000000000p+0, -0x1.c8ff7c79aa000p-3, 0x1.7794f689f8434p-45)
UNI_M_A(0x1.4000000000000p+0, -0x1.c8ff7c79aa000p-3, 0x1.7794f689f8434p-45)
UNI_M_A(0x1.3e00000000000p+0, -0x1.bc286742d9000p-3, 0x1.94eb0318bb78fp-46)
UNI_M_A(0x1.3c00000000000p+0, -0x1.af3c94e80c000p-3, 0x1.a4e633fcd9066p-52)
UNI_M_A(0x1.3a00000000000p+0, -0x1.a23bc1fe2b000p-3, -0x1.58c64dc46c1eap-45)
UNI_M_A(0x1.3a00000000000p+0, -0x1.a23bc1fe2b000p-3, -0x1.58c64dc46c1eap-45)
UNI_M_A(0x1.3800000000000p+0, -0x1.9525a9cf45000p-3, -0x1.ad1d904c1d4e3p-45)
UNI_M_A(0x1.3600000000000p+0, -0x1.87fa06520d000p-3, 0x1.bbdbf7fdbfa09p-45)
UNI_M_A(0x1.3400000000000p+0, -0x1.7ab890210e000p-3, 0x1.bdb9072534a58p-45)
UNI_M_A(0x1.3400000000000p+0, -0x1.7ab890210e000p-3, 0x1.bdb9072534a58p-45)
UNI_M_A(0x1.3200000000000p+0, -0x1.6d60fe719d000p-3, -0x1.0e46aa3b2e266p-46)
UNI_M_A(0x1.3000000000000p+0, -0x1.5ff3070a79000p-3, -0x1.e9e439f105039p-46)
UNI_M_A(0x1.3000000000000p+0, -0x1.5ff3070a79000p-3, -0x1.e9e439f105039p-46)
UNI_M_A(0x1.2e00000000000p+0, -0x1.526e5e3a1b000p-3, -0x1.0de8b90075b8fp-45)
UNI_M_A(0x1.2c00000000000p+0, -0x1.44d2b6ccb8000p-3, 0x1.70cc16135783cp-46)
UNI_M_A(0x1.2c00000000000p+0, -0x1.44d2b6ccb8000p-3, 0x1.70cc16135783cp-46)
UNI_M_A(0x1.2a00000000000p+0, -0x1.371fc201e9000p-3, 0x1.178864d27543ap-48)
UNI_M_A(0x1.2800000000000p+0, -0x1.29552f81ff000p-3, -0x1.48d301771c408p-45)
UNI_M_A(0x1.2600000000000p+0, -0x1.1b72ad52f6000p-3, -0x1.e80a41811a396p-45)
UNI_M_A(0x1.2600000000000p+0, -0x1.1b72ad52f6000p-3, -0x1.e80a41811a396p-45)
UNI_M_A(0x1.2400000000000p+0, -0x1.0d77e7cd09000p-3, 0x1.a699688e85bf4p-47)
UNI_M_A(0x1.2400000000000p+0, -0x1.0d77e7cd09000p-3, 0x1.a699688e85bf4p-47)
UNI_M_A(0x1.2200000000000p+0, -0x1.fec9131dbe000p-4, -0x1.575545ca333f2p-45)
UNI_M_A(0x1.2000000000000p+0, -0x1.e27076e2b0000p-4, 0x1.a342c2af0003cp-45)
UNI_M_A(0x1.2000000000000p+0, -0x1.e27076e2b0000p-4, 0x1.a342c2af0003cp-45)
UNI_M_A(0x1.1e00000000000p+0, -0x1.c5e548f5bc000p-4, -0x1.d0c57585fbe06p-46)
UNI_M_A(0x1.1c00000000000p+0, -0x1.a926d3a4ae000p-4, 0x1.53935e85baac8p-45)
UNI_M_A(0x1.1c00000000000p+0, -0x1.a926d3a4ae000p-4, 0x1.53935e85baac8p-45)
UNI_M_A(0x1.1a00000000000p+0, -0x1.8c345d631a000p-4, 0x1.37c294d2f5668p-46)
UNI_M_A(0x1.1a00000000000p+0, -0x1.8c345d631a000p-4, 0x1.37c294d2f5668p-46)
UNI_M_A(0x1.1800000000000p+0, -0x1.6f0d28ae56000p-4, -0x1.69737c93373dap-45)
UNI_M_A(0x1.1600000000000p+0, -0x1.51b073f062000p-4, 0x1.f025b61c65e57p-46)
UNI_M_A(0x1.1600000000000p+0, -0x1.51b073f062000p-4, 0x1.f025b61c65e57p-46)
UNI_M_A(0x1.1400000000000p+0, -0x1.341d7961be000p-4, 0x1.c5edaccf913dfp-45)
UNI_M_A(0x1.1400000000000p+0, -0x1.341d7961be000p-4, 0x1.c5edaccf913dfp-45)
UNI_M_A(0x1.1200000000000p+0, -0x1.16536eea38000p-4, 0x1.47c5e768fa309p-46)
UNI_M_A(0x1.1000000000000p+0, -0x1.f0a30c0118000p-5, 0x1.d599e83368e91p-45)
UNI_M_A(0x1.1000000000000p+0, -0x1.f0a30c0118000p-5, 0x1.d599e83368e91p-45)
UNI_M_A(0x1.0e00000000000p+0, -0x1.b42dd71198000p-5, 0x1.c827ae5d6704cp-46)
UNI_M_A(0x1.0e00000000000p+0, -0x1.b42dd71198000p-5, 0x1.c827ae5d6704cp-46)
UNI_M_A(0x1.0c00000000000p+0, -0x1.77458f632c000p-5, -0x1.cfc4634f2a1eep-45)
UNI_M_A(0x1.0c00000000000p+0, -0x1.77458f632c000p-5, -0x1.cfc4634f2a1eep-45)
UNI_M_A(0x1.0a00000000000p+0, -0x1.39e87b9fec000p-5, 0x1.502b7f526feaap-48)
UNI_M_A(0x1.0a00000000000p+0, -0x1.39e87b9fec000p-5, 0x1.502b7f526feaap-48)
UNI_M_A(0x1.0800000000000p+0, -0x1.f829b0e780000p-6, -0x1.980267c7e09e4p-45)
UNI_M_A(0x1.0800000000000p+0, -0x1.f829b0e780000p-6, -0x1.980267c7e09e4p-45)
UNI_M_A(0x1.0600000000000p+0, -0x1.7b91b07d58000p-6, -0x1.88d5493faa639p-45)
UNI_M_A(0x1.0400000000000p+0, -0x1.fc0a8b0fc0000p-7, -0x1.f1e7cf6d3a69cp-50)
UNI_M_A(0x1.0400000000000p+0, -0x1.fc0a8b0fc0000p-7, -0x1.f1e7cf6d3a69cp-50)
UNI_M_A(0x1.0200000000000p+0, -0x1.fe02a6b100000p-8, -0x1.9e23f0dda40e4p-46)
UNI_M_A(0x1.0200000000000p+0, -0x1.fe02a6b100000p-8, -0x1.9e23f0dda40e4p-46)
UNI_M_A(0x1.0000000000000p+0, 0x0.0000000000000p+0, 0x0.0000000000000p+0)
UNI_M_A(0x1.0000000000000p+0, 0x0.0000000000000p+0, 0x0.0000000000000p+0)
UNI_M_A(0x1.fc00000000000p-1, 0x1.0101575890000p-7, -0x1.0c76b999d2be8p-46)
UNI_M_A(0x1.f800000000000p-1, 0x1.0205658938000p-6, -0x1.3dc5b06e2f7d2p-45)
UNI_M_A(0x1.f400000000000p-1, 0x1.8492528c90000p-6, -0x1.aa0ba325a0c34p-45)
UNI_M_A(0x1.f000000000000p-1, 0x1.0415d89e74000p-5, 0x1.111c05cf1d753p-47)
UNI_M_A(0x1.ec00000000000p-1, 0x1.466aed42e0000p-5, -0x1.c167375bdfd28p-45)
UNI_M_A(0x1.e800000000000p-1, 0x1.894aa149fc000p-5, -0x1.97995d05a267dp-46)
UNI_M_A(0x1.e400000000000p-1, 0x1.ccb73cdddc000p-5, -0x1.a68f247d82807p-46)
UNI_M_A(0x1.e200000000000p-1, 0x1.eea31c006c000p-5, -0x1.e113e4fc93b7bp-47)
UNI_M_A(0x1.de00000000000p-1, 0x1.1973bd1466000p-4, -0x1.5325d560d9e9bp-45)
UNI_M_A(0x1.da00000000000p-1, 0x1.3bdf5a7d1e000p-4, 0x1.cc85ea5db4ed7p-45)
UNI_M_A(0x1.d600000000000p-1, 0x1.5e95a4d97a000p-4, -0x1.c69063c5d1d1ep-45)
UNI_M_A(0x1.d400000000000p-1, 0x1.700d30aeac000p-4, 0x1.c1e8da99ded32p-49)
UNI_M_A(0x1.d000000000000p-1, 0x1.9335e5d594000p-4, 0x1.3115c3abd47dap-45)
UNI_M_A(0x1.cc00000000000p-1, 0x1.b6ac88dad6000p-4, -0x1.390802bf768e5p-46)
UNI_M_A(0x1.ca00000000000p-1, 0x1.c885801bc4000p-4, 0x1.646d1c65aacd3p-45)
UNI_M_A(0x1.c600000000000p-1, 0x1.ec739830a2000p-4, -0x1.dc068afe645e0p-45)
UNI_M_A(0x1.c400000000000p-1, 0x1.fe89139dbe000p-4, -0x1.534d64fa10afdp-45)
UNI_M_A(0x1.c000000000000p-1, 0x1.1178e8227e000p-3, 0x1.1ef78ce2d07f2p-45)
UNI_M_A(0x1.be00000000000p-1, 0x1.1aa2b7e23f000p-3, 0x1.ca78e44389934p-45)
UNI_M_A(0x1.ba00000000000p-1, 0x1.2d1610c868000p-3, 0x1.39d6ccb81b4a1p-47)
UNI_M_A(0x1.b800000000000p-1, 0x1.365fcb0159000p-3, 0x1.62fa8234b7289p-51)
UNI_M_A(0x1.b400000000000p-1, 0x1.4913d8333b000p-3, 0x1.5837954fdb678p-45)
UNI_M_A(0x1.b200000000000p-1, 0x1.527e5e4a1b000p-3, 0x1.633e8e5697dc7p-45)
UNI_M_A(0x1.ae00000000000p-1, 0x1.6574ebe8c1000p-3, 0x1.9cf8b2c3c2e78p-46)
UNI_M_A(0x1.ac00000000000p-1, 0x1.6f0128b757000p-3, -0x1.5118de59c21e1p-45)
UNI_M_A(0x1.aa00000000000p-1, 0x1.7898d85445000p-3, -0x1.c661070914305p-46)
UNI_M_A(0x1.a600000000000p-1, 0x1.8beafeb390000p-3, -0x1.73d54aae92cd1p-47)
UNI_M_A(0x1.a400000000000p-1, 0x1.95a5adcf70000p-3, 0x1.7f22858a0ff6fp-47)
UNI_M_A(0x1.a000000000000p-1, 0x1.a93ed3c8ae000p-3, -0x1.8724350562169p-45)
UNI_M_A(0x1.9e00000000000p-1, 0x1.b31d8575bd000p-3, -0x1.c358d4eace1aap-47)
UNI_M_A(0x1.9c00000000000p-1, 0x1.bd087383be000p-3, -0x1.d4bc4595412b6p-45)
UNI_M_A(0x1.9a00000000000p-1, 0x1.c6ffbc6f01000p-3, -0x1.1ec72c5962bd2p-48)
UNI_M_A(0x1.9600000000000p-1, 0x1.db13db0d49000p-3, -0x1.aff2af715b035p-45)
UNI_M_A(0x1.9400000000000p-1, 0x1.e530effe71000p-3, 0x1.212276041f430p-51)
UNI_M_A(0x1.9200000000000p-1, 0x1.ef5ade4dd0000p-3, -0x1.a211565bb8e11p-51)
UNI_M_A(0x1.9000000000000p-1, 0x1.f991c6cb3b000p-3, 0x1.bcbecca0cdf30p-46)
UNI_M_A(0x1.8c00000000000p-1, 0x1.07138604d5800p-2, 0x1.89cdb16ed4e91p-48)
UNI_M_A(0x1.8a00000000000p-1, 0x1.0c42d67616000p-2, 0x1.7188b163ceae9p-45)
UNI_M_A(0x1.8800000000000p-1, 0x1.1178e8227e800p-2, -0x1.c210e63a5f01cp-45)
UNI_M_A(0x1.8600000000000p-1, 0x1.16b5ccbacf800p-2, 0x1.b9acdf7a51681p-45)
UNI_M_A(0x1.8400000000000p-1, 0x1.1bf99635a6800p-2, 0x1.ca6ed5147bdb7p-45)
UNI_M_A(0x1.8200000000000p-1, 0x1.214456d0eb800p-2, 0x1.a87deba46baeap-47)
UNI_M_A(0x1.7e00000000000p-1, 0x1.2bef07cdc9000p-2, 0x1.a9cfa4a5004f4p-45)
UNI_M_A(0x1.7c00000000000p-1, 0x1.314f1e1d36000p-2, -0x1.8e27ad3213cb8p-45)
UNI_M_A(0x1.7a00000000000p-1, 0x1.36b6776be1000p-2, 0x1.16ecdb0f177c8p-46)
UNI_M_A(0x1.7800000000000p-1, 0x1.3c25277333000p-2, 0x1.83b54b606bd5cp-46)
UNI_M_A(0x1.7600000000000p-1, 0x1.419b423d5e800p-2, 0x1.8e436ec90e09dp-47)
UNI_M_A(0x1.7400000000000p-1, 0x1.4718dc271c800p-2, -0x1.f27ce0967d675p-45)
UNI_M_A(0x1.7200000000000p-1, 0x1.4c9e09e173000p-2, -0x1.e20891b0ad8a4p-45)
UNI_M_A(0x1.7000000000000p-1, 0x1.522ae0738a000p-2, 0x1.ebe708164c759p-45)
UNI_M_A(0x1.6e00000000000p-1, 0x1.57bf753c8d000p-2, 0x1.fadedee5d40efp-46)
UNI_M_A(0x1.6c00000000000p-1, 0x1.5d5bddf596000p-2, -0x1.a0b2a08a465dcp-47)
},
};

UNI_UNUSED static double uni_m_math_xflow(uint32_t sign, double y)
{
    return (uni_m_barrier(sign ? -y : y) * y);
}

UNI_UNUSED static double uni_m_math_uflow(uint32_t sign)
{
    return uni_m_math_xflow(sign, 0x1p-767);
}

UNI_UNUSED static double uni_m_math_oflow(uint32_t sign)
{
    return uni_m_math_xflow(sign, 0x1p769);
}

UNI_UNUSED static double uni_m_math_divzero(uint32_t sign)
{
    return uni_m_barrier(sign ? -1.0 : 1.0) / 0.0;
}

UNI_UNUSED static double uni_m_math_invalid(double x)
{
    return (x - x) / (x - x);
}

UNI_UNUSED static double uni_m_scalbn(double x, int n)
{
    union {double f; uint64_t i;} u;
    double y = x;

    if (n > 1023) {
        y *= 0x1p1023;
        n -= 1023;
        if (n > 1023) {
            y *= 0x1p1023;
            n -= 1023;
            if (n > 1023)
                n = 1023;
        }
    } else if (n < -1022) {
        /* make sure final n < -53 to avoid double
           rounding in the subnormal range */
        y *= 0x1p-1022 * 0x1p53;
        n += 1022 - 53;
        if (n < -1022) {
            y *= 0x1p-1022 * 0x1p53;
            n += 1022 - 53;
            if (n < -1022)
                n = -1022;
        }
    }
    u.i = (uint64_t)(0x3ff+n)<<52;
    x = y * u.f;
    return x;
}

/* origin: FreeBSD /usr/src/lib/msun/src/k_sin.c */
/*
 * ====================================================
 * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
 *
 * Developed at SunSoft, a Sun Microsystems, Inc. business.
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
 * ====================================================
 */
/* uni_m_sin_reduced( x, y, iy)
 * kernel uni_m_sin function on ~[-pi/4, pi/4] (except on -0), pi/4 ~ 0.7854
 * Input x is assumed to be bounded by ~pi/4 in magnitude.
 * Input y is the tail of x.
 * Input iy indicates whether y is 0. (if iy=0, y assume to be 0).
 *
 * Algorithm
 *      1. Since uni_m_sin(-x) = -uni_m_sin(x), we need only to consider positive x.
 *      2. Callers must return uni_m_sin(-0) = -0 without calling here since our
 *         odd polynomial is not evaluated in a way that preserves -0.
 *         Callers may do the optimization uni_m_sin(x) ~ x for tiny x.
 *      3. uni_m_sin(x) is approximated by a polynomial of degree 13 on
 *         [0,pi/4]
 *                               3            13
 *              uni_m_sin(x) ~ x + uni_m_sin_reduced_S1*x + ... + uni_m_sin_reduced_S6*x
 *         where
 *
 *      |uni_m_sin(x)         2     4     6     8     10     12  |     -58
 *      |----- - (1+uni_m_sin_reduced_S1*x +uni_m_sin_reduced_S2*x +uni_m_sin_reduced_S3*x +uni_m_sin_reduced_S4*x +uni_m_sin_reduced_S5*x  +uni_m_sin_reduced_S6*x   )| <= 2
 *      |  x                                               |
 *
 *      4. uni_m_sin(x+y) = uni_m_sin(x) + uni_m_sin'(x')*y
 *                  ~ uni_m_sin(x) + (1-x*x/2)*y
 *         For better accuracy, let
 *                   3      2      2      2      2
 *              r = x *(uni_m_sin_reduced_S2+x *(uni_m_sin_reduced_S3+x *(uni_m_sin_reduced_S4+x *(uni_m_sin_reduced_S5+x *uni_m_sin_reduced_S6))))
 *         then                   3    2
 *              uni_m_sin(x) = x + (uni_m_sin_reduced_S1*x + (x *(r-y/2)+y))
 */

static const double
uni_m_sin_reduced_S1  = -1.66666666666666324348e-01, /* 0xBFC55555, 0x55555549 */
uni_m_sin_reduced_S2  =  8.33333333332248946124e-03, /* 0x3F811111, 0x1110F8A6 */
uni_m_sin_reduced_S3  = -1.98412698298579493134e-04, /* 0xBF2A01A0, 0x19C161D5 */
uni_m_sin_reduced_S4  =  2.75573137070700676789e-06, /* 0x3EC71DE3, 0x57B1FE7D */
uni_m_sin_reduced_S5  = -2.50507602534068634195e-08, /* 0xBE5AE5E6, 0x8A2B9CEB */
uni_m_sin_reduced_S6  =  1.58969099521155010221e-10; /* 0x3DE5D93A, 0x5ACFD57C */

UNI_UNUSED static double uni_m_sin_reduced(double x, double y, int iy)
{
    double z,r,v,w;

    z = x*x;
    w = z*z;
    r = uni_m_sin_reduced_S2 + z*(uni_m_sin_reduced_S3 + z*uni_m_sin_reduced_S4) + z*w*(uni_m_sin_reduced_S5 + z*uni_m_sin_reduced_S6);
    v = z*x;
    if (iy == 0)
        return x + v*(uni_m_sin_reduced_S1 + z*r);
    else
        return x - ((z*(0.5*y - v*r) - y) - v*uni_m_sin_reduced_S1);
}

/* origin: FreeBSD /usr/src/lib/msun/src/k_cos.c */
/*
 * ====================================================
 * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
 *
 * Developed at SunSoft, a Sun Microsystems, Inc. business.
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
 * ====================================================
 */
/*
 * uni_m_cos_reduced( x,  y )
 * kernel uni_m_cos function on [-pi/4, pi/4], pi/4 ~ 0.785398164
 * Input x is assumed to be bounded by ~pi/4 in magnitude.
 * Input y is the tail of x.
 *
 * Algorithm
 *      1. Since uni_m_cos(-x) = uni_m_cos(x), we need only to consider positive x.
 *      2. if x < 2^-27 (hx<0x3e400000 0), return 1 with inexact if x!=0.
 *      3. uni_m_cos(x) is approximated by a polynomial of degree 14 on
 *         [0,pi/4]
 *                                       4            14
 *              uni_m_cos(x) ~ 1 - x*x/2 + uni_m_cos_reduced_C1*x + ... + uni_m_cos_reduced_C6*x
 *         where the remez error is
 *
 *      |              2     4     6     8     10    12     14 |     -58
 *      |uni_m_cos(x)-(1-.5*x +uni_m_cos_reduced_C1*x +uni_m_cos_reduced_C2*x +uni_m_cos_reduced_C3*x +uni_m_cos_reduced_C4*x +uni_m_cos_reduced_C5*x  +uni_m_cos_reduced_C6*x  )| <= 2
 *      |                                                      |
 *
 *                     4     6     8     10    12     14
 *      4. let r = uni_m_cos_reduced_C1*x +uni_m_cos_reduced_C2*x +uni_m_cos_reduced_C3*x +uni_m_cos_reduced_C4*x +uni_m_cos_reduced_C5*x  +uni_m_cos_reduced_C6*x  , then
 *             uni_m_cos(x) ~ 1 - x*x/2 + r
 *         since uni_m_cos(x+y) ~ uni_m_cos(x) - uni_m_sin(x)*y
 *                        ~ uni_m_cos(x) - x*y,
 *         a correction term is necessary in uni_m_cos(x) and hence
 *              uni_m_cos(x+y) = 1 - (x*x/2 - (r - x*y))
 *         For better accuracy, rearrange to
 *              uni_m_cos(x+y) ~ w + (tmp + (r-x*y))
 *         where w = 1 - x*x/2 and tmp is a tiny correction term
 *         (1 - x*x/2 == w + tmp exactly in infinite precision).
 *         The exactness of w + tmp in infinite precision depends on w
 *         and tmp having the same precision as x.  If they have extra
 *         precision due to compiler bugs, then the extra precision is
 *         only good provided it is retained in all terms of the final
 *         expression for uni_m_cos().  Retention happens in all cases tested
 *         under FreeBSD, so don't pessimize things by forcibly clipping
 *         any extra precision in w.
 */

static const double
uni_m_cos_reduced_C1  =  4.16666666666666019037e-02, /* 0x3FA55555, 0x5555554C */
uni_m_cos_reduced_C2  = -1.38888888888741095749e-03, /* 0xBF56C16C, 0x16C15177 */
uni_m_cos_reduced_C3  =  2.48015872894767294178e-05, /* 0x3EFA01A0, 0x19CB1590 */
uni_m_cos_reduced_C4  = -2.75573143513906633035e-07, /* 0xBE927E4F, 0x809C52AD */
uni_m_cos_reduced_C5  =  2.08757232129817482790e-09, /* 0x3E21EE9E, 0xBDB4B1C4 */
uni_m_cos_reduced_C6  = -1.13596475577881948265e-11; /* 0xBDA8FAE9, 0xBE8838D4 */

UNI_UNUSED static double uni_m_cos_reduced(double x, double y)
{
    double hz,z,r,w;

    z  = x*x;
    w  = z*z;
    r  = z*(uni_m_cos_reduced_C1+z*(uni_m_cos_reduced_C2+z*uni_m_cos_reduced_C3)) + w*w*(uni_m_cos_reduced_C4+z*(uni_m_cos_reduced_C5+z*uni_m_cos_reduced_C6));
    hz = 0.5*z;
    w  = 1.0-hz;
    return w + (((1.0-w)-hz) + (z*r-x*y));
}

/* origin: FreeBSD /usr/src/lib/msun/src/k_tan.c */
/*
 * ====================================================
 * Copyright 2004 Sun Microsystems, Inc.  All Rights Reserved.
 *
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
 * ====================================================
 */
/* uni_m_tan_reduced( x, y, k )
 * kernel uni_m_tan function on ~[-pi/4, pi/4] (except on -0), pi/4 ~ 0.7854
 * Input x is assumed to be bounded by ~pi/4 in magnitude.
 * Input y is the tail of x.
 * Input odd indicates whether uni_m_tan (if odd = 0) or -1/uni_m_tan (if odd = 1) is returned.
 *
 * Algorithm
 *      1. Since uni_m_tan(-x) = -uni_m_tan(x), we need only to consider positive x.
 *      2. Callers must return uni_m_tan(-0) = -0 without calling here since our
 *         odd polynomial is not evaluated in a way that preserves -0.
 *         Callers may do the optimization uni_m_tan(x) ~ x for tiny x.
 *      3. uni_m_tan(x) is approximated by a odd polynomial of degree 27 on
 *         [0,0.67434]
 *                               3             27
 *              uni_m_tan(x) ~ x + T1*x + ... + T13*x
 *         where
 *
 *              |uni_m_tan(x)         2     4            26   |     -59.2
 *              |----- - (1+T1*x +T2*x +.... +T13*x    )| <= 2
 *              |  x                                    |
 *
 *         Note: uni_m_tan(x+y) = uni_m_tan(x) + uni_m_tan'(x)*y
 *                        ~ uni_m_tan(x) + (1+x*x)*y
 *         Therefore, for better accuracy in computing uni_m_tan(x+y), let
 *                   3      2      2       2       2
 *              r = x *(T2+x *(T3+x *(...+x *(T12+x *T13))))
 *         then
 *                                  3    2
 *              uni_m_tan(x+y) = x + (T1*x + (x *(r+y)+y))
 *
 *      4. For x in [0.67434,pi/4],  let y = pi/4 - x, then
 *              uni_m_tan(x) = uni_m_tan(pi/4-y) = (1-uni_m_tan(y))/(1+uni_m_tan(y))
 *                     = 1 - 2*(uni_m_tan(y) - (uni_m_tan(y)^2)/(1+uni_m_tan(y)))
 */

static const double uni_m_tan_reduced_T[] = {
             3.33333333333334091986e-01, /* 3FD55555, 55555563 */
             1.33333333333201242699e-01, /* 3FC11111, 1110FE7A */
             5.39682539762260521377e-02, /* 3FABA1BA, 1BB341FE */
             2.18694882948595424599e-02, /* 3F9664F4, 8406D637 */
             8.86323982359930005737e-03, /* 3F8226E3, E96E8493 */
             3.59207910759131235356e-03, /* 3F6D6D22, C9560328 */
             1.45620945432529025516e-03, /* 3F57DBC8, FEE08315 */
             5.88041240820264096874e-04, /* 3F4344D8, F2F26501 */
             2.46463134818469906812e-04, /* 3F3026F7, 1A8D1068 */
             7.81794442939557092300e-05, /* 3F147E88, A03792A6 */
             7.14072491382608190305e-05, /* 3F12B80F, 32F0A7E9 */
            -1.85586374855275456654e-05, /* BEF375CB, DB605373 */
             2.59073051863633712884e-05, /* 3EFB2A70, 74BF7AD4 */
},
uni_m_tan_reduced_pio4 =       7.85398163397448278999e-01, /* 3FE921FB, 54442D18 */
uni_m_tan_reduced_pio4lo =     3.06161699786838301793e-17; /* 3C81A626, 33145C07 */

UNI_UNUSED static double uni_m_tan_reduced(double x, double y, int odd)
{
    double z, r, v, w, s, a;
    double w0, a0;
    uint32_t hx;
    int big, sign;

    UNI_M_GET_HIGH_WORD(hx,x);
    big = (hx&0x7fffffff) >= 0x3FE59428; /* |x| >= 0.6744 */
    if (big) {
        sign = hx>>31;
        if (sign) {
            x = -x;
            y = -y;
        }
        x = (uni_m_tan_reduced_pio4 - x) + (uni_m_tan_reduced_pio4lo - y);
        y = 0.0;
    }
    z = x * x;
    w = z * z;
    /*
     * Break x^5*(uni_m_tan_reduced_T[1]+x^2*uni_m_tan_reduced_T[2]+...) into
     * x^5(uni_m_tan_reduced_T[1]+x^4*uni_m_tan_reduced_T[3]+...+x^20*uni_m_tan_reduced_T[11]) +
     * x^5(x^2*(uni_m_tan_reduced_T[2]+x^4*uni_m_tan_reduced_T[4]+...+x^22*[T12]))
     */
    r = uni_m_tan_reduced_T[1] + w*(uni_m_tan_reduced_T[3] + w*(uni_m_tan_reduced_T[5] + w*(uni_m_tan_reduced_T[7] + w*(uni_m_tan_reduced_T[9] + w*uni_m_tan_reduced_T[11]))));
    v = z*(uni_m_tan_reduced_T[2] + w*(uni_m_tan_reduced_T[4] + w*(uni_m_tan_reduced_T[6] + w*(uni_m_tan_reduced_T[8] + w*(uni_m_tan_reduced_T[10] + w*uni_m_tan_reduced_T[12])))));
    s = z * x;
    r = y + z*(s*(r + v) + y) + s*uni_m_tan_reduced_T[0];
    w = x + r;
    if (big) {
        s = 1 - 2*odd;
        v = s - 2.0 * (x + (r - w*w/(w + s)));
        return sign ? -v : v;
    }
    if (!odd)
        return w;
    /* -1.0/(x+r) has up to 2ulp error, so compute it accurately */
    w0 = w;
    UNI_M_SET_LOW_WORD(w0, 0);
    v = r - (w0 - x);       /* w0+v = r+x */
    a0 = a = -1.0 / w;
    UNI_M_SET_LOW_WORD(a0, 0);
    return a0 + a*(1.0 + a0*w0 + a0*v);
}

/* origin: FreeBSD /usr/src/lib/msun/src/k_rem_pio2.c */
/*
 * ====================================================
 * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
 *
 * Developed at SunSoft, a Sun Microsystems, Inc. business.
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
 * ====================================================
 */
/*
 * uni_m_rem_pio2_large(x,y,e0,nx,prec)
 * double x[],y[]; int e0,nx,prec;
 *
 * uni_m_rem_pio2_large return the last three digits of N with
 *              y = x - N*pi/2
 * so that |y| < pi/2.
 *
 * The method is to compute the integer (mod 8) and fraction parts of
 * (2/pi)*x without doing the full multiplication. In general we
 * skip the part of the product that are known to be a huge integer (
 * more accurately, = 0 mod 8 ). Thus the number of operations are
 * independent of the exponent of the input.
 *
 * (2/pi) is represented by an array of 24-bit integers in uni_m_rem_pio2_large_ipio2[].
 *
 * Input parameters:
 *      x[]     The input value (must be positive) is broken into nx
 *              pieces of 24-bit integers in double precision format.
 *              x[i] will be the i-th 24 bit of x. The scaled exponent
 *              of x[0] is given in input parameter e0 (i.e., x[0]*2^e0
 *              match x's up to 24 bits.
 *
 *              Example of breaking a double positive z into x[0]+x[1]+x[2]:
 *                      e0 = ilogb(z)-23
 *                      z  = uni_m_scalbn(z,-e0)
 *              for i = 0,1,2
 *                      x[i] = floor(z)
 *                      z    = (z-x[i])*2**24
 *
 *
 *      y[]     ouput result in an array of double precision numbers.
 *              The dimension of y[] is:
 *                      24-bit  precision       1
 *                      53-bit  precision       2
 *                      64-bit  precision       2
 *                      113-bit precision       3
 *              The actual value is the sum of them. Thus for 113-bit
 *              precison, one may have to do something like:
 *
 *              long double t,w,r_head, r_tail;
 *              t = (long double)y[2] + (long double)y[1];
 *              w = (long double)y[0];
 *              r_head = t+w;
 *              r_tail = w - (r_head - t);
 *
 *      e0      The exponent of x[0]. Must be <= 16360 or you need to
 *              expand the uni_m_rem_pio2_large_ipio2 table.
 *
 *      nx      dimension of x[]
 *
 *      prec    an integer indicating the precision:
 *                      0       24  bits (single)
 *                      1       53  bits (double)
 *                      2       64  bits (extended)
 *                      3       113 bits (quad)
 *
 * External function:
 *      double uni_m_scalbn(), floor();
 *
 *
 * Here is the description of some local variables:
 *
 *      jk      jk+1 is the initial number of terms of uni_m_rem_pio2_large_ipio2[] needed
 *              in the computation. The minimum and recommended value
 *              for jk is 3,4,4,6 for single, double, extended, and quad.
 *              jk+1 must be 2 larger than you might expect so that our
 *              recomputation test works. (Up to 24 bits in the integer
 *              part (the 24 bits of it that we compute) and 23 bits in
 *              the fraction part may be lost to cancelation before we
 *              recompute.)
 *
 *      jz      local integer variable indicating the number of
 *              terms of uni_m_rem_pio2_large_ipio2[] used.
 *
 *      jx      nx - 1
 *
 *      jv      index for pointing to the suitable uni_m_rem_pio2_large_ipio2[] for the
 *              computation. In general, we want
 *                      ( 2^e0*x[0] * uni_m_rem_pio2_large_ipio2[jv-1]*2^(-24jv) )/8
 *              is an integer. Thus
 *                      e0-3-24*jv >= 0 or (e0-3)/24 >= jv
 *              Hence jv = max(0,(e0-3)/24).
 *
 *      jp      jp+1 is the number of terms in uni_m_rem_pio2_large_PIo2[] needed, jp = jk.
 *
 *      q[]     double array with integral value, representing the
 *              24-bits chunk of the product of x and 2/pi.
 *
 *      q0      the corresponding exponent of q[0]. Note that the
 *              exponent for q[i] would be q0-24*i.
 *
 *      uni_m_rem_pio2_large_PIo2[]  double precision array, obtained by cutting pi/2
 *              into 24 bits chunks.
 *
 *      f[]     uni_m_rem_pio2_large_ipio2[] in floating point
 *
 *      iq[]    integer array by breaking up q[] in 24-bits chunk.
 *
 *      fq[]    final product of x*(2/pi) in fq[0],..,fq[jk]
 *
 *      ih      integer. If >0 it indicates q[] is >= 0.5, hence
 *              it also indicates the *sign* of the result.
 *
 */
/*
 * Constants:
 * The hexadecimal values are the intended ones for the following
 * constants. The decimal values may be used, provided that the
 * compiler will convert from decimal to binary accurately enough
 * to produce the hexadecimal values shown.
 */

static const int uni_m_rem_pio2_large_init_jk[] = {3,4,4,6}; /* initial value for jk */

/*
 * Table of constants for 2/pi, 396 Hex digits (476 decimal) of 2/pi
 *
 *              integer array, contains the (24*i)-th to (24*i+23)-th
 *              bit of 2/pi after binary point. The corresponding
 *              floating value is
 *
 *                      uni_m_rem_pio2_large_ipio2[i] * 2^(-24(i+1)).
 *
 * NB: This table must have at least (e0-3)/24 + jk terms.
 *     For quad precision (e0 <= 16360, jk = 6), this is 686.
 */
static const int32_t uni_m_rem_pio2_large_ipio2[] = {
0xA2F983, 0x6E4E44, 0x1529FC, 0x2757D1, 0xF534DD, 0xC0DB62,
0x95993C, 0x439041, 0xFE5163, 0xABDEBB, 0xC561B7, 0x246E3A,
0x424DD2, 0xE00649, 0x2EEA09, 0xD1921C, 0xFE1DEB, 0x1CB129,
0xA73EE8, 0x8235F5, 0x2EBB44, 0x84E99C, 0x7026B4, 0x5F7E41,
0x3991D6, 0x398353, 0x39F49C, 0x845F8B, 0xBDF928, 0x3B1FF8,
0x97FFDE, 0x05980F, 0xEF2F11, 0x8B5A0A, 0x6D1F6D, 0x367ECF,
0x27CB09, 0xB74F46, 0x3F669E, 0x5FEA2D, 0x7527BA, 0xC7EBE5,
0xF17B3D, 0x0739F7, 0x8A5292, 0xEA6BFB, 0x5FB11F, 0x8D5D08,
0x560330, 0x46FC7B, 0x6BABF0, 0xCFBC20, 0x9AF436, 0x1DA9E3,
0x91615E, 0xE61B08, 0x659985, 0x5F14A0, 0x68408D, 0xFFD880,
0x4D7327, 0x310606, 0x1556CA, 0x73A8C9, 0x60E27B, 0xC08C6B,

};

static const double uni_m_rem_pio2_large_PIo2[] = {
  1.57079625129699707031e+00, /* 0x3FF921FB, 0x40000000 */
  7.54978941586159635335e-08, /* 0x3E74442D, 0x00000000 */
  5.39030252995776476554e-15, /* 0x3CF84698, 0x80000000 */
  3.28200341580791294123e-22, /* 0x3B78CC51, 0x60000000 */
  1.27065575308067607349e-29, /* 0x39F01B83, 0x80000000 */
  1.22933308981111328932e-36, /* 0x387A2520, 0x40000000 */
  2.73370053816464559624e-44, /* 0x36E38222, 0x80000000 */
  2.16741683877804819444e-51, /* 0x3569F31D, 0x00000000 */
};

UNI_UNUSED static int uni_m_rem_pio2_large(double *x, double *y, int e0, int nx, int prec)
{
    int32_t jz,jx,jv,jp,jk,carry,n,iq[20],i,j,k,m,q0,ih;
    double z,fw,f[20],fq[20],q[20];

    /* initialize jk*/
    jk = uni_m_rem_pio2_large_init_jk[prec];
    jp = jk;

    /* determine jx,jv,q0, note that 3>q0 */
    jx = nx-1;
    jv = (e0-3)/24;  if(jv<0) jv=0;
    q0 = e0-24*(jv+1);

    /* set up f[0] to f[jx+jk] where f[jx+jk] = uni_m_rem_pio2_large_ipio2[jv+jk] */
    j = jv-jx; m = jx+jk;
    for (i=0; i<=m; i++,j++)
        f[i] = j<0 ? 0.0 : (double)uni_m_rem_pio2_large_ipio2[j];

    /* compute q[0],q[1],...q[jk] */
    for (i=0; i<=jk; i++) {
        for (j=0,fw=0.0; j<=jx; j++)
            fw += x[j]*f[jx+i-j];
        q[i] = fw;
    }

    jz = jk;
recompute:
    /* distill q[] into iq[] reversingly */
    for (i=0,j=jz,z=q[jz]; j>0; i++,j--) {
        fw    = (double)(int32_t)(0x1p-24*z);
        iq[i] = (int32_t)(z - 0x1p24*fw);
        z     = q[j-1]+fw;
    }

    /* compute n */
    z  = uni_m_scalbn(z,q0);       /* actual value of z */
    z -= 8.0*floor(z*0.125); /* trim off integer >= 8 */
    n  = (int32_t)z;
    z -= (double)n;
    ih = 0;
    if (q0 > 0) {  /* need iq[jz-1] to determine n */
        i  = iq[jz-1]>>(24-q0); n += i;
        iq[jz-1] -= i<<(24-q0);
        ih = iq[jz-1]>>(23-q0);
    }
    else if (q0 == 0) ih = iq[jz-1]>>23;
    else if (z >= 0.5) ih = 2;

    if (ih > 0) {  /* q > 0.5 */
        n += 1; carry = 0;
        for (i=0; i<jz; i++) {  /* compute 1-q */
            j = iq[i];
            if (carry == 0) {
                if (j != 0) {
                    carry = 1;
                    iq[i] = 0x1000000 - j;
                }
            } else
                iq[i] = 0xffffff - j;
        }
        if (q0 > 0) {  /* rare case: chance is 1 in 12 */
            switch(q0) {
            case 1:
                iq[jz-1] &= 0x7fffff; break;
            case 2:
                iq[jz-1] &= 0x3fffff; break;
            }
        }
        if (ih == 2) {
            z = 1.0 - z;
            if (carry != 0)
                z -= uni_m_scalbn(1.0,q0);
        }
    }

    /* check if recomputation is needed */
    if (z == 0.0) {
        j = 0;
        for (i=jz-1; i>=jk; i--) j |= iq[i];
        if (j == 0) {  /* need recomputation */
            for (k=1; iq[jk-k]==0; k++);  /* k = no. of terms needed */

            for (i=jz+1; i<=jz+k; i++) {  /* add q[jz+1] to q[jz+k] */
                f[jx+i] = (double)uni_m_rem_pio2_large_ipio2[jv+i];
                for (j=0,fw=0.0; j<=jx; j++)
                    fw += x[j]*f[jx+i-j];
                q[i] = fw;
            }
            jz += k;
            goto recompute;
        }
    }

    /* chop off zero terms */
    if (z == 0.0) {
        jz -= 1;
        q0 -= 24;
        while (iq[jz] == 0) {
            jz--;
            q0 -= 24;
        }
    } else { /* break z into 24-bit if necessary */
        z = uni_m_scalbn(z,-q0);
        if (z >= 0x1p24) {
            fw = (double)(int32_t)(0x1p-24*z);
            iq[jz] = (int32_t)(z - 0x1p24*fw);
            jz += 1;
            q0 += 24;
            iq[jz] = (int32_t)fw;
        } else
            iq[jz] = (int32_t)z;
    }

    /* convert integer "bit" chunk to floating-point value */
    fw = uni_m_scalbn(1.0,q0);
    for (i=jz; i>=0; i--) {
        q[i] = fw*(double)iq[i];
        fw *= 0x1p-24;
    }

    /* compute uni_m_rem_pio2_large_PIo2[0,...,jp]*q[jz,...,0] */
    for(i=jz; i>=0; i--) {
        for (fw=0.0,k=0; k<=jp && k<=jz-i; k++)
            fw += uni_m_rem_pio2_large_PIo2[k]*q[i+k];
        fq[jz-i] = fw;
    }

    /* compress fq[] into y[] */
    switch(prec) {
    case 0:
        fw = 0.0;
        for (i=jz; i>=0; i--)
            fw += fq[i];
        y[0] = ih==0 ? fw : -fw;
        break;
    case 1:
    case 2:
        fw = 0.0;
        for (i=jz; i>=0; i--)
            fw += fq[i];
        // TODO: drop excess precision here once double is used
        fw = (double)fw;
        y[0] = ih==0 ? fw : -fw;
        fw = fq[0]-fw;
        for (i=1; i<=jz; i++)
            fw += fq[i];
        y[1] = ih==0 ? fw : -fw;
        break;
    case 3:  /* painful */
        for (i=jz; i>0; i--) {
            fw      = fq[i-1]+fq[i];
            fq[i]  += fq[i-1]-fw;
            fq[i-1] = fw;
        }
        for (i=jz; i>1; i--) {
            fw      = fq[i-1]+fq[i];
            fq[i]  += fq[i-1]-fw;
            fq[i-1] = fw;
        }
        for (fw=0.0,i=jz; i>=2; i--)
            fw += fq[i];
        if (ih==0) {
            y[0] =  fq[0]; y[1] =  fq[1]; y[2] =  fw;
        } else {
            y[0] = -fq[0]; y[1] = -fq[1]; y[2] = -fw;
        }
    }
    return n&7;
}

/* origin: FreeBSD /usr/src/lib/msun/src/e_rem_pio2.c */
/*
 * ====================================================
 * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
 *
 * Developed at SunSoft, a Sun Microsystems, Inc. business.
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
 * ====================================================
 *
 * Optimized by Bruce D. Evans.
 */
/* uni_m_rem_pio2(x,y)
 *
 * return the remainder of x rem pi/2 in y[0]+y[1]
 * use uni_m_rem_pio2_large() for large x
 */

#define uni_m_rem_pio2_EPS DBL_EPSILON

/*
 * uni_m_rem_pio2_invpio2:  53 bits of 2/pi
 * uni_m_rem_pio2_pio2_1:   first  33 bit of pi/2
 * uni_m_rem_pio2_pio2_1t:  pi/2 - uni_m_rem_pio2_pio2_1
 * uni_m_rem_pio2_pio2_2:   second 33 bit of pi/2
 * uni_m_rem_pio2_pio2_2t:  pi/2 - (uni_m_rem_pio2_pio2_1+uni_m_rem_pio2_pio2_2)
 * uni_m_rem_pio2_pio2_3:   third  33 bit of pi/2
 * uni_m_rem_pio2_pio2_3t:  pi/2 - (uni_m_rem_pio2_pio2_1+uni_m_rem_pio2_pio2_2+uni_m_rem_pio2_pio2_3)
 */
static const double
uni_m_rem_pio2_toint   = 1.5/uni_m_rem_pio2_EPS,
uni_m_rem_pio2_pio4    = 0x1.921fb54442d18p-1,
uni_m_rem_pio2_invpio2 = 6.36619772367581382433e-01, /* 0x3FE45F30, 0x6DC9C883 */
uni_m_rem_pio2_pio2_1  = 1.57079632673412561417e+00, /* 0x3FF921FB, 0x54400000 */
uni_m_rem_pio2_pio2_1t = 6.07710050650619224932e-11, /* 0x3DD0B461, 0x1A626331 */
uni_m_rem_pio2_pio2_2  = 6.07710050630396597660e-11, /* 0x3DD0B461, 0x1A600000 */
uni_m_rem_pio2_pio2_2t = 2.02226624879595063154e-21, /* 0x3BA3198A, 0x2E037073 */
uni_m_rem_pio2_pio2_3  = 2.02226624871116645580e-21, /* 0x3BA3198A, 0x2E000000 */
uni_m_rem_pio2_pio2_3t = 8.47842766036889956997e-32; /* 0x397B839A, 0x252049C1 */

/* caller must handle the case when reduction is not needed: |x| ~<= pi/4 */
UNI_UNUSED static int uni_m_rem_pio2(double x, double *y)
{
    union {double f; uint64_t i;} u = {x};
    double z,w,t,r,fn;
    double tx[3],ty[2];
    uint32_t ix;
    int sign, n, ex, ey, i;

    sign = u.i>>63;
    ix = u.i>>32 & 0x7fffffff;
    if (ix <= 0x400f6a7a) {  /* |x| ~<= 5pi/4 */
        if ((ix & 0xfffff) == 0x921fb)  /* |x| ~= pi/2 or 2pi/2 */
            goto medium;  /* cancellation -- use medium case */
        if (ix <= 0x4002d97c) {  /* |x| ~<= 3pi/4 */
            if (!sign) {
                z = x - uni_m_rem_pio2_pio2_1;  /* one round good to 85 bits */
                y[0] = z - uni_m_rem_pio2_pio2_1t;
                y[1] = (z-y[0]) - uni_m_rem_pio2_pio2_1t;
                return 1;
            } else {
                z = x + uni_m_rem_pio2_pio2_1;
                y[0] = z + uni_m_rem_pio2_pio2_1t;
                y[1] = (z-y[0]) + uni_m_rem_pio2_pio2_1t;
                return -1;
            }
        } else {
            if (!sign) {
                z = x - 2*uni_m_rem_pio2_pio2_1;
                y[0] = z - 2*uni_m_rem_pio2_pio2_1t;
                y[1] = (z-y[0]) - 2*uni_m_rem_pio2_pio2_1t;
                return 2;
            } else {
                z = x + 2*uni_m_rem_pio2_pio2_1;
                y[0] = z + 2*uni_m_rem_pio2_pio2_1t;
                y[1] = (z-y[0]) + 2*uni_m_rem_pio2_pio2_1t;
                return -2;
            }
        }
    }
    if (ix <= 0x401c463b) {  /* |x| ~<= 9pi/4 */
        if (ix <= 0x4015fdbc) {  /* |x| ~<= 7pi/4 */
            if (ix == 0x4012d97c)  /* |x| ~= 3pi/2 */
                goto medium;
            if (!sign) {
                z = x - 3*uni_m_rem_pio2_pio2_1;
                y[0] = z - 3*uni_m_rem_pio2_pio2_1t;
                y[1] = (z-y[0]) - 3*uni_m_rem_pio2_pio2_1t;
                return 3;
            } else {
                z = x + 3*uni_m_rem_pio2_pio2_1;
                y[0] = z + 3*uni_m_rem_pio2_pio2_1t;
                y[1] = (z-y[0]) + 3*uni_m_rem_pio2_pio2_1t;
                return -3;
            }
        } else {
            if (ix == 0x401921fb)  /* |x| ~= 4pi/2 */
                goto medium;
            if (!sign) {
                z = x - 4*uni_m_rem_pio2_pio2_1;
                y[0] = z - 4*uni_m_rem_pio2_pio2_1t;
                y[1] = (z-y[0]) - 4*uni_m_rem_pio2_pio2_1t;
                return 4;
            } else {
                z = x + 4*uni_m_rem_pio2_pio2_1;
                y[0] = z + 4*uni_m_rem_pio2_pio2_1t;
                y[1] = (z-y[0]) + 4*uni_m_rem_pio2_pio2_1t;
                return -4;
            }
        }
    }
    if (ix < 0x413921fb) {  /* |x| ~< 2^20*(pi/2), medium size */
medium:
        /* rint(x/(pi/2)) */
        fn = (double)x*uni_m_rem_pio2_invpio2 + uni_m_rem_pio2_toint - uni_m_rem_pio2_toint;
        n = (int32_t)fn;
        r = x - fn*uni_m_rem_pio2_pio2_1;
        w = fn*uni_m_rem_pio2_pio2_1t;  /* 1st round, good to 85 bits */
        /* Matters with directed rounding. */
        if (!!(r - w < -uni_m_rem_pio2_pio4)) {
            n--;
            fn--;
            r = x - fn*uni_m_rem_pio2_pio2_1;
            w = fn*uni_m_rem_pio2_pio2_1t;
        } else if (!!(r - w > uni_m_rem_pio2_pio4)) {
            n++;
            fn++;
            r = x - fn*uni_m_rem_pio2_pio2_1;
            w = fn*uni_m_rem_pio2_pio2_1t;
        }
        y[0] = r - w;
        u.f = y[0];
        ey = u.i>>52 & 0x7ff;
        ex = ix>>20;
        if (ex - ey > 16) { /* 2nd round, good to 118 bits */
            t = r;
            w = fn*uni_m_rem_pio2_pio2_2;
            r = t - w;
            w = fn*uni_m_rem_pio2_pio2_2t - ((t-r)-w);
            y[0] = r - w;
            u.f = y[0];
            ey = u.i>>52 & 0x7ff;
            if (ex - ey > 49) {  /* 3rd round, good to 151 bits, covers all cases */
                t = r;
                w = fn*uni_m_rem_pio2_pio2_3;
                r = t - w;
                w = fn*uni_m_rem_pio2_pio2_3t - ((t-r)-w);
                y[0] = r - w;
            }
        }
        y[1] = (r - y[0]) - w;
        return n;
    }
    /*
     * all other (large) arguments
     */
    if (ix >= 0x7ff00000) {  /* x is inf or NaN */
        y[0] = y[1] = x - x;
        return 0;
    }
    /* set z = uni_m_scalbn(|x|,-ilogb(x)+23) */
    u.f = x;
    u.i &= (uint64_t)-1>>12;
    u.i |= (uint64_t)(0x3ff + 23)<<52;
    z = u.f;
    for (i=0; i < 2; i++) {
        tx[i] = (double)(int32_t)z;
        z     = (z-tx[i])*0x1p24;
    }
    tx[i] = z;
    /* skip zero terms, first term is non-zero */
    while (tx[i] == 0.0)
        i--;
    n = uni_m_rem_pio2_large(tx,ty,(int)(ix>>20)-(0x3ff+23),i+1,1);
    if (sign) {
        y[0] = -ty[0];
        y[1] = -ty[1];
        return -n;
    }
    y[0] = ty[0];
    y[1] = ty[1];
    return n;
}
#undef uni_m_rem_pio2_EPS

/* origin: FreeBSD /usr/src/lib/msun/src/s_sin.c */
/*
 * ====================================================
 * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
 *
 * Developed at SunPro, a Sun Microsystems, Inc. business.
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
 * ====================================================
 */
/* uni_m_sin(x)
 * Return sine function of x.
 *
 * kernel function:
 *      uni_m_sin_reduced            ... sine function on [-pi/4,pi/4]
 *      uni_m_cos_reduced            ... cose function on [-pi/4,pi/4]
 *      uni_m_rem_pio2       ... argument reduction routine
 *
 * Method.
 *      Let S,C and T denote the uni_m_sin, uni_m_cos and uni_m_tan respectively on
 *      [-PI/4, +PI/4]. Reduce the argument x to y1+y2 = x-k*pi/2
 *      in [-pi/4 , +pi/4], and let n = k mod 4.
 *      We have
 *
 *          n        uni_m_sin(x)      uni_m_cos(x)        uni_m_tan(x)
 *     ----------------------------------------------------------
 *          0          S           C             T
 *          1          C          -S            -1/T
 *          2         -S          -C             T
 *          3         -C           S            -1/T
 *     ----------------------------------------------------------
 *
 * Special cases:
 *      Let trig be any of uni_m_sin, uni_m_cos, or uni_m_tan.
 *      trig(+-INF)  is NaN, with signals;
 *      trig(NaN)    is that NaN;
 *
 * Accuracy:
 *      TRIG(x) returns trig(x) nearly rounded
 */

UNI_MATH double uni_m_sin(double x)
{
    double y[2];
    uint32_t ix;
    unsigned n;

    /* High word of x. */
    UNI_M_GET_HIGH_WORD(ix, x);
    ix &= 0x7fffffff;

    /* |x| ~< pi/4 */
    if (ix <= 0x3fe921fb) {
        if (ix < 0x3e500000) {  /* |x| < 2**-26 */
            /* raise inexact if x != 0 and underflow if subnormal*/
            uni_m_force(ix < 0x00100000 ? x/0x1p120f : x+0x1p120f);
            return x;
        }
        return uni_m_sin_reduced(x, 0.0, 0);
    }

    /* uni_m_sin(Inf or NaN) is NaN */
    if (ix >= 0x7ff00000)
        return x - x;

    /* argument reduction needed */
    n = uni_m_rem_pio2(x, y);
    switch (n&3) {
    case 0: return  uni_m_sin_reduced(y[0], y[1], 1);
    case 1: return  uni_m_cos_reduced(y[0], y[1]);
    case 2: return -uni_m_sin_reduced(y[0], y[1], 1);
    default:
        return -uni_m_cos_reduced(y[0], y[1]);
    }
}

/* origin: FreeBSD /usr/src/lib/msun/src/s_cos.c */
/*
 * ====================================================
 * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
 *
 * Developed at SunPro, a Sun Microsystems, Inc. business.
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
 * ====================================================
 */
/* uni_m_cos(x)
 * Return cosine function of x.
 *
 * kernel function:
 *      uni_m_sin_reduced           ... sine function on [-pi/4,pi/4]
 *      uni_m_cos_reduced           ... cosine function on [-pi/4,pi/4]
 *      uni_m_rem_pio2      ... argument reduction routine
 *
 * Method.
 *      Let S,C and T denote the uni_m_sin, uni_m_cos and uni_m_tan respectively on
 *      [-PI/4, +PI/4]. Reduce the argument x to y1+y2 = x-k*pi/2
 *      in [-pi/4 , +pi/4], and let n = k mod 4.
 *      We have
 *
 *          n        uni_m_sin(x)      uni_m_cos(x)        uni_m_tan(x)
 *     ----------------------------------------------------------
 *          0          S           C             T
 *          1          C          -S            -1/T
 *          2         -S          -C             T
 *          3         -C           S            -1/T
 *     ----------------------------------------------------------
 *
 * Special cases:
 *      Let trig be any of uni_m_sin, uni_m_cos, or uni_m_tan.
 *      trig(+-INF)  is NaN, with signals;
 *      trig(NaN)    is that NaN;
 *
 * Accuracy:
 *      TRIG(x) returns trig(x) nearly rounded
 */

UNI_MATH double uni_m_cos(double x)
{
    double y[2];
    uint32_t ix;
    unsigned n;

    UNI_M_GET_HIGH_WORD(ix, x);
    ix &= 0x7fffffff;

    /* |x| ~< pi/4 */
    if (ix <= 0x3fe921fb) {
        if (ix < 0x3e46a09e) {  /* |x| < 2**-27 * sqrt(2) */
            /* raise inexact if x!=0 */
            uni_m_force(x + 0x1p120f);
            return 1.0;
        }
        return uni_m_cos_reduced(x, 0);
    }

    /* uni_m_cos(Inf or NaN) is NaN */
    if (ix >= 0x7ff00000)
        return x-x;

    /* argument reduction */
    n = uni_m_rem_pio2(x, y);
    switch (n&3) {
    case 0: return  uni_m_cos_reduced(y[0], y[1]);
    case 1: return -uni_m_sin_reduced(y[0], y[1], 1);
    case 2: return -uni_m_cos_reduced(y[0], y[1]);
    default:
        return  uni_m_sin_reduced(y[0], y[1], 1);
    }
}

/* origin: FreeBSD /usr/src/lib/msun/src/s_tan.c */
/*
 * ====================================================
 * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
 *
 * Developed at SunPro, a Sun Microsystems, Inc. business.
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
 * ====================================================
 */
/* uni_m_tan(x)
 * Return tangent function of x.
 *
 * kernel function:
 *      uni_m_tan_reduced           ... tangent function on [-pi/4,pi/4]
 *      uni_m_rem_pio2      ... argument reduction routine
 *
 * Method.
 *      Let S,C and T denote the uni_m_sin, uni_m_cos and uni_m_tan respectively on
 *      [-PI/4, +PI/4]. Reduce the argument x to y1+y2 = x-k*pi/2
 *      in [-pi/4 , +pi/4], and let n = k mod 4.
 *      We have
 *
 *          n        uni_m_sin(x)      uni_m_cos(x)        uni_m_tan(x)
 *     ----------------------------------------------------------
 *          0          S           C             T
 *          1          C          -S            -1/T
 *          2         -S          -C             T
 *          3         -C           S            -1/T
 *     ----------------------------------------------------------
 *
 * Special cases:
 *      Let trig be any of uni_m_sin, uni_m_cos, or uni_m_tan.
 *      trig(+-INF)  is NaN, with signals;
 *      trig(NaN)    is that NaN;
 *
 * Accuracy:
 *      TRIG(x) returns trig(x) nearly rounded
 */

UNI_MATH double uni_m_tan(double x)
{
    double y[2];
    uint32_t ix;
    unsigned n;

    UNI_M_GET_HIGH_WORD(ix, x);
    ix &= 0x7fffffff;

    /* |x| ~< pi/4 */
    if (ix <= 0x3fe921fb) {
        if (ix < 0x3e400000) { /* |x| < 2**-27 */
            /* raise inexact if x!=0 and underflow if subnormal */
            uni_m_force(ix < 0x00100000 ? x/0x1p120f : x+0x1p120f);
            return x;
        }
        return uni_m_tan_reduced(x, 0.0, 0);
    }

    /* uni_m_tan(Inf or NaN) is NaN */
    if (ix >= 0x7ff00000)
        return x - x;

    /* argument reduction */
    n = uni_m_rem_pio2(x, y);
    return uni_m_tan_reduced(y[0], y[1], n&1);
}

/* origin: FreeBSD /usr/src/lib/msun/src/s_atan.c */
/*
 * ====================================================
 * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
 *
 * Developed at SunPro, a Sun Microsystems, Inc. business.
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
 * ====================================================
 */
/* uni_m_atan(x)
 * Method
 *   1. Reduce x to positive by uni_m_atan(x) = -uni_m_atan(-x).
 *   2. According to the integer k=4t+0.25 chopped, t=x, the argument
 *      is further reduced to one of the following intervals and the
 *      arctangent of t is evaluated by the corresponding formula:
 *
 *      [0,7/16]      uni_m_atan(x) = t-t^3*(a1+t^2*(a2+...(a10+t^2*a11)...)
 *      [7/16,11/16]  uni_m_atan(x) = uni_m_atan(1/2) + uni_m_atan( (t-0.5)/(1+t/2) )
 *      [11/16.19/16] uni_m_atan(x) = uni_m_atan( 1 ) + uni_m_atan( (t-1)/(1+t) )
 *      [19/16,39/16] uni_m_atan(x) = uni_m_atan(3/2) + uni_m_atan( (t-1.5)/(1+1.5t) )
 *      [39/16,INF]   uni_m_atan(x) = uni_m_atan(INF) + uni_m_atan( -1/t )
 *
 * Constants:
 * The hexadecimal values are the intended ones for the following
 * constants. The decimal values may be used, provided that the
 * compiler will convert from decimal to binary accurately enough
 * to produce the hexadecimal values shown.
 */

static const double uni_m_atan_atanhi[] = {
  4.63647609000806093515e-01, /* uni_m_atan(0.5)hi 0x3FDDAC67, 0x0561BB4F */
  7.85398163397448278999e-01, /* uni_m_atan(1.0)hi 0x3FE921FB, 0x54442D18 */
  9.82793723247329054082e-01, /* uni_m_atan(1.5)hi 0x3FEF730B, 0xD281F69B */
  1.57079632679489655800e+00, /* uni_m_atan(inf)hi 0x3FF921FB, 0x54442D18 */
};

static const double uni_m_atan_atanlo[] = {
  2.26987774529616870924e-17, /* uni_m_atan(0.5)lo 0x3C7A2B7F, 0x222F65E2 */
  3.06161699786838301793e-17, /* uni_m_atan(1.0)lo 0x3C81A626, 0x33145C07 */
  1.39033110312309984516e-17, /* uni_m_atan(1.5)lo 0x3C700788, 0x7AF0CBBD */
  6.12323399573676603587e-17, /* uni_m_atan(inf)lo 0x3C91A626, 0x33145C07 */
};

static const double uni_m_atan_aT[] = {
  3.33333333333329318027e-01, /* 0x3FD55555, 0x5555550D */
 -1.99999999998764832476e-01, /* 0xBFC99999, 0x9998EBC4 */
  1.42857142725034663711e-01, /* 0x3FC24924, 0x920083FF */
 -1.11111104054623557880e-01, /* 0xBFBC71C6, 0xFE231671 */
  9.09088713343650656196e-02, /* 0x3FB745CD, 0xC54C206E */
 -7.69187620504482999495e-02, /* 0xBFB3B0F2, 0xAF749A6D */
  6.66107313738753120669e-02, /* 0x3FB10D66, 0xA0D03D51 */
 -5.83357013379057348645e-02, /* 0xBFADDE2D, 0x52DEFD9A */
  4.97687799461593236017e-02, /* 0x3FA97B4B, 0x24760DEB */
 -3.65315727442169155270e-02, /* 0xBFA2B444, 0x2C6A6C2F */
  1.62858201153657823623e-02, /* 0x3F90AD3A, 0xE322DA11 */
};

UNI_UNUSED static double uni_m_atan(double x)
{
    double w,s1,s2,z;
    uint32_t ix,sign;
    int id;

    UNI_M_GET_HIGH_WORD(ix, x);
    sign = ix >> 31;
    ix &= 0x7fffffff;
    if (ix >= 0x44100000) {   /* if |x| >= 2^66 */
        if (isnan(x))
            return x;
        z = uni_m_atan_atanhi[3] + 0x1p-120f;
        return sign ? -z : z;
    }
    if (ix < 0x3fdc0000) {    /* |x| < 0.4375 */
        if (ix < 0x3e400000) {  /* |x| < 2^-27 */
            if (ix < 0x00100000)
                /* raise underflow for subnormal x */
                uni_m_force((float)x);
            return x;
        }
        id = -1;
    } else {
        x = fabs(x);
        if (ix < 0x3ff30000) {  /* |x| < 1.1875 */
            if (ix < 0x3fe60000) {  /*  7/16 <= |x| < 11/16 */
                id = 0;
                x = (2.0*x-1.0)/(2.0+x);
            } else {                /* 11/16 <= |x| < 19/16 */
                id = 1;
                x = (x-1.0)/(x+1.0);
            }
        } else {
            if (ix < 0x40038000) {  /* |x| < 2.4375 */
                id = 2;
                x = (x-1.5)/(1.0+1.5*x);
            } else {                /* 2.4375 <= |x| < 2^66 */
                id = 3;
                x = -1.0/x;
            }
        }
    }
    /* end of argument reduction */
    z = x*x;
    w = z*z;
    /* break sum from i=0 to 10 uni_m_atan_aT[i]z**(i+1) into odd and even poly */
    s1 = z*(uni_m_atan_aT[0]+w*(uni_m_atan_aT[2]+w*(uni_m_atan_aT[4]+w*(uni_m_atan_aT[6]+w*(uni_m_atan_aT[8]+w*uni_m_atan_aT[10])))));
    s2 = w*(uni_m_atan_aT[1]+w*(uni_m_atan_aT[3]+w*(uni_m_atan_aT[5]+w*(uni_m_atan_aT[7]+w*uni_m_atan_aT[9]))));
    if (id < 0)
        return x - x*(s1+s2);
    z = uni_m_atan_atanhi[id] - (x*(s1+s2) - uni_m_atan_atanlo[id] - x);
    return sign ? -z : z;
}

/* origin: FreeBSD /usr/src/lib/msun/src/e_atan2.c */
/*
 * ====================================================
 * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
 *
 * Developed at SunSoft, a Sun Microsystems, Inc. business.
 * Permission to use, copy, modify, and distribute this
 * software is freely granted, provided that this notice
 * is preserved.
 * ====================================================
 *
 */
/* uni_m_atan2(y,x)
 * Method :
 *      1. Reduce y to positive by uni_m_atan2(y,x)=-uni_m_atan2(-y,x).
 *      2. Reduce x to positive by (if x and y are unexceptional):
 *              ARG (x+iy) = arctan(y/x)           ... if x > 0,
 *              ARG (x+iy) = uni_m_atan2_pi - arctan[y/(-x)]   ... if x < 0,
 *
 * Special cases:
 *
 *      ATAN2((anything), NaN ) is NaN;
 *      ATAN2(NAN , (anything) ) is NaN;
 *      ATAN2(+-0, +(anything but NaN)) is +-0  ;
 *      ATAN2(+-0, -(anything but NaN)) is +-uni_m_atan2_pi ;
 *      ATAN2(+-(anything but 0 and NaN), 0) is +-uni_m_atan2_pi/2;
 *      ATAN2(+-(anything but INF and NaN), +INF) is +-0 ;
 *      ATAN2(+-(anything but INF and NaN), -INF) is +-uni_m_atan2_pi;
 *      ATAN2(+-INF,+INF ) is +-uni_m_atan2_pi/4 ;
 *      ATAN2(+-INF,-INF ) is +-3pi/4;
 *      ATAN2(+-INF, (anything but,0,NaN, and INF)) is +-uni_m_atan2_pi/2;
 *
 * Constants:
 * The hexadecimal values are the intended ones for the following
 * constants. The decimal values may be used, provided that the
 * compiler will convert from decimal to binary accurately enough
 * to produce the hexadecimal values shown.
 */

static const double
uni_m_atan2_pi     = 3.1415926535897931160E+00, /* 0x400921FB, 0x54442D18 */
uni_m_atan2_pi_lo  = 1.2246467991473531772E-16; /* 0x3CA1A626, 0x33145C07 */

UNI_MATH double uni_m_atan2(double y, double x)
{
    double z;
    uint32_t m,lx,ly,ix,iy;

    if (isnan(x) || isnan(y))
        return x+y;
    UNI_M_EXTRACT_WORDS(ix, lx, x);
    UNI_M_EXTRACT_WORDS(iy, ly, y);
    if ((ix-0x3ff00000 | lx) == 0)  /* x = 1.0 */
        return uni_m_atan(y);
    m = ((iy>>31)&1) | ((ix>>30)&2);  /* 2*sign(x)+sign(y) */
    ix = ix & 0x7fffffff;
    iy = iy & 0x7fffffff;

    /* when y = 0 */
    if ((iy|ly) == 0) {
        switch(m) {
        case 0:
        case 1: return y;   /* uni_m_atan(+-0,+anything)=+-0 */
        case 2: return  uni_m_atan2_pi; /* uni_m_atan(+0,-anything) = uni_m_atan2_pi */
        case 3: return -uni_m_atan2_pi; /* uni_m_atan(-0,-anything) =-uni_m_atan2_pi */
        }
    }
    /* when x = 0 */
    if ((ix|lx) == 0)
        return m&1 ? -uni_m_atan2_pi/2 : uni_m_atan2_pi/2;
    /* when x is INF */
    if (ix == 0x7ff00000) {
        if (iy == 0x7ff00000) {
            switch(m) {
            case 0: return  uni_m_atan2_pi/4;   /* uni_m_atan(+INF,+INF) */
            case 1: return -uni_m_atan2_pi/4;   /* uni_m_atan(-INF,+INF) */
            case 2: return  3*uni_m_atan2_pi/4; /* uni_m_atan(+INF,-INF) */
            case 3: return -3*uni_m_atan2_pi/4; /* uni_m_atan(-INF,-INF) */
            }
        } else {
            switch(m) {
            case 0: return  0.0; /* uni_m_atan(+...,+INF) */
            case 1: return -0.0; /* uni_m_atan(-...,+INF) */
            case 2: return  uni_m_atan2_pi;  /* uni_m_atan(+...,-INF) */
            case 3: return -uni_m_atan2_pi;  /* uni_m_atan(-...,-INF) */
            }
        }
    }
    /* |y/x| > 0x1p64 */
    if (ix+(64<<20) < iy || iy == 0x7ff00000)
        return m&1 ? -uni_m_atan2_pi/2 : uni_m_atan2_pi/2;

    /* z = uni_m_atan(|y/x|) without spurious underflow */
    if ((m&2) && iy+(64<<20) < ix)  /* |y/x| < 0x1p-64, x<0 */
        z = 0;
    else
        z = uni_m_atan(fabs(y/x));
    switch (m) {
    case 0: return z;              /* uni_m_atan(+,+) */
    case 1: return -z;             /* uni_m_atan(-,+) */
    case 2: return uni_m_atan2_pi - (z-uni_m_atan2_pi_lo); /* uni_m_atan(+,-) */
    default: /* case 3 */
        return (z-uni_m_atan2_pi_lo) - uni_m_atan2_pi; /* uni_m_atan(-,-) */
    }
}

/*
 * Double-precision e^x function.
 *
 * Copyright (c) 2018, Arm Limited.
 * SPDX-License-Identifier: MIT
 */

#define uni_m_exp_N (1 << UNI_M_EXP_TABLE_BITS)
#define uni_m_exp_InvLn2N uni_m_exp_data.invln2N
#define uni_m_exp_NegLn2hiN uni_m_exp_data.negln2hiN
#define uni_m_exp_NegLn2loN uni_m_exp_data.negln2loN
#define uni_m_exp_Shift uni_m_exp_data.shift
#define uni_m_exp_T uni_m_exp_data.tab
#define uni_m_exp_C2 uni_m_exp_data.poly[5 - UNI_M_EXP_POLY_ORDER]
#define uni_m_exp_C3 uni_m_exp_data.poly[6 - UNI_M_EXP_POLY_ORDER]
#define uni_m_exp_C4 uni_m_exp_data.poly[7 - UNI_M_EXP_POLY_ORDER]
#define uni_m_exp_C5 uni_m_exp_data.poly[8 - UNI_M_EXP_POLY_ORDER]

/* Handle cases that may overflow or underflow when computing the result that
   is scale*(1+TMP) without intermediate rounding.  The bit representation of
   scale is in SBITS, however it has a computed exponent that may have
   overflown into the sign bit so that needs to be adjusted before using it as
   a double.  (int32_t)KI is the k used in the argument reduction and exponent
   adjustment of scale, positive k here means the result may overflow and
   negative k means the result may underflow.  */
static inline double uni_m_exp_specialcase(double tmp, uint64_t sbits, uint64_t ki)
{
    double scale, y;

    if ((ki & 0x80000000) == 0) {
        /* k > 0, the exponent of scale might have overflowed by <= 460.  */
        sbits -= 1009ull << 52;
        scale = uni_m_double(sbits);
        y = 0x1p1009 * (scale + scale * tmp);
        return (y);
    }
    /* k < 0, need special care in the subnormal range.  */
    sbits += 1022ull << 52;
    scale = uni_m_double(sbits);
    y = scale + scale * tmp;
    if (y < 1.0) {
        /* Round y to the right precision before scaling it into the subnormal
         range to avoid double rounding that can cause 0.5+E/2 ulp error where
         E is the worst-case ulp error outside the subnormal range.  So this
         is only useful if the goal is better than 1 ulp worst-case error.  */
        double hi, lo;
        lo = scale - y + scale * tmp;
        hi = 1.0 + y;
        lo = 1.0 - hi + y + lo;
        y = (hi + lo) - 1.0;
        /* Avoid -0.0 with downward rounding.  */
        if (1 && y == 0.0)
            y = 0.0;
        /* The underflow exception needs to be signaled explicitly.  */
        uni_m_force(uni_m_barrier(0x1p-1022) * 0x1p-1022);
    }
    y = 0x1p-1022 * y;
    return (y);
}

/* Top 12 bits of a double (sign and exponent bits).  */
static inline uint32_t uni_m_exp_top12(double x)
{
    return uni_m_bits(x) >> 52;
}

UNI_MATH double uni_m_exp(double x)
{
    uint32_t abstop;
    uint64_t ki, idx, top, sbits;
    double kd, z, r, r2, scale, tail, tmp;

    abstop = uni_m_exp_top12(x) & 0x7ff;
    if (!!(abstop - uni_m_exp_top12(0x1p-54) >= uni_m_exp_top12(512.0) - uni_m_exp_top12(0x1p-54))) {
        if (abstop - uni_m_exp_top12(0x1p-54) >= 0x80000000)
            /* Avoid spurious underflow for tiny x.  */
            /* Note: 0 is common input.  */
            return 1 ? 1.0 + x : 1.0;
        if (abstop >= uni_m_exp_top12(1024.0)) {
            if (uni_m_bits(x) == uni_m_bits(-INFINITY))
                return 0.0;
            if (abstop >= uni_m_exp_top12(INFINITY))
                return 1.0 + x;
            if (uni_m_bits(x) >> 63)
                return uni_m_math_uflow(0);
            else
                return uni_m_math_oflow(0);
        }
        /* Large x is special cased below.  */
        abstop = 0;
    }

    /* uni_m_exp(x) = 2^(k/uni_m_exp_N) * uni_m_exp(r), with uni_m_exp(r) in [2^(-1/2N),2^(1/2N)].  */
    /* x = ln2/uni_m_exp_N*k + r, with int k and r in [-ln2/2N, ln2/2N].  */
    z = uni_m_exp_InvLn2N * x;
    /* z - kd is in [-1, 1] in non-nearest rounding modes.  */
    kd = (z + uni_m_exp_Shift);
    ki = uni_m_bits(kd);
    kd -= uni_m_exp_Shift;
    r = x + kd * uni_m_exp_NegLn2hiN + kd * uni_m_exp_NegLn2loN;
    /* 2^(k/uni_m_exp_N) ~= scale * (1 + tail).  */
    idx = 2 * (ki % uni_m_exp_N);
    top = ki << (52 - UNI_M_EXP_TABLE_BITS);
    tail = uni_m_double(uni_m_exp_T[idx]);
    /* This is only a valid scale when -1023*uni_m_exp_N < k < 1024*uni_m_exp_N.  */
    sbits = uni_m_exp_T[idx + 1] + top;
    /* uni_m_exp(x) = 2^(k/uni_m_exp_N) * uni_m_exp(r) ~= scale + scale * (tail + uni_m_exp(r) - 1).  */
    /* Evaluation is optimized assuming superscalar pipelined execution.  */
    r2 = r * r;
    /* Without fma the worst case error is 0.25/uni_m_exp_N ulp larger.  */
    /* Worst case error is less than 0.5+1.11/uni_m_exp_N+(abs poly error * 2^53) ulp.  */
    tmp = tail + r + r2 * (uni_m_exp_C2 + r * uni_m_exp_C3) + r2 * r2 * (uni_m_exp_C4 + r * uni_m_exp_C5);
    if (!!(abstop == 0))
        return uni_m_exp_specialcase(tmp, sbits, ki);
    scale = uni_m_double(sbits);
    /* Note: tmp == 0 or |tmp| > 2^-200 and scale > 2^-739, so there
       is no spurious underflow here even without fma.  */
    return (scale + scale * tmp);
}
#undef uni_m_exp_N
#undef uni_m_exp_InvLn2N
#undef uni_m_exp_NegLn2hiN
#undef uni_m_exp_NegLn2loN
#undef uni_m_exp_Shift
#undef uni_m_exp_T
#undef uni_m_exp_C2
#undef uni_m_exp_C3
#undef uni_m_exp_C4
#undef uni_m_exp_C5

/*
 * Double-precision uni_m_log(x) function.
 *
 * Copyright (c) 2018, Arm Limited.
 * SPDX-License-Identifier: MIT
 */

#define uni_m_log_T uni_m_log_data.tab
#define uni_m_log_T2 uni_m_log_data.tab2
#define uni_m_log_B uni_m_log_data.poly1
#define uni_m_log_A uni_m_log_data.poly
#define uni_m_log_Ln2hi uni_m_log_data.ln2hi
#define uni_m_log_Ln2lo uni_m_log_data.ln2lo
#define uni_m_log_N (1 << UNI_M_LOG_TABLE_BITS)
#define uni_m_log_OFF 0x3fe6000000000000

/* Top 16 bits of a double.  */
static inline uint32_t uni_m_log_top16(double x)
{
    return uni_m_bits(x) >> 48;
}

UNI_MATH double uni_m_log(double x)
{
    double w, z, r, r2, r3, y, invc, logc, kd, hi, lo;
    uint64_t ix, iz, tmp;
    uint32_t top;
    int k, i;

    ix = uni_m_bits(x);
    top = uni_m_log_top16(x);
#define uni_m_log_LO uni_m_bits(1.0 - 0x1p-4)
#define uni_m_log_HI uni_m_bits(1.0 + 0x1.09p-4)
    if (!!(ix - uni_m_log_LO < uni_m_log_HI - uni_m_log_LO)) {
        /* Handle close to 1.0 inputs separately.  */
        /* Fix sign of zero with downward rounding when x==1.  */
        if (1 && !!(ix == uni_m_bits(1.0)))
            return 0;
        r = x - 1.0;
        r2 = r * r;
        r3 = r * r2;
        y = r3 *
            (uni_m_log_B[1] + r * uni_m_log_B[2] + r2 * uni_m_log_B[3] +
             r3 * (uni_m_log_B[4] + r * uni_m_log_B[5] + r2 * uni_m_log_B[6] +
               r3 * (uni_m_log_B[7] + r * uni_m_log_B[8] + r2 * uni_m_log_B[9] + r3 * uni_m_log_B[10])));
        /* Worst-case error is around 0.507 ULP.  */
        w = r * 0x1p27;
        double rhi = r + w - w;
        double rlo = r - rhi;
        w = rhi * rhi * uni_m_log_B[0]; /* uni_m_log_B[0] == -0.5.  */
        hi = r + w;
        lo = r - hi + w;
        lo += uni_m_log_B[0] * rlo * (rhi + r);
        y += lo;
        y += hi;
        return (y);
    }
    if (!!(top - 0x0010 >= 0x7ff0 - 0x0010)) {
        /* x < 0x1p-1022 or inf or nan.  */
        if (ix * 2 == 0)
            return uni_m_math_divzero(1);
        if (ix == uni_m_bits(INFINITY)) /* uni_m_log(inf) == inf.  */
            return x;
        if ((top & 0x8000) || (top & 0x7ff0) == 0x7ff0)
            return uni_m_math_invalid(x);
        /* x is subnormal, normalize it.  */
        ix = uni_m_bits(x * 0x1p52);
        ix -= 52ULL << 52;
    }

    /* x = 2^k z; where z is in range [uni_m_log_OFF,2*uni_m_log_OFF) and exact.
       The range is split into uni_m_log_N subintervals.
       The ith subinterval contains z and c is near its center.  */
    tmp = ix - uni_m_log_OFF;
    i = (tmp >> (52 - UNI_M_LOG_TABLE_BITS)) % uni_m_log_N;
    k = (int64_t)tmp >> 52; /* arithmetic shift */
    iz = ix - (tmp & 0xfffULL << 52);
    invc = uni_m_log_T[i].invc;
    logc = uni_m_log_T[i].logc;
    z = uni_m_double(iz);

    /* uni_m_log(x) = log1p(z/c-1) + uni_m_log(c) + k*Ln2.  */
    /* r ~= z/c - 1, |r| < 1/(2*uni_m_log_N).  */
    /* rounding error: 0x1p-55/uni_m_log_N + 0x1p-66.  */
    r = (z - uni_m_log_T2[i].chi - uni_m_log_T2[i].clo) * invc;
    kd = (double)k;

    /* hi + lo = r + uni_m_log(c) + k*Ln2.  */
    w = kd * uni_m_log_Ln2hi + logc;
    hi = w + r;
    lo = w - hi + r + kd * uni_m_log_Ln2lo;

    /* uni_m_log(x) = lo + (log1p(r) - r) + hi.  */
    r2 = r * r; /* rounding error: 0x1p-54/uni_m_log_N^2.  */
    /* Worst case error if |y| > 0x1p-5:
       0.5 + 4.13/uni_m_log_N + abs-poly-error*2^57 ULP (+ 0.002 ULP without fma)
       Worst case error if |y| > 0x1p-4:
       0.5 + 2.06/uni_m_log_N + abs-poly-error*2^56 ULP (+ 0.001 ULP without fma).  */
    y = lo + r2 * uni_m_log_A[0] +
        r * r2 * (uni_m_log_A[1] + r * uni_m_log_A[2] + r2 * (uni_m_log_A[3] + r * uni_m_log_A[4])) + hi;
    return (y);
}
#undef uni_m_log_T
#undef uni_m_log_T2
#undef uni_m_log_B
#undef uni_m_log_A
#undef uni_m_log_Ln2hi
#undef uni_m_log_Ln2lo
#undef uni_m_log_N
#undef uni_m_log_OFF
#undef uni_m_log_LO
#undef uni_m_log_HI

/*
 * Double-precision x^y function.
 *
 * Copyright (c) 2018, Arm Limited.
 * SPDX-License-Identifier: MIT
 */

/*
Worst-case error: 0.54 ULP (~= ulperr_exp + 1024*Ln2*relerr_log*2^53)
relerr_log: 1.3 * 2^-68 (Relative error of uni_m_log, 1.5 * 2^-68 without fma)
ulperr_exp: 0.509 ULP (ULP error of uni_m_exp, 0.511 ULP without fma)
*/

#define uni_m_pow_T uni_m_pow_log_data.tab
#define uni_m_pow_A uni_m_pow_log_data.poly
#define uni_m_pow_Ln2hi uni_m_pow_log_data.ln2hi
#define uni_m_pow_Ln2lo uni_m_pow_log_data.ln2lo
#define uni_m_pow_N (1 << UNI_M_POW_LOG_TABLE_BITS)
#define uni_m_pow_OFF 0x3fe6955500000000

/* Top 12 bits of a double (sign and exponent bits).  */
static inline uint32_t uni_m_pow_top12(double x)
{
    return uni_m_bits(x) >> 52;
}

/* Compute y+TAIL = uni_m_log(x) where the rounded result is y and TAIL has about
   additional 15 bits precision.  IX is the bit representation of x, but
   normalized in the subnormal range using the sign bit for the exponent.  */
static inline double uni_m_pow_log_inline(uint64_t ix, double *tail)
{
    /* double for better performance on targets with FLT_EVAL_METHOD==2.  */
    double z, r, y, invc, logc, logctail, kd, hi, t1, t2, lo, lo1, lo2, p;
    uint64_t iz, tmp;
    int k, i;

    /* x = 2^k z; where z is in range [uni_m_pow_OFF,2*uni_m_pow_OFF) and exact.
       The range is split into uni_m_pow_N subintervals.
       The ith subinterval contains z and c is near its center.  */
    tmp = ix - uni_m_pow_OFF;
    i = (tmp >> (52 - UNI_M_POW_LOG_TABLE_BITS)) % uni_m_pow_N;
    k = (int64_t)tmp >> 52; /* arithmetic shift */
    iz = ix - (tmp & 0xfffULL << 52);
    z = uni_m_double(iz);
    kd = (double)k;

    /* uni_m_log(x) = k*Ln2 + uni_m_log(c) + log1p(z/c-1).  */
    invc = uni_m_pow_T[i].invc;
    logc = uni_m_pow_T[i].logc;
    logctail = uni_m_pow_T[i].logctail;

    /* Note: 1/c is j/uni_m_pow_N or j/uni_m_pow_N/2 where j is an integer in [uni_m_pow_N,2N) and
     |z/c - 1| < 1/uni_m_pow_N, so r = z/c - 1 is exactly representible.  */
    /* Split z such that rhi, rlo and rhi*rhi are exact and |rlo| <= |r|.  */
    double zhi = uni_m_double((iz + (1ULL << 31)) & (-1ULL << 32));
    double zlo = z - zhi;
    double rhi = zhi * invc - 1.0;
    double rlo = zlo * invc;
    r = rhi + rlo;

    /* k*Ln2 + uni_m_log(c) + r.  */
    t1 = kd * uni_m_pow_Ln2hi + logc;
    t2 = t1 + r;
    lo1 = kd * uni_m_pow_Ln2lo + logctail;
    lo2 = t1 - t2 + r;

    /* Evaluation is optimized assuming superscalar pipelined execution.  */
    double ar, ar2, ar3, lo3, lo4;
    ar = uni_m_pow_A[0] * r; /* uni_m_pow_A[0] = -0.5.  */
    ar2 = r * ar;
    ar3 = r * ar2;
    /* k*Ln2 + uni_m_log(c) + r + uni_m_pow_A[0]*r*r.  */
    double arhi = uni_m_pow_A[0] * rhi;
    double arhi2 = rhi * arhi;
    hi = t2 + arhi2;
    lo3 = rlo * (ar + arhi);
    lo4 = t2 - hi + arhi2;
    /* p = log1p(r) - r - uni_m_pow_A[0]*r*r.  */
    p = (ar3 * (uni_m_pow_A[1] + r * uni_m_pow_A[2] +
            ar2 * (uni_m_pow_A[3] + r * uni_m_pow_A[4] + ar2 * (uni_m_pow_A[5] + r * uni_m_pow_A[6]))));
    lo = lo1 + lo2 + lo3 + lo4 + p;
    y = hi + lo;
    *tail = hi - y + lo;
    return y;
}

#undef uni_m_pow_N
#undef uni_m_pow_T
#define uni_m_pow_N (1 << UNI_M_EXP_TABLE_BITS)
#define uni_m_pow_InvLn2N uni_m_exp_data.invln2N
#define uni_m_pow_NegLn2hiN uni_m_exp_data.negln2hiN
#define uni_m_pow_NegLn2loN uni_m_exp_data.negln2loN
#define uni_m_pow_Shift uni_m_exp_data.shift
#define uni_m_pow_T uni_m_exp_data.tab
#define uni_m_pow_C2 uni_m_exp_data.poly[5 - UNI_M_EXP_POLY_ORDER]
#define uni_m_pow_C3 uni_m_exp_data.poly[6 - UNI_M_EXP_POLY_ORDER]
#define uni_m_pow_C4 uni_m_exp_data.poly[7 - UNI_M_EXP_POLY_ORDER]
#define uni_m_pow_C5 uni_m_exp_data.poly[8 - UNI_M_EXP_POLY_ORDER]
#define uni_m_pow_C6 uni_m_exp_data.poly[9 - UNI_M_EXP_POLY_ORDER]

/* Handle cases that may overflow or underflow when computing the result that
   is scale*(1+TMP) without intermediate rounding.  The bit representation of
   scale is in SBITS, however it has a computed exponent that may have
   overflown into the sign bit so that needs to be adjusted before using it as
   a double.  (int32_t)KI is the k used in the argument reduction and exponent
   adjustment of scale, positive k here means the result may overflow and
   negative k means the result may underflow.  */
static inline double uni_m_pow_specialcase(double tmp, uint64_t sbits, uint64_t ki)
{
    double scale, y;

    if ((ki & 0x80000000) == 0) {
        /* k > 0, the exponent of scale might have overflowed by <= 460.  */
        sbits -= 1009ull << 52;
        scale = uni_m_double(sbits);
        y = 0x1p1009 * (scale + scale * tmp);
        return (y);
    }
    /* k < 0, need special care in the subnormal range.  */
    sbits += 1022ull << 52;
    /* Note: sbits is signed scale.  */
    scale = uni_m_double(sbits);
    y = scale + scale * tmp;
    if (fabs(y) < 1.0) {
        /* Round y to the right precision before scaling it into the subnormal
           range to avoid double rounding that can cause 0.5+E/2 ulp error where
           E is the worst-case ulp error outside the subnormal range.  So this
           is only useful if the goal is better than 1 ulp worst-case error.  */
        double hi, lo, one = 1.0;
        if (y < 0.0)
            one = -1.0;
        lo = scale - y + scale * tmp;
        hi = one + y;
        lo = one - hi + y + lo;
        y = (hi + lo) - one;
        /* Fix the sign of 0.  */
        if (y == 0.0)
            y = uni_m_double(sbits & 0x8000000000000000);
        /* The underflow exception needs to be signaled explicitly.  */
        uni_m_force(uni_m_barrier(0x1p-1022) * 0x1p-1022);
    }
    y = 0x1p-1022 * y;
    return (y);
}

#define uni_m_pow_SIGN_BIAS (0x800 << UNI_M_EXP_TABLE_BITS)

/* Computes sign*uni_m_exp(x+xtail) where |xtail| < 2^-8/uni_m_pow_N and |xtail| <= |x|.
   The sign_bias argument is uni_m_pow_SIGN_BIAS or 0 and sets the sign to -1 or 1.  */
static inline double uni_m_pow_exp_inline(double x, double xtail, uint32_t sign_bias)
{
    uint32_t abstop;
    uint64_t ki, idx, top, sbits;
    /* double for better performance on targets with FLT_EVAL_METHOD==2.  */
    double kd, z, r, r2, scale, tail, tmp;

    abstop = uni_m_pow_top12(x) & 0x7ff;
    if (!!(abstop - uni_m_pow_top12(0x1p-54) >=
              uni_m_pow_top12(512.0) - uni_m_pow_top12(0x1p-54))) {
        if (abstop - uni_m_pow_top12(0x1p-54) >= 0x80000000) {
            /* Avoid spurious underflow for tiny x.  */
            /* Note: 0 is common input.  */
            double one = 1 ? 1.0 + x : 1.0;
            return sign_bias ? -one : one;
        }
        if (abstop >= uni_m_pow_top12(1024.0)) {
            /* Note: inf and nan are already handled.  */
            if (uni_m_bits(x) >> 63)
                return uni_m_math_uflow(sign_bias);
            else
                return uni_m_math_oflow(sign_bias);
        }
        /* Large x is special cased below.  */
        abstop = 0;
    }

    /* uni_m_exp(x) = 2^(k/uni_m_pow_N) * uni_m_exp(r), with uni_m_exp(r) in [2^(-1/2N),2^(1/2N)].  */
    /* x = ln2/uni_m_pow_N*k + r, with int k and r in [-ln2/2N, ln2/2N].  */
    z = uni_m_pow_InvLn2N * x;
    /* z - kd is in [-1, 1] in non-nearest rounding modes.  */
    kd = (z + uni_m_pow_Shift);
    ki = uni_m_bits(kd);
    kd -= uni_m_pow_Shift;
    r = x + kd * uni_m_pow_NegLn2hiN + kd * uni_m_pow_NegLn2loN;
    /* The code assumes 2^-200 < |xtail| < 2^-8/uni_m_pow_N.  */
    r += xtail;
    /* 2^(k/uni_m_pow_N) ~= scale * (1 + tail).  */
    idx = 2 * (ki % uni_m_pow_N);
    top = (ki + sign_bias) << (52 - UNI_M_EXP_TABLE_BITS);
    tail = uni_m_double(uni_m_pow_T[idx]);
    /* This is only a valid scale when -1023*uni_m_pow_N < k < 1024*uni_m_pow_N.  */
    sbits = uni_m_pow_T[idx + 1] + top;
    /* uni_m_exp(x) = 2^(k/uni_m_pow_N) * uni_m_exp(r) ~= scale + scale * (tail + uni_m_exp(r) - 1).  */
    /* Evaluation is optimized assuming superscalar pipelined execution.  */
    r2 = r * r;
    /* Without fma the worst case error is 0.25/uni_m_pow_N ulp larger.  */
    /* Worst case error is less than 0.5+1.11/uni_m_pow_N+(abs poly error * 2^53) ulp.  */
    tmp = tail + r + r2 * (uni_m_pow_C2 + r * uni_m_pow_C3) + r2 * r2 * (uni_m_pow_C4 + r * uni_m_pow_C5);
    if (!!(abstop == 0))
        return uni_m_pow_specialcase(tmp, sbits, ki);
    scale = uni_m_double(sbits);
    /* Note: tmp == 0 or |tmp| > 2^-200 and scale > 2^-739, so there
       is no spurious underflow here even without fma.  */
    return (scale + scale * tmp);
}

/* Returns 0 if not int, 1 if odd int, 2 if even int.  The argument is
   the bit representation of a non-zero finite floating-point value.  */
static inline int uni_m_pow_checkint(uint64_t iy)
{
    int e = iy >> 52 & 0x7ff;
    if (e < 0x3ff)
        return 0;
    if (e > 0x3ff + 52)
        return 2;
    if (iy & ((1ULL << (0x3ff + 52 - e)) - 1))
        return 0;
    if (iy & (1ULL << (0x3ff + 52 - e)))
        return 1;
    return 2;
}

/* Returns 1 if input is the bit representation of 0, infinity or nan.  */
static inline int uni_m_pow_zeroinfnan(uint64_t i)
{
    return 2 * i - 1 >= 2 * uni_m_bits(INFINITY) - 1;
}

UNI_MATH double uni_m_pow(double x, double y)
{
    uint32_t sign_bias = 0;
    uint64_t ix, iy;
    uint32_t topx, topy;

    ix = uni_m_bits(x);
    iy = uni_m_bits(y);
    topx = uni_m_pow_top12(x);
    topy = uni_m_pow_top12(y);
    if (!!(topx - 0x001 >= 0x7ff - 0x001 ||
              (topy & 0x7ff) - 0x3be >= 0x43e - 0x3be)) {
        /* Note: if |y| > 1075 * ln2 * 2^53 ~= 0x1.749p62 then uni_m_pow(x,y) = inf/0
           and if |y| < 2^-54 / 1075 ~= 0x1.e7b6p-65 then uni_m_pow(x,y) = +-1.  */
        /* Special cases: (x < 0x1p-126 or inf or nan) or
           (|y| < 0x1p-65 or |y| >= 0x1p63 or nan).  */
        if (!!(uni_m_pow_zeroinfnan(iy))) {
            if (2 * iy == 0)
                return 0 && (x) ? x + y : 1.0;
            if (ix == uni_m_bits(1.0))
                return 0 && (y) ? x + y : 1.0;
            if (2 * ix > 2 * uni_m_bits(INFINITY) ||
                2 * iy > 2 * uni_m_bits(INFINITY))
                return x + y;
            if (2 * ix == 2 * uni_m_bits(1.0))
                return 1.0;
            if ((2 * ix < 2 * uni_m_bits(1.0)) == !(iy >> 63))
                return 0.0; /* |x|<1 && y==inf or |x|>1 && y==-inf.  */
            return y * y;
        }
        if (!!(uni_m_pow_zeroinfnan(ix))) {
            double x2 = x * x;
            if (ix >> 63 && uni_m_pow_checkint(iy) == 1)
                x2 = -x2;
            /* Without the barrier some versions of clang hoist the 1/x2 and
               thus division by zero exception can be signaled spuriously.  */
            return iy >> 63 ? uni_m_barrier(1 / x2) : x2;
        }
        /* Here x and y are non-zero finite.  */
        if (ix >> 63) {
            /* Finite x < 0.  */
            int yint = uni_m_pow_checkint(iy);
            if (yint == 0)
                return uni_m_math_invalid(x);
            if (yint == 1)
                sign_bias = uni_m_pow_SIGN_BIAS;
            ix &= 0x7fffffffffffffff;
            topx &= 0x7ff;
        }
        if ((topy & 0x7ff) - 0x3be >= 0x43e - 0x3be) {
            /* Note: sign_bias == 0 here because y is not odd.  */
            if (ix == uni_m_bits(1.0))
                return 1.0;
            if ((topy & 0x7ff) < 0x3be) {
                /* |y| < 2^-65, x^y ~= 1 + y*uni_m_log(x).  */
                if (1)
                    return ix > uni_m_bits(1.0) ? 1.0 + y :
                                    1.0 - y;
                else
                    return 1.0;
            }
            return (ix > uni_m_bits(1.0)) == (topy < 0x800) ?
                       uni_m_math_oflow(0) :
                       uni_m_math_uflow(0);
        }
        if (topx == 0) {
            /* Normalize subnormal x so exponent becomes negative.  */
            ix = uni_m_bits(x * 0x1p52);
            ix &= 0x7fffffffffffffff;
            ix -= 52ULL << 52;
        }
    }

    double lo;
    double hi = uni_m_pow_log_inline(ix, &lo);
    double ehi, elo;
    double yhi = uni_m_double(iy & -1ULL << 27);
    double ylo = y - yhi;
    double lhi = uni_m_double(uni_m_bits(hi) & -1ULL << 27);
    double llo = hi - lhi + lo;
    ehi = yhi * lhi;
    elo = ylo * lhi + y * llo; /* |elo| < |ehi| * 2^-25.  */
    return uni_m_pow_exp_inline(ehi, elo, sign_bias);
}
#undef uni_m_pow_T
#undef uni_m_pow_A
#undef uni_m_pow_Ln2hi
#undef uni_m_pow_Ln2lo
#undef uni_m_pow_N
#undef uni_m_pow_OFF
#undef uni_m_pow_InvLn2N
#undef uni_m_pow_NegLn2hiN
#undef uni_m_pow_NegLn2loN
#undef uni_m_pow_Shift
#undef uni_m_pow_C2
#undef uni_m_pow_C3
#undef uni_m_pow_C4
#undef uni_m_pow_C5
#undef uni_m_pow_C6
#undef uni_m_pow_SIGN_BIAS
