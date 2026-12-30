#include "um_features.h"
#include "libm.h"

float um__math_invalidf(float x)
{
	return (x - x) / (x - x);
}
