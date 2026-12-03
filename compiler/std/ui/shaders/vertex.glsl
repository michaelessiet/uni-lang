// What the vertex shaders share: quads cut to their clip (common.glsl comes first).

// The corner of a quad drawn as a strip of four vertices: (0, 0), (1, 0), (0, 1), (1, 1).
vec2 unit_corner() {
    return vec2(float(gl_VertexIndex & 1), float(gl_VertexIndex >> 1));
}

// A rectangle (x, y, width, height) grown by `by` on every side.
vec4 grow(vec4 r, float by) {
    return vec4(r.xy - by, r.zw + 2.0 * by);
}

// The part of `r` inside the clip's rectangle, grown by a pixel for the edge's antialiasing;
// empty when they do not meet.
vec4 clipped(vec4 r, int clip) {
    vec4 c = grow(clips[clip].rect, 1.0);
    vec2 lo = max(r.xy, c.xy);
    vec2 hi = min(r.xy + r.zw, c.xy + c.zw);
    return vec4(lo, max(hi - lo, vec2(0.0)));
}

// The vertex of a quad covering `r`, cut to the clip.
vec4 quad_vertex(vec4 r, int clip) {
    vec4 c = clipped(r, clip);
    return to_ndc(c.xy + unit_corner() * c.zw);
}
