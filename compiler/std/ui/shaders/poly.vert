#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"
#include "vertex.glsl"

// A polychrome sprite: a tile of the colour atlas (premultiplied), with rounded corners.
layout(location = 0) in vec4 a_dest;
layout(location = 1) in vec4 a_tile;
layout(location = 2) in vec4 a_radii;
// Its opacity, 1 to draw it in grays, the clip.
layout(location = 3) in vec4 a_params;

layout(location = 0) flat out vec4 v_dest;
layout(location = 1) flat out vec4 v_tile;
layout(location = 2) flat out vec4 v_radii;
layout(location = 3) flat out vec4 v_params;

void main() {
    int clip = int(a_params.z);
    gl_Position = quad_vertex(a_dest, clip);
    v_dest = a_dest;
    v_tile = a_tile;
    v_radii = a_radii;
    v_params = vec4(a_params.xy, float(clip_for(a_dest, clip)), a_params.w);
}
