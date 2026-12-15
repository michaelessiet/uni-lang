#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"
#include "vertex.glsl"

// A monochrome sprite: a tile of the coverage atlas, drawn in a colour.
layout(location = 0) in vec4 a_dest;
layout(location = 1) in vec4 a_tile;
layout(location = 2) in vec4 a_color;
// The clip.
layout(location = 3) in vec4 a_params;

layout(location = 0) flat out vec4 v_dest;
layout(location = 1) flat out vec4 v_tile;
layout(location = 2) flat out vec4 v_color;
layout(location = 3) flat out int v_clip;

void main() {
    int clip = int(a_params.x);
    gl_Position = quad_vertex(a_dest, clip);
    v_dest = a_dest;
    v_tile = a_tile;
    v_color = a_color;
    v_clip = clip_for(a_dest, clip);
}
