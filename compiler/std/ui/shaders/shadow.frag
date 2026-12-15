#version 450
#extension GL_GOOGLE_include_directive : require
#include "common.glsl"

layout(location = 0) flat in vec4 v_bounds;
layout(location = 1) flat in vec4 v_radii;
layout(location = 2) flat in vec4 v_color;
layout(location = 3) flat in float v_sigma;
layout(location = 4) flat in int v_clip;
layout(location = 5) flat in int v_inset;
layout(location = 6) flat in vec4 v_box;
layout(location = 7) flat in vec4 v_box_radii;

layout(location = 0) out vec4 out_color;

const float PI = 3.14159265358979;

// The error function, to a few thousandths (Abramowitz and Stegun 7.1.27).
vec2 erf2(vec2 x) {
    vec2 s = sign(x);
    vec2 a = abs(x);
    vec2 t = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    t *= t;
    return s - s / (t * t);
}

float gaussian(float x, float sigma) {
    return exp(-(x * x) / (2.0 * sigma * sigma)) / (sqrt(2.0 * PI) * sigma);
}

// The blurred rounded rectangle along a row: the integral of the Gaussian over the row's
// part inside the shape, in closed form.
float blur_along_x(float x, float y, float sigma, float corner, vec2 half_size) {
    float delta = min(half_size.y - corner - abs(y), 0.0);
    float curved = half_size.x - corner + sqrt(max(0.0, corner * corner - delta * delta));
    vec2 integral = 0.5 + 0.5 * erf2((x + vec2(-curved, curved)) * (sqrt(0.5) / sigma));
    return integral.y - integral.x;
}

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 half_size = v_bounds.zw * 0.5;
    vec2 point = p - (v_bounds.xy + half_size);
    float corner = point.x > 0.0 ? (point.y > 0.0 ? v_radii.z : v_radii.y) : (point.y > 0.0 ? v_radii.w : v_radii.x);
    corner = min(corner, min(half_size.x, half_size.y));
    // The Gaussian across the rows, by a few samples: the shape changes slowly with y.
    float low = point.y - half_size.y;
    float high = point.y + half_size.y;
    float start = clamp(-3.0 * v_sigma, low, high);
    float end = clamp(3.0 * v_sigma, low, high);
    float step_y = (end - start) / 4.0;
    float y = start + step_y * 0.5;
    float alpha = 0.0;
    for (int i = 0; i < 4; i++) {
        alpha += blur_along_x(point.x, point.y - y, v_sigma, corner, half_size) * gaussian(y, v_sigma) * step_y;
        y += step_y;
    }
    if (v_inset == 1) {
        // Inside the box, everywhere the hole does not reach.
        alpha = (1.0 - clamp(alpha, 0.0, 1.0)) * coverage(sd_rounded(p, v_box, v_box_radii));
    }
    out_color = v_color * alpha * clip_coverage(v_clip, p);
}
