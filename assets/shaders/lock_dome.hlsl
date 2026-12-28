// SPDX-License-Identifier: GPL-3.0-or-later
// The "Astrolabe" lock's way in and out (modules/lock/themes/observatory):
// night falls on the desktop, darkening from the top with stars pricking out
// in its shadows, then the picture parts down the middle like the shutters
// of an observatory's dome, each half sliding away with a brass edge and
// the shadow of its thickness, showing the sky behind. Run backwards on the
// way out. At `progress` 0 it is exactly the desktop; at 1, transparent.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 nightColor;
    float4 brassColor;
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
    float2 duvdx = ddx(uv);
    float2 duvdy = ddy(uv);
    float2 res = float2(max(itemWidth, 1.0), max(itemHeight, 1.0));
    float p = clamp(progress, 0.0, 1.0);
    float dusk = smoothstep(0.0, 0.5, p);
    float open = smoothstep(0.38, 1.0, p);

    // The shutters: each half slides away from the middle.
    float gap = open * 0.56;
    float side = uv.x < 0.5 ? -1.0 : 1.0;
    float inSlit = step(abs(uv.x - 0.5), gap) * step(1e-4, gap);
    float2 suv = float2(clamp(uv.x - side * gap, 0.0, 1.0), uv.y);
    float4 c = sourceTex.SampleGrad(linearSampler, suv, duvdx, duvdy);

    // Night falling from the top.
    float t = clamp(dusk * 1.5 - suv.y * 0.5, 0.0, 1.0);
    float lum = dot(c.rgb, float3(0.299, 0.587, 0.114));
    float3 col = lerp(c.rgb, c.rgb * 0.26 + nightColor.rgb * 0.5, t * 0.85);
    // Stars in its shadows, fixed to the picture as it slides.
    float2 g = suv * res / 7.0;
    float2 cell = floor(g);
    float s = step(0.985, hash(cell)) * smoothstep(0.45, 0.0, length(frac(g) - 0.5));
    col += float3(1.0, 0.96, 0.86) * s * t * (1.0 - smoothstep(0.2, 0.6, lum)) * 0.9;

    // As they roll round the dome the shutters turn from us and darken, and
    // their inner edges show a brass rim and the shadow of their thickness.
    float fromEdge = abs(abs(uv.x - 0.5) - gap) * res.x;
    float running = step(0.001, open) * (1.0 - inSlit);
    float shade = exp(-fromEdge / 60.0) * 0.55 * running;
    col *= 1.0 - open * 0.4;
    col *= 1.0 - shade;
    float rim = (1.0 - smoothstep(4.0, 6.0, fromEdge)) * running;
    col = lerp(col, brassColor.rgb * (0.8 + 0.3 * sin(uv.y * 80.0) * 0.3), rim);

    float alpha = 1.0 - inSlit;
    return float4(col * alpha, alpha) * opacity;
}
