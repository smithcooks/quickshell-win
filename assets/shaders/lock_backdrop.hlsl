// SPDX-License-Identifier: GPL-3.0-or-later
// Static lock screen backdrop, drawn over the blurred wallpaper: a darkening
// tint, a vignette, a centred dot grid and faint scanlines. Everything is a
// pure function of position, so it only costs a quad on frames that are drawn
// anyway and never forces extra ones.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 tintColor;  // opaque
    float4 dotColor;   // opaque
    float itemWidth;
    float itemHeight;
    float gridSize;    // px between dots
    float dotAlpha;
    float scanAlpha;
    float tintAlpha;
    float vignette;    // 0..1
    float opacity;
};

struct PSInput
{
    float4 pos : SV_POSITION;
    float2 uv : TEXCOORD0;
};

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
}

float2 glsl_mod2(float2 x, float y)
{
    return x - y * floor(x / y);
}

// Premultiplied `over` of a flat colour with coverage a.
float4 over(float4 dst, float3 rgb, float a)
{
    return float4(rgb * a + dst.rgb * (1.0 - a), a + dst.a * (1.0 - a));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 px = input.uv * res;

    float4 col = float4(tintColor.rgb * tintAlpha, tintAlpha);

    // Vignette, aspect corrected so it stays round on wide screens.
    float2 uv = input.uv - 0.5;
    uv.x *= res.x / max(res.y, 1.0);
    float v = smoothstep(0.32, 1.0, length(uv)) * vignette;
    col = over(col, float3(0.0, 0.0, 0.0), v);

    // Scanlines: one dark row every 3 px.
    float scan = step(2.0, glsl_mod(px.y, 3.0)) * scanAlpha;
    col = over(col, float3(0.0, 0.0, 0.0), scan);

    // Dot grid centred on the screen, fading out towards the edges.
    float gs = max(gridSize, 1e-4);
    float2 g = glsl_mod2(px - res * 0.5, gs) - gs * 0.5;
    float dotMask = 1.0 - smoothstep(0.55, 1.35, length(g));
    float fade = 1.0 - smoothstep(0.25, 0.85, length(uv));
    col = over(col, dotColor.rgb, dotMask * dotAlpha * fade);

    return col * opacity;
}
