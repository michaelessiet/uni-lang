#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"

layout(location = 0) flat in vec4 v_bounds;
layout(location = 1) flat in vec4 v_radii;
layout(location = 2) flat in vec4 v_geometry;
layout(location = 3) flat in ivec4 v_params;
layout(location = 4) flat in vec4 v_stops0;
layout(location = 5) flat in vec4 v_stops1;
layout(location = 6) flat in vec4 v_color0;
layout(location = 7) flat in vec4 v_color1;
layout(location = 8) flat in vec4 v_color2;
layout(location = 9) flat in vec4 v_color3;
layout(location = 10) flat in vec4 v_color4;
layout(location = 11) flat in vec4 v_color5;
layout(location = 12) flat in vec4 v_color6;
layout(location = 13) flat in vec4 v_color7;

layout(location = 0) out vec4 out_color;

void main() {
    vec2 p = gl_FragCoord.xy;
    float shape = coverage(sd_rounded(p, v_bounds, v_radii)) * clip_coverage(v_params.x, p);
    // How far along the gradient the pixel is, from 0 at the first colour to 1 at the last.
    float t;
    if (v_params.y == 0) {
        vec2 d = v_geometry.zw - v_geometry.xy;
        t = dot(p - v_geometry.xy, d) / max(dot(d, d), 0.000001);
    } else {
        t = length((p - v_geometry.xy) / max(v_geometry.zw, vec2(0.000001)));
    }
    t = clamp(t, 0.0, 1.0);
    float stops[8] = float[8](v_stops0.x, v_stops0.y, v_stops0.z, v_stops0.w, v_stops1.x, v_stops1.y, v_stops1.z, v_stops1.w);
    vec4 colors[8] = vec4[8](v_color0, v_color1, v_color2, v_color3, v_color4, v_color5, v_color6, v_color7);
    // Between the two colours around it, mixed as premultiplied colours are.
    vec4 color = colors[0];
    for (int i = 1; i < 8; i++) {
        if (i >= v_params.z) {
            break;
        }
        float a = stops[i - 1];
        float b = stops[i];
        if (t > a) {
            color = b > a ? mix(colors[i - 1], colors[i], clamp((t - a) / (b - a), 0.0, 1.0)) : colors[i];
        }
    }
    // Half a level of noise, so that a gentle gradient shows no bands.
    float noise = fract(52.9829189 * fract(dot(p, vec2(0.06711056, 0.00583715)))) - 0.5;
    color = clamp(color + vec4(vec3(noise / 255.0), 0.0) * color.a, vec4(0.0), vec4(color.a, color.a, color.a, 1.0));
    out_color = color * shape;
}
