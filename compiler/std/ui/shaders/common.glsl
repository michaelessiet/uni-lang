// What every pipeline of the renderer shares (docs/std/ui.md, "The GPU renderer"): the push
// constants, the clips, and the signed distance of a rounded rectangle. Positions are device
// pixels with the origin at the top left of the surface drawn into; colours are premultiplied.

// The size of the surface drawn into, then the parameters of a pass or a draw.
layout(push_constant) uniform Push {
    vec4 viewport;
    vec4 p0;
    vec4 p1;
    vec4 p2;
    vec4 p3;
    vec4 p4;
} pc;

// A clip: a rectangle, and inside it a rounded rectangle when `round_rect` has a width.
// Clip 0 is the whole surface.
struct Clip {
    vec4 rect;
    vec4 round_rect;
    vec4 radii;
};

layout(std430, set = 0, binding = 0) readonly buffer Clips {
    Clip clips[];
};

layout(set = 0, binding = 1) uniform sampler2D alpha_atlas;
layout(set = 0, binding = 2) uniform sampler2D color_atlas;
layout(set = 0, binding = 3) uniform sampler2D source;

vec4 to_ndc(vec2 p) {
    return vec4(p / pc.viewport.xy * 2.0 - 1.0, 0.0, 1.0);
}

// The signed distance from `p` to a rectangle with corners of radii top left, top right,
// bottom right, bottom left: negative inside.
float sd_rounded(vec2 p, vec4 rect, vec4 radii) {
    vec2 half_size = rect.zw * 0.5;
    vec2 q0 = p - (rect.xy + half_size);
    float r = q0.x > 0.0 ? (q0.y > 0.0 ? radii.z : radii.y) : (q0.y > 0.0 ? radii.w : radii.x);
    r = min(r, min(half_size.x, half_size.y));
    vec2 q = abs(q0) - half_size + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2(0.0))) - r;
}

// How much of the pixel at `p` a shape covers, from its signed distance.
float coverage(float d) {
    return clamp(0.5 - d, 0.0, 1.0);
}

// How much of the pixel at `p` a rectangle covers, its edges antialiased.
float rect_coverage(vec2 p, vec4 r) {
    vec2 lo = clamp(p - r.xy + 0.5, 0.0, 1.0);
    vec2 hi = clamp(r.xy + r.zw - p + 0.5, 0.0, 1.0);
    vec2 m = min(lo, hi);
    return m.x * m.y;
}

// How much of the pixel at `p` the clip lets through: all of it with no clip (-1, which the
// vertex stages give a primitive the clip cannot cut, see `clip_for`).
float clip_coverage(int clip, vec2 p) {
    float cov = 1.0;
    // Reading the clip is most of what this costs a software rasterizer (lavapipe), which
    // reads it for no pixel when it is -1 for the whole primitive.
    if (clip >= 0) {
        Clip c = clips[clip];
        cov = rect_coverage(p, c.rect);
        if (c.round_rect.z > 0.0) {
            cov *= coverage(sd_rounded(p, c.round_rect, c.radii));
        }
    }
    return cov;
}
