#include "um_features.h"
#include "libm.h"

double um__math_divzero(uint32_t sign)
{
	return fp_barrier(sign ? -1.0 : 1.0) / 0.0;
}
