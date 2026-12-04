#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"

layout(location = 0) flat in vec4 v_bounds;
layout(location = 1) flat in vec4 v_color;
layout(location = 2) flat in vec4 v_params;

layout(location = 0) out vec4 out_color;

const float PI = 3.14159265358979;

void main() {
    vec2 p = gl_FragCoord.xy;
    float alpha = rect_coverage(p, v_bounds);
    if (v_params.y > 0.5) {
        // A sine wave along the box, `thickness` thick, by the distance to the curve.
        float thickness = max(v_params.x, 1.0);
        float half_thickness = thickness * 0.5;
        vec2 st = (p - v_bounds.xy) / v_bounds.w - vec2(0.0, 0.5);
        float frequency = PI * (3.0 * thickness) / 8.0;
        float amplitude = 1.0 / (2.0 * thickness);
        float sine = sin(st.x * frequency) * amplitude;
        float slope = cos(st.x * frequency) * amplitude * frequency;
        float distance = (st.y - sine) / sqrt(1.0 + slope * slope) * v_bounds.w;
        alpha *= clamp(0.5 - max(-(distance + half_thickness), distance - half_thickness), 0.0, 1.0);
    }
    out_color = v_color * alpha * clip_coverage(int(v_params.z), p);
}
