#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"
#include "vertex.glsl"

// A rectangle with a fill, a border of four widths and four corner radii.
layout(location = 0) in vec4 a_bounds;
layout(location = 1) in vec4 a_fill;
layout(location = 2) in vec4 a_border;
// Top, right, bottom, left.
layout(location = 3) in vec4 a_widths;
// Top left, top right, bottom right, bottom left.
layout(location = 4) in vec4 a_radii;
// The clip.
layout(location = 5) in vec4 a_params;

layout(location = 0) flat out vec4 v_bounds;
layout(location = 1) flat out vec4 v_fill;
layout(location = 2) flat out vec4 v_border;
layout(location = 3) flat out vec4 v_widths;
layout(location = 4) flat out vec4 v_radii;
layout(location = 5) flat out int v_clip;

void main() {
    int clip = int(a_params.x);
    vec4 drawn = grow(a_bounds, 1.0);
    gl_Position = quad_vertex(drawn, clip);
    v_bounds = a_bounds;
    v_fill = a_fill;
    v_border = a_border;
    v_widths = a_widths;
    v_radii = a_radii;
    v_clip = clip_for(drawn, clip);
}
