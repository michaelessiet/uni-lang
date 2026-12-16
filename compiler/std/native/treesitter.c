/* The C side of `std treesitter` (compiler/std/treesitter.uni): tree-sitter's runtime, vendored
   in compiler/third_party/tree-sitter, behind a few functions that take and give only numbers,
   pointers and the struct below, so that Uni declares them with `extern fn`.

   A grammar is the `const TSLanguage *` a grammar's `tree_sitter_NAME()` returns; grammars are
   C sources a program or package compiles in through `[native]` (the JSON grammar is compiled
   in by the module itself). Parsers, trees and queries are tree-sitter's own objects, freed by
   the Uni values that hold them. Text predicates (`#eq?`, `#match?` and the rest) are not
   evaluated here: tree-sitter leaves them to its host, and Uni has the text and the regular
   expressions, so the steps of each pattern's predicates are handed over as they are. */

#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include <tree_sitter/api.h>

/* One capture of a match: bytes `start` to `end`, the capture's index among the query's
   names, the pattern it is from, and the match it is part of (counted from 0 in the order
   the matches came out), so that predicates can see every capture of a match together. */
typedef struct {
    int64_t start;
    int64_t end;
    int32_t capture;
    int32_t pattern;
    int64_t match;
} stdts_capture;

/* A node, as `stdts_nodes_around` gives the nodes holding a range. */
typedef struct {
    int64_t start;
    int64_t end;
    int32_t symbol;
    int32_t named;
} stdts_node;

void stdts_free(void *p) { free(p); }

/* ---- Grammars */

uint32_t stdts_language_abi(const void *lang) { return ts_language_abi_version((const TSLanguage *)lang); }

/* The name of a node kind, by its number. */
const char *stdts_language_symbol_name(const void *lang, int32_t symbol, int64_t *len) {
    const char *s = ts_language_symbol_name((const TSLanguage *)lang, (TSSymbol)symbol);
    *len = s ? (int64_t)strlen(s) : 0;
    return s;
}

/* ---- Parsing */

void *stdts_parser_new(void) { return ts_parser_new(); }

void stdts_parser_free(void *p) { ts_parser_delete((TSParser *)p); }

/* Parses `len` bytes of `text` with `lang`, reusing `old` (a tree already told of the edits
   with `stdts_tree_edit`) where it can. NULL when the grammar's version is one this runtime
   cannot read. */
void *stdts_parse(void *parser, const void *lang, void *old, const char *text, int64_t len) {
    TSParser *p = (TSParser *)parser;
    if (!ts_parser_set_language(p, (const TSLanguage *)lang)) {
        return NULL;
    }
    return ts_parser_parse_string(p, (TSTree *)old, text, (uint32_t)len);
}

void stdts_tree_free(void *t) { ts_tree_delete((TSTree *)t); }

void *stdts_tree_copy(void *t) { return ts_tree_copy((TSTree *)t); }

void stdts_tree_edit(void *t, int64_t start, int64_t old_end, int64_t new_end, int64_t start_row, int64_t start_col, int64_t old_end_row, int64_t old_end_col, int64_t new_end_row, int64_t new_end_col) {
    TSInputEdit e;
    e.start_byte = (uint32_t)start;
    e.old_end_byte = (uint32_t)old_end;
    e.new_end_byte = (uint32_t)new_end;
    e.start_point.row = (uint32_t)start_row;
    e.start_point.column = (uint32_t)start_col;
    e.old_end_point.row = (uint32_t)old_end_row;
    e.old_end_point.column = (uint32_t)old_end_col;
    e.new_end_point.row = (uint32_t)new_end_row;
    e.new_end_point.column = (uint32_t)new_end_col;
    ts_tree_edit((TSTree *)t, &e);
}

/* The tree as an S-expression, which the caller frees with `stdts_free`. */
char *stdts_tree_sexp(void *t, int64_t *len) {
    char *s = ts_node_string(ts_tree_root_node((TSTree *)t));
    *len = s ? (int64_t)strlen(s) : 0;
    return s;
}

int32_t stdts_tree_has_error(void *t) { return ts_node_has_error(ts_tree_root_node((TSTree *)t)) ? 1 : 0; }

/* The ranges whose syntax differs between `old` (edited) and `now`, as pairs of byte offsets
   in `out`, which the caller frees. */
int64_t *stdts_changed_ranges(void *old, void *now, int64_t *count) {
    uint32_t n = 0;
    TSRange *r = ts_tree_get_changed_ranges((TSTree *)old, (TSTree *)now, &n);
    int64_t *out = malloc(sizeof(int64_t) * 2 * (n ? n : 1));
    for (uint32_t i = 0; i < n; i++) {
        out[2 * i] = r[i].start_byte;
        out[2 * i + 1] = r[i].end_byte;
    }
    free(r);
    *count = n;
    return out;
}

/* The rows that the named nodes below the root span, where they span `min_rows` rows or more
   past their first: three numbers for each, its first row, its last row and the column where
   it ends on that row, in the order a walk of the tree meets them. A node spanning fewer rows
   holds no node spanning more, so the walk does not go into it. `count` is how many nodes. */
int64_t *stdts_fold_rows(void *t, int64_t min_rows, int64_t *count) {
    int64_t cap = 64, k = 0;
    int64_t *out = malloc(sizeof(int64_t) * 3 * cap);
    TSTreeCursor c = ts_tree_cursor_new(ts_tree_root_node((TSTree *)t));
    if (ts_tree_cursor_goto_first_child(&c)) {
        for (;;) {
            TSNode n = ts_tree_cursor_current_node(&c);
            TSPoint a = ts_node_start_point(n), b = ts_node_end_point(n);
            int deeper = (int64_t)b.row - (int64_t)a.row >= min_rows;
            if (deeper && ts_node_is_named(n)) {
                if (k == cap) {
                    cap *= 2;
                    out = realloc(out, sizeof(int64_t) * 3 * cap);
                }
                out[3 * k] = a.row;
                out[3 * k + 1] = b.row;
                out[3 * k + 2] = b.column;
                k++;
            }
            if (deeper && ts_tree_cursor_goto_first_child(&c)) {
                continue;
            }
            int done = 0;
            while (!ts_tree_cursor_goto_next_sibling(&c)) {
                if (!ts_tree_cursor_goto_parent(&c) || ts_tree_cursor_current_depth(&c) == 0) {
                    done = 1;
                    break;
                }
            }
            if (done) {
                break;
            }
        }
    }
    ts_tree_cursor_delete(&c);
    *count = k;
    return out;
}

/* The nodes that hold bytes `start` to `end`, from the smallest out to the root, at most
   `cap` of them, in `out`. How many there were. */
int64_t stdts_nodes_around(void *t, int64_t start, int64_t end, int32_t named_only, stdts_node *out, int64_t cap) {
    TSNode root = ts_tree_root_node((TSTree *)t);
    TSNode n = named_only ? ts_node_named_descendant_for_byte_range(root, (uint32_t)start, (uint32_t)end)
                          : ts_node_descendant_for_byte_range(root, (uint32_t)start, (uint32_t)end);
    int64_t k = 0;
    while (!ts_node_is_null(n) && k < cap) {
        if (!named_only || ts_node_is_named(n)) {
            out[k].start = ts_node_start_byte(n);
            out[k].end = ts_node_end_byte(n);
            out[k].symbol = ts_node_symbol(n);
            out[k].named = ts_node_is_named(n) ? 1 : 0;
            k++;
        }
        n = ts_node_parent(n);
    }
    return k;
}

/* ---- Queries */

/* A query of `len` bytes of `source` for `lang`; NULL with the byte the mistake is at and its
   kind (tree-sitter's TSQueryError) when it does not compile. */
void *stdts_query_new(const void *lang, const char *source, int64_t len, int64_t *error_offset, int32_t *error_kind) {
    uint32_t off = 0;
    TSQueryError kind = TSQueryErrorNone;
    TSQuery *q = ts_query_new((const TSLanguage *)lang, source, (uint32_t)len, &off, &kind);
    *error_offset = off;
    *error_kind = (int32_t)kind;
    return q;
}

void stdts_query_free(void *q) { ts_query_delete((TSQuery *)q); }

int64_t stdts_query_capture_count(void *q) { return ts_query_capture_count((TSQuery *)q); }

int64_t stdts_query_pattern_count(void *q) { return ts_query_pattern_count((TSQuery *)q); }

const char *stdts_query_capture_name(void *q, int64_t i, int64_t *len) {
    uint32_t n = 0;
    const char *s = ts_query_capture_name_for_id((TSQuery *)q, (uint32_t)i, &n);
    *len = n;
    return s;
}

const char *stdts_query_string(void *q, int64_t i, int64_t *len) {
    uint32_t n = 0;
    const char *s = ts_query_string_value_for_id((TSQuery *)q, (uint32_t)i, &n);
    *len = n;
    return s;
}

/* The steps of pattern `pattern`'s predicates, as kinds (0 the end of a predicate, 1 a
   capture, 2 a string) and ids in `kinds` and `ids`, at most `cap`. How many there are. */
int64_t stdts_query_predicates(void *q, int64_t pattern, int32_t *kinds, int32_t *ids, int64_t cap) {
    uint32_t n = 0;
    const TSQueryPredicateStep *steps = ts_query_predicates_for_pattern((TSQuery *)q, (uint32_t)pattern, &n);
    for (uint32_t i = 0; i < n && (int64_t)i < cap; i++) {
        kinds[i] = (int32_t)steps[i].type;
        ids[i] = (int32_t)steps[i].value_id;
    }
    return n;
}

/* Every capture of every match of `q` in `t` that touches bytes `start` to `end`, in the order
   the matches came out, in an array the caller frees. */
stdts_capture *stdts_query_captures(void *q, void *t, int64_t start, int64_t end, int64_t *count) {
    TSQueryCursor *c = ts_query_cursor_new();
    ts_query_cursor_set_byte_range(c, (uint32_t)start, (uint32_t)end);
    ts_query_cursor_exec(c, (TSQuery *)q, ts_tree_root_node((TSTree *)t));
    int64_t cap = 256, n = 0, matches = 0;
    stdts_capture *out = malloc(sizeof(stdts_capture) * cap);
    TSQueryMatch m;
    while (ts_query_cursor_next_match(c, &m)) {
        for (uint16_t i = 0; i < m.capture_count; i++) {
            if (n == cap) {
                cap *= 2;
                out = realloc(out, sizeof(stdts_capture) * cap);
            }
            TSNode node = m.captures[i].node;
            out[n].start = ts_node_start_byte(node);
            out[n].end = ts_node_end_byte(node);
            out[n].capture = (int32_t)m.captures[i].index;
            out[n].pattern = (int32_t)m.pattern_index;
            out[n].match = matches;
            n++;
        }
        matches++;
    }
    ts_query_cursor_delete(c);
    *count = n;
    return out;
}

/* ---- The grammars the module compiles in. */

extern const TSLanguage *tree_sitter_json(void);

const void *stdts_json(void) { return tree_sitter_json(); }
