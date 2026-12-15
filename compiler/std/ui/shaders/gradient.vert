#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"
#include "vertex.glsl"

// A rounded rectangle filled with a gradient of up to eight colours.
layout(location = 0) in vec4 a_bounds;
// Top left, top right, bottom right, bottom left.
layout(location = 1) in vec4 a_radii;
// Linear: where the first colour is, and the last (x0, y0, x1, y1). Radial: the centre and
// the radii across and down where the last colour is.
layout(location = 2) in vec4 a_geometry;
// The clip, whether it is radial, and how many colours.
layout(location = 3) in vec4 a_params;
// Where each colour is, from 0 to 1.
layout(location = 4) in vec4 a_stops0;
layout(location = 5) in vec4 a_stops1;
// The colours, premultiplied.
layout(location = 6) in vec4 a_color0;
layout(location = 7) in vec4 a_color1;
layout(location = 8) in vec4 a_color2;
layout(location = 9) in vec4 a_color3;
layout(location = 10) in vec4 a_color4;
layout(location = 11) in vec4 a_color5;
layout(location = 12) in vec4 a_color6;
layout(location = 13) in vec4 a_color7;

layout(location = 0) flat out vec4 v_bounds;
layout(location = 1) flat out vec4 v_radii;
layout(location = 2) flat out vec4 v_geometry;
layout(location = 3) flat out ivec4 v_params;
layout(location = 4) flat out vec4 v_stops0;
layout(location = 5) flat out vec4 v_stops1;
layout(location = 6) flat out vec4 v_color0;
layout(location = 7) flat out vec4 v_color1;
layout(location = 8) flat out vec4 v_color2;
layout(location = 9) flat out vec4 v_color3;
layout(location = 10) flat out vec4 v_color4;
layout(location = 11) flat out vec4 v_color5;
layout(location = 12) flat out vec4 v_color6;
layout(location = 13) flat out vec4 v_color7;

void main() {
    int clip = int(a_params.x);
    vec4 drawn = grow(a_bounds, 1.0);
    gl_Position = quad_vertex(drawn, clip);
    v_bounds = a_bounds;
    v_radii = a_radii;
    v_geometry = a_geometry;
    v_params = ivec4(clip_for(drawn, clip), int(a_params.y), int(a_params.z), 0);
    v_stops0 = a_stops0;
    v_stops1 = a_stops1;
    v_color0 = a_color0;
    v_color1 = a_color1;
    v_color2 = a_color2;
    v_color3 = a_color3;
    v_color4 = a_color4;
    v_color5 = a_color5;
    v_color6 = a_color6;
    v_color7 = a_color7;
}
