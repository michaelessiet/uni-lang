#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"
#include "vertex.glsl"

// The shadow of a rounded rectangle, blurred by a Gaussian of deviation `sigma`.
layout(location = 0) in vec4 a_bounds;
layout(location = 1) in vec4 a_radii;
layout(location = 2) in vec4 a_color;
// The deviation, the clip.
layout(location = 3) in vec4 a_params;

layout(location = 0) flat out vec4 v_bounds;
layout(location = 1) flat out vec4 v_radii;
layout(location = 2) flat out vec4 v_color;
layout(location = 3) flat out float v_sigma;
layout(location = 4) flat out int v_clip;

void main() {
    int clip = int(a_params.y);
    float sigma = max(a_params.x, 0.01);
    vec4 drawn = grow(a_bounds, 3.0 * sigma + 1.0);
    gl_Position = quad_vertex(drawn, clip);
    v_bounds = a_bounds;
    v_radii = a_radii;
    v_color = a_color;
    v_sigma = sigma;
    v_clip = clip_for(drawn, clip);
}
