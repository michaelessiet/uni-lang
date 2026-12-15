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

// The clip that a primitive drawing in `r` needs: -1, none, when `r` is two pixels or more
// inside the clip's rectangle and the clip has no rounded rectangle, as the clip's coverage is
// then exactly 1 at every pixel the primitive draws.
int clip_for(vec4 r, int clip) {
    Clip c = clips[clip];
    vec2 lo = r.xy - c.rect.xy;
    vec2 hi = (c.rect.xy + c.rect.zw) - (r.xy + r.zw);
    return c.round_rect.z <= 0.0 && min(min(lo.x, lo.y), min(hi.x, hi.y)) >= 2.0 ? -1 : clip;
}

// The vertex of a quad covering `r`, cut to the clip.
vec4 quad_vertex(vec4 r, int clip) {
    vec4 c = clipped(r, clip);
    return to_ndc(c.xy + unit_corner() * c.zw);
}
