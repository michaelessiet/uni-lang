/* A block parameter, as Apple's headers declare beside the function-pointer form (`qsort_b`
 * beside `qsort`). Where the compiler has no blocks the header does without it. */
#ifdef __BLOCKS__
void each_b(int n, void (^_Nonnull body)(int));
#endif

void each(int n, void (*body)(int));
