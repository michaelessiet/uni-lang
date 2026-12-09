/* The C side of `std font` (compiler/std/font.uni): a font opened with HarfBuzz, which shapes
   text, and with FreeType, which renders glyphs. Uni declares these functions with
   `extern fn` and passes only numbers, pointers and the structs below, laid out the same on
   both sides.

   A font keeps its own copy of the file's bytes, or a read-only mapping of its file, which
   both libraries read in place. A HarfBuzz font does not change after it is made, so any
   number of threads may shape with it at once; a FreeType face may be used by one thread at a
   time, so rendering takes the font's lock. Positions come out in font units (HarfBuzz's
   scale is the font's units per em), so a shaped run does not depend on the size it is drawn
   at. */

#include <math.h>
#include <pthread.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#ifndef _WIN32
#include <fcntl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>
#else
#include <stdio.h>
#endif

#include <hb.h>
#include <hb-ot.h>

#include <ft2build.h>
#include FT_FREETYPE_H
#include FT_BITMAP_H
#include FT_COLOR_H
#include FT_MULTIPLE_MASTERS_H

typedef struct {
    uint8_t *data;
    /* The length of `data` when it maps the file, 0 when it is the font's own copy. */
    size_t mapped;
    hb_blob_t *blob;
    hb_face_t *face;
    hb_font_t *font;
    FT_Library library;
    FT_Face ft;
    pthread_mutex_t lock;
    int64_t serial;
} stdfont_font;

/* The same layouts as the `extern struct`s of font.uni. */
typedef struct {
    int32_t units_per_em, ascender, descender, line_gap, cap_height, x_height;
    int32_t underline_position, underline_thickness, glyph_count, has_color;
    int32_t strikeout_position, strikeout_thickness, weight, italic, png;
} stdfont_metrics;

typedef struct {
    uint32_t id, cluster;
    int32_t x_advance, y_advance, x_offset, y_offset;
    uint32_t flags;
} stdfont_glyph;

typedef struct {
    int32_t width, height, left, top, color, pitch;
    uint8_t *pixels;
} stdfont_bitmap;

/* What went wrong, as the codes the functions return. */
enum { STDFONT_NOT_A_FONT = 1, STDFONT_NO_SUCH_FACE = 2, STDFONT_NO_MEMORY = 3, STDFONT_CANNOT_RENDER = 4, STDFONT_NO_FILE = 5 };

static int64_t stdfont_next_serial = 0;

/* How many faces a font file holds: more than one for a collection (.ttc, .otc). */
int64_t stdfont_face_count(const uint8_t *data, int64_t len) {
    hb_blob_t *blob = hb_blob_create((const char *)data, (unsigned)len, HB_MEMORY_MODE_READONLY, NULL, NULL);
    int64_t n = hb_face_count(blob);
    hb_blob_destroy(blob);
    return n;
}

static void release(stdfont_font *f) {
#ifndef _WIN32
    if (f->mapped) {
        munmap(f->data, f->mapped);
        f->data = NULL;
    }
#endif
    free(f->data);
    free(f);
}

/* Opens face `index` of the font in `f->data`, `len` bytes, as the instance with the design
   `variations` (`n` of them; axes not given keep their defaults). Releases `f` and returns
   NULL, with `*error` set, when the bytes are not a font or have no such face. */
static stdfont_font *open_face(stdfont_font *f, int64_t len, int64_t index, const hb_variation_t *variations, int64_t n, int32_t *error) {
    if (FT_Init_FreeType(&f->library) != 0) {
        release(f);
        *error = STDFONT_NO_MEMORY;
        return NULL;
    }
    FT_Error e = FT_New_Memory_Face(f->library, f->data, (FT_Long)len, (FT_Long)index, &f->ft);
    if (e != 0) {
        /* A file FreeType reads, asked for a face it does not have. */
        FT_Face probe;
        int is_font = FT_New_Memory_Face(f->library, f->data, (FT_Long)len, 0, &probe) == 0;
        if (is_font) {
            FT_Done_Face(probe);
        }
        FT_Done_FreeType(f->library);
        release(f);
        *error = is_font ? STDFONT_NO_SUCH_FACE : STDFONT_NOT_A_FONT;
        return NULL;
    }
    f->blob = hb_blob_create((const char *)f->data, (unsigned)len, HB_MEMORY_MODE_READONLY, NULL, NULL);
    f->face = hb_face_create(f->blob, (unsigned)index);
    f->font = hb_font_create(f->face);
    unsigned upem = hb_face_get_upem(f->face);
    hb_font_set_scale(f->font, (int)upem, (int)upem);
    if (n > 0) {
        /* The same instance in both libraries: HarfBuzz shapes and measures it, FreeType
           draws it. */
        hb_font_set_variations(f->font, variations, (unsigned)n);
        FT_MM_Var *mm = NULL;
        if (FT_Get_MM_Var(f->ft, &mm) == 0) {
            FT_Fixed *coords = calloc(mm->num_axis ? mm->num_axis : 1, sizeof *coords);
            if (coords) {
                for (FT_UInt i = 0; i < mm->num_axis; i++) {
                    coords[i] = mm->axis[i].def;
                    for (int64_t k = 0; k < n; k++) {
                        if ((FT_ULong)variations[k].tag == mm->axis[i].tag) {
                            FT_Fixed v = (FT_Fixed)lround(variations[k].value * 65536.0);
                            coords[i] = v < mm->axis[i].minimum ? mm->axis[i].minimum : v > mm->axis[i].maximum ? mm->axis[i].maximum : v;
                        }
                    }
                }
                FT_Set_Var_Design_Coordinates(f->ft, mm->num_axis, coords);
                free(coords);
            }
            FT_Done_MM_Var(f->library, mm);
        }
    }
    hb_font_make_immutable(f->font);
    pthread_mutex_init(&f->lock, NULL);
    f->serial = __atomic_add_fetch(&stdfont_next_serial, 1, __ATOMIC_RELAXED);
    return f;
}

/* Opens face `index` of the font in `data`, which is copied. NULL with `*error` set when the
   bytes are not a font or have no such face. */
void *stdfont_open(const uint8_t *data, int64_t len, int64_t index, int32_t *error) {
    *error = 0;
    if (len <= 0 || index < 0) {
        *error = len <= 0 ? STDFONT_NOT_A_FONT : STDFONT_NO_SUCH_FACE;
        return NULL;
    }
    stdfont_font *f = calloc(1, sizeof *f);
    uint8_t *copy = malloc((size_t)len);
    if (!f || !copy) {
        free(f);
        free(copy);
        *error = STDFONT_NO_MEMORY;
        return NULL;
    }
    memcpy(copy, data, (size_t)len);
    f->data = copy;
    return open_face(f, len, index, NULL, 0, error);
}

/* Whether name `id` of the face is the `len` bytes of `name`. */
static int name_is(hb_face_t *face, hb_ot_name_id_t id, const char *name, size_t len) {
    char buf[256];
    unsigned size = sizeof buf;
    return hb_ot_name_get_utf8(face, id, HB_LANGUAGE_INVALID, &size, buf) == len && len < sizeof buf && memcmp(buf, name, len) == 0;
}

/* Whether the face's PostScript name, or one of its named instances', is `name`. */
static int named(hb_face_t *face, const char *name, size_t len) {
    if (name_is(face, HB_OT_NAME_ID_POSTSCRIPT_NAME, name, len)) {
        return 1;
    }
    unsigned instances = hb_ot_var_get_named_instance_count(face);
    for (unsigned i = 0; i < instances; i++) {
        hb_ot_name_id_t id = hb_ot_var_named_instance_get_postscript_name_id(face, i);
        if (id != HB_OT_NAME_ID_INVALID && name_is(face, id, name, len)) {
            return 1;
        }
    }
    return 0;
}

/* Opens a face of the font file at `path` (a C string), mapped rather than read: its pages
   are read as glyphs need them, so a large file costs little until it is used. The face is
   the one whose PostScript name is `name` (`name_len` bytes) when the file has one, and
   otherwise face `index`; `*index_out` is the face opened. `tags` and `values` are `n` design
   variations. NULL with `*error` set when the file cannot be opened, is not a font or has no
   such face. */
void *stdfont_map(const char *path, int64_t index, const char *name, int64_t name_len, const uint32_t *tags, const double *values, int64_t n, int64_t *index_out,
                  int32_t *error) {
    *error = 0;
    *index_out = index;
    if (index < 0) {
        *error = STDFONT_NO_SUCH_FACE;
        return NULL;
    }
    stdfont_font *f = calloc(1, sizeof *f);
    hb_variation_t *variations = calloc(n > 0 ? (size_t)n : 1, sizeof *variations);
    if (!f || !variations) {
        free(f);
        free(variations);
        *error = STDFONT_NO_MEMORY;
        return NULL;
    }
    int64_t len = 0;
#ifndef _WIN32
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    struct stat st;
    if (fd < 0 || fstat(fd, &st) != 0 || st.st_size <= 0) {
        if (fd >= 0) {
            close(fd);
        }
        free(f);
        free(variations);
        *error = fd < 0 ? STDFONT_NO_FILE : STDFONT_NOT_A_FONT;
        return NULL;
    }
    len = (int64_t)st.st_size;
    void *data = mmap(NULL, (size_t)len, PROT_READ, MAP_PRIVATE, fd, 0);
    close(fd);
    if (data == MAP_FAILED) {
        free(f);
        free(variations);
        *error = STDFONT_NO_FILE;
        return NULL;
    }
    f->data = data;
    f->mapped = (size_t)len;
#else
    /* Read whole where there is no mmap. */
    FILE *file = fopen(path, "rb");
    if (!file || fseek(file, 0, SEEK_END) != 0 || (len = ftell(file)) <= 0 || fseek(file, 0, SEEK_SET) != 0 || !(f->data = malloc((size_t)len)) ||
        fread(f->data, 1, (size_t)len, file) != (size_t)len) {
        if (file) {
            fclose(file);
        }
        free(f->data);
        free(f);
        free(variations);
        *error = file ? STDFONT_NOT_A_FONT : STDFONT_NO_FILE;
        return NULL;
    }
    fclose(file);
#endif
    if (name_len > 0) {
        hb_blob_t *blob = hb_blob_create((const char *)f->data, (unsigned)len, HB_MEMORY_MODE_READONLY, NULL, NULL);
        unsigned count = hb_face_count(blob);
        for (unsigned i = 0; i < count; i++) {
            hb_face_t *face = hb_face_create(blob, i);
            int found = named(face, name, (size_t)name_len);
            hb_face_destroy(face);
            if (found) {
                *index_out = i;
                break;
            }
        }
        hb_blob_destroy(blob);
    }
    for (int64_t k = 0; k < n; k++) {
        variations[k].tag = tags[k];
        variations[k].value = (float)values[k];
    }
    stdfont_font *out = open_face(f, len, *index_out, variations, n, error);
    free(variations);
    return out;
}

void stdfont_close(void *p) {
    stdfont_font *f = p;
    if (!f) {
        return;
    }
    hb_font_destroy(f->font);
    hb_face_destroy(f->face);
    hb_blob_destroy(f->blob);
    FT_Done_Face(f->ft);
    FT_Done_FreeType(f->library);
    pthread_mutex_destroy(&f->lock);
    release(f);
}

/* A number no other font opened by this process has. */
int64_t stdfont_serial(void *p) {
    return ((stdfont_font *)p)->serial;
}

static int32_t metric(hb_font_t *font, hb_ot_metrics_tag_t tag) {
    hb_position_t v = 0;
    hb_ot_metrics_get_position_with_fallback(font, tag, &v);
    return v;
}

void stdfont_metrics_of(void *p, stdfont_metrics *m) {
    stdfont_font *f = p;
    m->units_per_em = (int32_t)hb_face_get_upem(f->face);
    m->ascender = metric(f->font, HB_OT_METRICS_TAG_HORIZONTAL_ASCENDER);
    m->descender = metric(f->font, HB_OT_METRICS_TAG_HORIZONTAL_DESCENDER);
    m->line_gap = metric(f->font, HB_OT_METRICS_TAG_HORIZONTAL_LINE_GAP);
    m->cap_height = metric(f->font, HB_OT_METRICS_TAG_CAP_HEIGHT);
    m->x_height = metric(f->font, HB_OT_METRICS_TAG_X_HEIGHT);
    m->underline_position = metric(f->font, HB_OT_METRICS_TAG_UNDERLINE_OFFSET);
    m->underline_thickness = metric(f->font, HB_OT_METRICS_TAG_UNDERLINE_SIZE);
    m->glyph_count = (int32_t)hb_face_get_glyph_count(f->face);
    m->has_color = hb_ot_color_has_layers(f->face) ? 1 : 0;
    /* Colour glyphs that are PNG images (sbix, CBDT), which `stdfont_png` gives. */
    m->png = hb_ot_color_has_png(f->face) ? 1 : 0;
    m->strikeout_position = metric(f->font, HB_OT_METRICS_TAG_STRIKEOUT_OFFSET);
    m->strikeout_thickness = metric(f->font, HB_OT_METRICS_TAG_STRIKEOUT_SIZE);
    /* The weight (100 to 900, 400 for regular) and slant of the face, from its OS/2 table and
       style name. */
    m->weight = (int32_t)lround(hb_style_get_value(f->font, HB_STYLE_TAG_WEIGHT));
    m->italic = hb_style_get_value(f->font, HB_STYLE_TAG_ITALIC) != 0 ? 1 : 0;
}

/* Entry `id` of the font's name table, in English where it has a choice, as UTF-8 into
   `buf`. Returns the length of the whole name, which is more than `cap` when it did not fit. */
int64_t stdfont_name(void *p, int32_t id, uint8_t *buf, int64_t cap) {
    stdfont_font *f = p;
    unsigned size = cap > 0 ? (unsigned)cap : 0;
    unsigned whole = hb_ot_name_get_utf8(f->face, (hb_ot_name_id_t)id, HB_LANGUAGE_INVALID, NULL, NULL);
    if (cap > 0) {
        char *tmp = malloc((size_t)cap + 1);
        if (tmp) {
            size = (unsigned)cap + 1;
            hb_ot_name_get_utf8(f->face, (hb_ot_name_id_t)id, HB_LANGUAGE_INVALID, &size, tmp);
            memcpy(buf, tmp, size < (unsigned)cap ? size : (unsigned)cap);
            free(tmp);
        }
    }
    return whole;
}

/* The glyph for a character, with a variation selector when `selector` is not 0; 0 when the
   font has none. */
uint32_t stdfont_glyph_for(void *p, uint32_t codepoint, uint32_t selector) {
    stdfont_font *f = p;
    hb_codepoint_t g = 0;
    if (selector != 0) {
        if (!hb_font_get_variation_glyph(f->font, codepoint, selector, &g)) {
            return 0;
        }
        return g;
    }
    if (!hb_font_get_nominal_glyph(f->font, codepoint, &g)) {
        return 0;
    }
    return g;
}

int32_t stdfont_advance(void *p, uint32_t glyph) {
    return hb_font_get_glyph_h_advance(((stdfont_font *)p)->font, glyph);
}

/* An OpenType feature as HarfBuzz reads it from text such as `liga=0`, `-kern`, `+smcp`
   or `aalt[3:5]=2`. Returns 0 when the text is not one. */
int32_t stdfont_parse_feature(const uint8_t *text, int64_t len, hb_feature_t *out) {
    return hb_feature_from_string((const char *)text, (int)len, out) ? 1 : 0;
}

/* The direction and script HarfBuzz works out from bytes `start` to `start + len` of the text:
   the script of the first character that has one, and its direction. */
void stdfont_guess(const uint8_t *text, int64_t text_len, int64_t start, int64_t len, uint32_t *script, int32_t *direction) {
    hb_buffer_t *buf = hb_buffer_create();
    hb_buffer_add_utf8(buf, (const char *)text, (int)text_len, (unsigned)start, (int)len);
    hb_buffer_guess_segment_properties(buf);
    *script = hb_buffer_get_script(buf);
    *direction = hb_buffer_get_direction(buf);
    hb_buffer_destroy(buf);
}

/* Shapes bytes `start` to `start + len` of `text` with the rest as context, as one run of a
   script (an ISO 15924 tag, or 0 to work it out), a direction (HarfBuzz's values, or 0 to work
   it out) and a language (BCP 47, or empty for none). The glyphs are returned in an array to
   free with `stdfont_free`, in visual order, their clusters byte offsets into `text`; `*count`
   is their number, and `*script` and `*direction` what the run was shaped as. */
stdfont_glyph *stdfont_shape(void *p, const uint8_t *text, int64_t text_len, int64_t start, int64_t len, uint32_t script, int32_t direction, const uint8_t *language,
                             int64_t language_len, const hb_feature_t *features, int64_t feature_count, int64_t *count, uint32_t *script_out, int32_t *direction_out) {
    stdfont_font *f = p;
    hb_buffer_t *buf = hb_buffer_create();
    hb_buffer_add_utf8(buf, (const char *)text, (int)text_len, (unsigned)start, (int)len);
    if (script != 0) {
        hb_buffer_set_script(buf, (hb_script_t)script);
    }
    if (direction != 0) {
        hb_buffer_set_direction(buf, (hb_direction_t)direction);
    }
    /* No language is a language of its own here: HarfBuzz would otherwise take the process's
       locale, and a run would shape differently from one machine to another. */
    hb_buffer_set_language(buf, language_len > 0 ? hb_language_from_string((const char *)language, (int)language_len) : hb_language_from_string("und", 3));
    hb_buffer_guess_segment_properties(buf);
    int flags = HB_BUFFER_FLAG_DEFAULT;
    if (start == 0) {
        flags |= HB_BUFFER_FLAG_BOT;
    }
    if (start + len == text_len) {
        flags |= HB_BUFFER_FLAG_EOT;
    }
    hb_buffer_set_flags(buf, (hb_buffer_flags_t)flags);
    hb_shape(f->font, buf, features, (unsigned)feature_count);
    unsigned n = 0;
    hb_glyph_info_t *info = hb_buffer_get_glyph_infos(buf, &n);
    hb_glyph_position_t *pos = hb_buffer_get_glyph_positions(buf, &n);
    stdfont_glyph *out = malloc(sizeof(stdfont_glyph) * (n ? n : 1));
    if (out) {
        for (unsigned i = 0; i < n; i++) {
            out[i].id = info[i].codepoint;
            out[i].cluster = info[i].cluster;
            out[i].x_advance = pos[i].x_advance;
            out[i].y_advance = pos[i].y_advance;
            out[i].x_offset = pos[i].x_offset;
            out[i].y_offset = pos[i].y_offset;
            out[i].flags = hb_glyph_info_get_glyph_flags(&info[i]);
        }
    }
    *count = out ? n : 0;
    *script_out = hb_buffer_get_script(buf);
    *direction_out = hb_buffer_get_direction(buf);
    hb_buffer_destroy(buf);
    return out;
}

void stdfont_free(void *p) {
    free(p);
}

/* Copies a bitmap row by row into a tight buffer of `bytes` per pixel. */
static uint8_t *tight(const FT_Bitmap *b, int bytes) {
    size_t row = (size_t)b->width * (size_t)bytes;
    uint8_t *out = malloc(row * b->rows + 1);
    if (!out) {
        return NULL;
    }
    for (unsigned y = 0; y < b->rows; y++) {
        const uint8_t *src = b->pitch >= 0 ? b->buffer + (size_t)y * (size_t)b->pitch : b->buffer + (size_t)(b->rows - 1 - y) * (size_t)(-b->pitch);
        memcpy(out + y * row, src, row);
    }
    return out;
}

/* Renders a glyph at `size` device pixels per em, moved right by `dx` and up by `dy` pixels
   (fractions, for subpixel positions), unhinted and antialiased, its outline slanted right by
   `skew` (x moves by `skew` times y above the baseline; 0 for upright). With `color`, a glyph
   with colour layers comes out in colour: premultiplied BGRA, 4 bytes a pixel; otherwise an
   alpha coverage map, 1 byte a pixel. Bitmap glyphs are not slanted. The pixels are to free
   with `stdfont_free`. Returns 0, or a code. */
int32_t stdfont_render(void *p, uint32_t glyph, double size, double dx, double dy, double skew, int32_t color, stdfont_bitmap *out) {
    stdfont_font *f = p;
    memset(out, 0, sizeof *out);
    if (!(size > 0) || size > 4096) {
        return STDFONT_CANNOT_RENDER;
    }
    pthread_mutex_lock(&f->lock);
    int32_t result = 0;
    FT_Error e = FT_Set_Char_Size(f->ft, 0, (FT_F26Dot6)lround(size * 64.0), 72, 72);
    FT_Vector delta = {(FT_Pos)lround(dx * 64.0), (FT_Pos)lround(dy * 64.0)};
    FT_Matrix slant = {0x10000, (FT_Fixed)lround(skew * 65536.0), 0, 0x10000};
    FT_Set_Transform(f->ft, skew != 0 ? &slant : NULL, &delta);
    FT_Int32 load = FT_LOAD_NO_HINTING | FT_LOAD_TARGET_NORMAL;
    if (e == 0) {
        e = FT_Load_Glyph(f->ft, glyph, color ? (load | FT_LOAD_COLOR) : (load | FT_LOAD_NO_BITMAP));
        if (e != 0 && color) {
            /* A colour form FreeType cannot draw here, such as a PNG: the outline instead. */
            e = FT_Load_Glyph(f->ft, glyph, load | FT_LOAD_NO_BITMAP);
        }
    }
    if (e == 0 && f->ft->glyph->format != FT_GLYPH_FORMAT_BITMAP) {
        e = FT_Render_Glyph(f->ft->glyph, FT_RENDER_MODE_NORMAL);
    }
    if (e != 0) {
        result = STDFONT_CANNOT_RENDER;
    } else {
        FT_GlyphSlot slot = f->ft->glyph;
        FT_Bitmap *b = &slot->bitmap;
        out->width = (int32_t)b->width;
        out->height = (int32_t)b->rows;
        out->left = slot->bitmap_left;
        out->top = slot->bitmap_top;
        if (b->pixel_mode == FT_PIXEL_MODE_BGRA) {
            out->color = 1;
            out->pitch = out->width * 4;
            out->pixels = tight(b, 4);
        } else if (b->pixel_mode == FT_PIXEL_MODE_GRAY && b->num_grays == 256) {
            out->pitch = out->width;
            out->pixels = tight(b, 1);
        } else {
            /* One bit a pixel, or fewer grays: converted to 0 to 255. */
            FT_Bitmap converted;
            FT_Bitmap_Init(&converted);
            if (FT_Bitmap_Convert(f->library, b, &converted, 1) == 0) {
                int grays = converted.num_grays > 1 ? converted.num_grays - 1 : 1;
                for (unsigned i = 0; i < converted.rows * (unsigned)abs(converted.pitch); i++) {
                    converted.buffer[i] = (uint8_t)((converted.buffer[i] * 255) / grays);
                }
                out->pitch = out->width;
                out->pixels = tight(&converted, 1);
                FT_Bitmap_Done(f->library, &converted);
            } else {
                result = STDFONT_CANNOT_RENDER;
            }
        }
        if (result == 0 && !out->pixels) {
            result = STDFONT_NO_MEMORY;
        }
    }
    FT_Set_Transform(f->ft, NULL, NULL);
    pthread_mutex_unlock(&f->lock);
    return result;
}

/* The PNG image of a colour bitmap glyph (sbix, CBDT), from the font's strike nearest `size`
   pixels per em and no smaller: its bytes go into `buf` when they fit in `cap`, and the
   length of the whole image is returned, 0 when the glyph has none. `extents` gets where the
   image goes, in font units: its left edge, its top above the baseline, its width and its
   height. */
int64_t stdfont_png(void *p, uint32_t glyph, double size, uint8_t *buf, int64_t cap, int32_t *extents) {
    stdfont_font *f = p;
    hb_font_t *sub = hb_font_create_sub_font(f->font);
    unsigned ppem = size > 0 && size < 65536 ? (unsigned)ceil(size) : 0;
    hb_font_set_ppem(sub, ppem, ppem);
    hb_blob_t *png = hb_ot_color_glyph_reference_png(sub, glyph);
    unsigned len = 0;
    const char *data = hb_blob_get_data(png, &len);
    hb_glyph_extents_t e = {0, 0, 0, 0};
    if (len > 0 && hb_font_get_glyph_extents(sub, glyph, &e)) {
        extents[0] = e.x_bearing;
        extents[1] = e.y_bearing;
        extents[2] = e.width;
        extents[3] = -e.height;
        if ((int64_t)len <= cap) {
            memcpy(buf, data, len);
        }
    } else {
        len = 0;
    }
    hb_blob_destroy(png);
    hb_font_destroy(sub);
    return len;
}

/* Copies `n` bytes from C memory into a Uni list's storage. */
void stdfont_copy(uint8_t *to, const uint8_t *from, int64_t n) {
    if (n > 0) {
        memcpy(to, from, (size_t)n);
    }
}
