#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"
#include "vertex.glsl"

// A vertex of a path's triangles: its position, its coverage (0 on the outer edge of an
// antialiasing fringe, 1 inside) and the clip; then the path's colour.
layout(location = 0) in vec4 a_vertex;
layout(location = 1) in vec4 a_color;

layout(location = 0) out vec4 v_color;
layout(location = 1) flat out int v_clip;

void main() {
    gl_Position = to_ndc(a_vertex.xy);
    v_color = a_color * a_vertex.z;
    v_clip = int(a_vertex.w);
}
