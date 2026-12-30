#include "um_features.h"
#include "libm.h"

float um__math_uflowf(uint32_t sign)
{
	return um__math_xflowf(sign, 0x1p-95f);
}
