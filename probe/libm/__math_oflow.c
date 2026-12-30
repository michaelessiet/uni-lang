#include "um_features.h"
#include "libm.h"

double um__math_oflow(uint32_t sign)
{
	return um__math_xflow(sign, 0x1p769);
}
