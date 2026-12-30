#include "um_features.h"
#include "libm.h"

double um__math_invalid(double x)
{
	return (x - x) / (x - x);
}
