// SPDX-License-Identifier: GPL-3.0-or-later
// The grabbed desktop graded into a power menu scene's setting
// (modules/power): drained of colour, darkened and given more or less
// contrast, mapped onto a duotone (its darks to one colour, its lights to
// another: a noir split-tone, dusk, lamplight), washed with a tint, and
// finished with a vignette, scanlines and grain. `amount` takes it there
// from the desktop as it was (0). Opaque.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 shadowColor; // the duotone's darks
    float4 lightColor;  // and lights
    float4 tintColor;
    float itemWidth;
    float itemHeight;
    float amount;      // 0..1
    float saturation;  // colour kept, 0..1
    float brightness;  // multiplier
    float contrast;    // 1 = as is
    float duo;         // 0..1 how far onto the duotone
    float tint;        // 0..1
    float vignette;    // 0..1
    float scan;        // 0..1 scanline strength
    float scanPx;      // px from one scanline to the next
    float grain;       // 0..1
    float time;        // seconds (moves the grain)
    float opacity;
    float _pad0;
    float _pad1;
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
    float2 res = float2(itemWidth, itemHeight);
    float2 uv = input.uv;
    float2 px = uv * res;
    float3 src = sourceTex.Sample(linearSampler, uv).rgb;

    float lum = dot(src, float3(0.299, 0.587, 0.114));
    float3 col = lerp(float3(lum, lum, lum), src, saturation);
    col = (col - 0.5) * contrast + 0.5;
    col = max(col, float3(0.0, 0.0, 0.0)) * brightness;
    float3 duotone = lerp(shadowColor.rgb, lightColor.rgb, smoothstep(0.0, 1.0, lum));
    col = lerp(col, duotone * brightness, duo);
    col = lerp(col, tintColor.rgb, tint);

    float2 c = uv - 0.5;
    c.x *= res.x / max(res.y, 1.0);
    col *= 1.0 - vignette * smoothstep(0.3, 1.05, length(c));

    if (scan > 0.0)
    {
        float s = 0.5 + 0.5 * cos(px.y * 6.2831853 / max(1.0, scanPx));
        col *= 1.0 - scan * 0.55 * s;
    }
    if (grain > 0.0)
    {
        col += (hash(floor(px) + frac(time * 7.3) * 91.0) - 0.5) * grain * 0.09;
    }

    return float4(lerp(src, col, amount), 1.0) * opacity;
}
