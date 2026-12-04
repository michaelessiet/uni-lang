#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"
#include "vertex.glsl"

// A quad over the rectangle `p0`, for the passes that read another surface: copies, blurs,
// layers and backdrops.
void main() {
    gl_Position = to_ndc(pc.p0.xy + unit_corner() * pc.p0.zw);
}
