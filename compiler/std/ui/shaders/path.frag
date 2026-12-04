#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"

layout(location = 0) in vec4 v_color;
layout(location = 1) flat in int v_clip;

layout(location = 0) out vec4 out_color;

void main() {
    out_color = v_color * clip_coverage(v_clip, gl_FragCoord.xy);
}
