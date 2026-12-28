// SPDX-License-Identifier: GPL-3.0-or-later
// The "Bathysphere" lock's way in and out (modules/lock/themes/abyss): the
// desktop floods. The water rises from the bottom under a rippling
// meniscus, the picture beneath it swimming and losing its reds to the sea,
// bubbles on the way up; then everything sinks into the dark and the water
// becomes the view from the porthole. Run backwards, the sea drains away
// down the screen. At `progress` 0 it is exactly the desktop; at 1,
// transparent.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 waterColor;
    float4 glowColor;
    float itemWidth;
    float itemHeight;
    float progress;
    float opacity;
};

Texture2D sourceTex : register(t0);
SamplerState linearSampler : register(s0);

struct PSInput
{
    float4 pos : SV_POSITION;
    float2 uv : TEXCOORD0;
};

float hash(float2 p)
{
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 uv = input.uv;
    float2 res = float2(max(itemWidth, 1.0), max(itemHeight, 1.0));
    float p = clamp(progress, 0.0, 1.0);
    float px = 1.0 / res.y;
    float rise = smoothstep(0.0, 0.7, p);
    float sink = smoothstep(0.45, 1.0, p);
    float running = step(0.001, p);

    // The waterline.
    float level = 1.04 - rise * 1.12;
    float surf = level + 0.012 * sin(uv.x * 16.0 + p * 18.0) + 0.006 * sin(uv.x * 41.0 - p * 27.0);
    float under = smoothstep(surf - px, surf + px, uv.y);

    // Beneath it the picture swims and the sea takes its colour.
    float2 swim = float2(sin(uv.y * 34.0 + p * 22.0), cos(uv.x * 27.0 + p * 17.0)) * 0.006 * under * running;
    float4 c = sourceTex.Sample(linearSampler, clamp(uv + swim, 0.0, 1.0));
    float depth = max(0.0, uv.y - surf) * 1.5 + sink * 2.6;
    float3 through = exp(-float3(0.6, 0.18, 0.1) * depth * 1.6);
    float3 wet = c.rgb * through * (1.0 - sink * 0.85)
               + waterColor.rgb * (1.0 - exp(-depth * 0.9)) * (1.0 - sink * 0.55);
    float3 col = lerp(c.rgb, wet, under);

    // The meniscus, bright while it climbs.
    float meniscus = exp(-abs(uv.y - surf) / (2.5 * px)) * running * (1.0 - sink);
    col = lerp(col, float3(0.86, 1.0, 1.0), meniscus * 0.6);

    // Bubbles just under it, rising.
    float2 g = float2(uv.x * res.x / res.y, uv.y) * 30.0 + float2(0.0, p * 9.0);
    float2 f = frac(g) - 0.5;
    float bub = step(0.92, hash(floor(g))) * smoothstep(0.05, 0.0, abs(length(f) - 0.2));
    col += lerp(glowColor.rgb, float3(1.0, 1.0, 1.0), 0.5) * bub * under * smoothstep(0.3, 0.0, uv.y - surf) * 0.45 * running;

    // At the end the water becomes the scene behind.
    float alpha = 1.0 - smoothstep(0.78, 1.0, p);
    return float4(col * alpha, alpha) * opacity;
}
