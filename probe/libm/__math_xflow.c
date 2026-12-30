#include "um_features.h"
#include "libm.h"

double um__math_xflow(uint32_t sign, double y)
{
	return eval_as_double(fp_barrier(sign ? -y : y) * y);
}
