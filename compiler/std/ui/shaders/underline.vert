#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"
#include "vertex.glsl"

// A line under or through text, straight or wavy.
layout(location = 0) in vec4 a_bounds;
layout(location = 1) in vec4 a_color;
// The line's thickness, 1 for a wavy line, the clip.
layout(location = 2) in vec4 a_params;

layout(location = 0) flat out vec4 v_bounds;
layout(location = 1) flat out vec4 v_color;
layout(location = 2) flat out vec4 v_params;

void main() {
    gl_Position = quad_vertex(grow(a_bounds, 1.0), int(a_params.z));
    v_bounds = a_bounds;
    v_color = a_color;
    v_params = a_params;
}
