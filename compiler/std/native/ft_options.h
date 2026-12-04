/* FreeType's options for `std font` (FT_CONFIG_OPTIONS_H): its defaults, less what needs a
   library or module that is not built (zlib for WOFF, OT-SVG, Mac resource forks) and the
   TrueType hinting interpreter, since glyphs are rendered unhinted at subpixel positions. */
#include <freetype/config/ftoption.h>
#undef FT_CONFIG_OPTION_USE_ZLIB
#undef FT_CONFIG_OPTION_SVG
#undef FT_CONFIG_OPTION_MAC_FONTS
#undef TT_CONFIG_OPTION_BYTECODE_INTERPRETER
