#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"
#include "vertex.glsl"

// The shadow of a rounded rectangle, blurred by a Gaussian of deviation `sigma`; or, inset,
// the shadow inside a box that a hole of that shape casts.
layout(location = 0) in vec4 a_bounds;
layout(location = 1) in vec4 a_radii;
layout(location = 2) in vec4 a_color;
// The deviation, the clip, and whether it is cast inside a box rather than under one.
layout(location = 3) in vec4 a_params;
// The box an inset shadow is cast inside, and its corners.
layout(location = 4) in vec4 a_box;
layout(location = 5) in vec4 a_box_radii;

layout(location = 0) flat out vec4 v_bounds;
layout(location = 1) flat out vec4 v_radii;
layout(location = 2) flat out vec4 v_color;
layout(location = 3) flat out float v_sigma;
layout(location = 4) flat out int v_clip;
layout(location = 5) flat out int v_inset;
layout(location = 6) flat out vec4 v_box;
layout(location = 7) flat out vec4 v_box_radii;

void main() {
    int clip = int(a_params.y);
    float sigma = max(a_params.x, 0.01);
    bool inset = a_params.z > 0.5;
    vec4 drawn = inset ? grow(a_box, 1.0) : grow(a_bounds, 3.0 * sigma + 1.0);
    gl_Position = quad_vertex(drawn, clip);
    v_bounds = a_bounds;
    v_radii = a_radii;
    v_color = a_color;
    v_sigma = sigma;
    v_clip = clip_for(drawn, clip);
    v_inset = inset ? 1 : 0;
    v_box = a_box;
    v_box_radii = a_box_radii;
}
