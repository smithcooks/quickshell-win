// SPDX-License-Identifier: GPL-3.0-or-later
// Broadsheet: the wallpaper printed in the morning paper. Four inks (cyan,
// magenta, yellow, black) laid down as halftone dots, each on its own
// screen angle so they fall into rosettes, soaked into grey-cream newsprint
// with its fibres and a little ink spread; the fold across the middle of the
// page. `press` (0..1) runs the press: the dots grow from blank paper. Opaque.

cbuffer Uniforms : register(b0)
{
    float4 paperColor; // opaque
    float itemWidth;
    float itemHeight;
    float press;       // 0..1
    float cell;        // halftone cell, px
    float fold;        // 0..1 the crease across the middle
    float opacity;
    float2 _pad0;
};

Texture2D source : register(t0);
SamplerState linearSampler : register(s0);

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

float hash(float2 p)
{
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float noise(float2 p)
{
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(hash(i), hash(i + float2(1.0, 0.0)), u.x),
                lerp(hash(i + float2(0.0, 1.0)), hash(i + float2(1.0, 1.0)), u.x), u.y);
}

float4 cmyk(float3 c)
{
    float k = 1.0 - max(max(c.r, c.g), c.b);
    float d = max(1.0 - k, 0.0001);
    return float4((1.0 - c.r - k) / d, (1.0 - c.g - k) / d, (1.0 - c.b - k) / d, k);
}

float2 rot2(float2 v, float a)
{
    float ca = cos(a);
    float sa = sin(a);
    return float2(ca * v.x - sa * v.y, sa * v.x + ca * v.y);
}

// Coverage (0..1) of one ink at `px` on a screen turned by `a`.
float halftoneScreen(float2 px, float a, float amount)
{
    float2 q = rot2(px, a) * (6.2831853 / cell);
    float spot = 0.5 + 0.25 * (cos(q.x) + cos(q.y));
    float t = 1.0 - clamp(amount * press * (1.04 + 0.08 * (noise(px * 0.21) - 0.5)), 0.0, 1.0);
    float w = max(fwidth(spot) * 0.75, 0.001);
    return smoothstep(t - w, t + w, spot) * step(0.015, amount);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 uv = input.texCoord;
    float2 px = uv * res;

    // Newsprint: grey-cream, uneven, with short fibres.
    float3 paper = paperColor.rgb;
    paper *= 0.97 + 0.03 * noise(px / 60.0) + 0.02 * (noise(px / 7.0) - 0.5);
    float fibre = smoothstep(0.04, 0.0, abs(noise(float2(px.x / 90.0, px.y / 3.0)) - 0.5)) * noise(px / 20.0);
    paper *= 1.0 - fibre * 0.05;

    // The inks: cyan 15, magenta 75, yellow 0, black 45.
    float4 ink = cmyk(source.Sample(linearSampler, uv).rgb);
    float c = halftoneScreen(px, 0.2618, ink.x);
    float m = halftoneScreen(px, 1.309, ink.y);
    float y = halftoneScreen(px, 0.0, ink.z);
    float k = halftoneScreen(px, 0.7854, ink.w);
    float3 col = paper;
    col *= lerp(float3(1.0, 1.0, 1.0), float3(0.1, 0.66, 0.9), c * 0.92);
    col *= lerp(float3(1.0, 1.0, 1.0), float3(0.93, 0.18, 0.55), m * 0.9);
    col *= lerp(float3(1.0, 1.0, 1.0), float3(1.0, 0.92, 0.18), y * 0.9);
    col *= lerp(float3(1.0, 1.0, 1.0), float3(0.12, 0.11, 0.1), k * 0.94);

    // The fold: a soft valley across the middle of the page.
    float dy = (px.y - res.y * 0.5) / res.y;
    col *= 1.0 - fold * (exp(-abs(dy) * 180.0) * 0.1 - exp(-abs(dy - 0.006) * 260.0) * 0.04);

    return float4(col, 1.0) * opacity;
}
