// SPDX-License-Identifier: GPL-3.0-or-later
// The desktop at nightfall behind the "Portcullis" lock screen's gate
// (modules/lock/themes/siege/SiegeSurface.qml): as `night` runs 0 -> 1 the
// capture darkens to a moonlit blue, the torches on the jambs throw a warm
// light across what's near them, and the corners sink into the dark. At 0
// it is the capture exactly. No time in it: it's drawn again only while
// `night` or `light` changes.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 moonColor;
    float4 fireColor;
    float2 torchA;     // px
    float2 torchB;
    float itemWidth;
    float itemHeight;
    float night;
    float light;       // how bright the torches burn (a grant flares them)
    float reach;       // px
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

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 uv = input.uv;
    float4 c = sourceTex.Sample(linearSampler, uv);
    float2 px = uv * float2(itemWidth, itemHeight);
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));

    float3 n = lerp(c.rgb, float3(lum, lum, lum) * moonColor.rgb * 1.1, 0.62) * 0.38;
    float safeReach = max(reach, 1e-4);
    float da = length(px - torchA) / safeReach;
    float db = length(px - torchB) / safeReach;
    float warm = exp(-(da * da)) + exp(-(db * db));
    n += c.rgb * fireColor.rgb * warm * 0.55 * light;
    float2 d = uv - 0.5;
    n *= 1.0 - smoothstep(0.32, 0.9, length(d * float2(1.0, 1.25))) * 0.6;

    return float4(lerp(c.rgb, n, clamp(night, 0.0, 1.0)), 1.0) * opacity;
}
