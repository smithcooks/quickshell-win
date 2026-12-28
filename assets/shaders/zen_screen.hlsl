// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Still desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time (the grain is a fixed pattern).

cbuffer Uniforms : register(b0)
{
    float4 accent;
    float4 accent2;
    float strength;
    float strong_flag;
    float scanlines;
    float _pad0;
};

Texture2D tex : register(t0);
SamplerState linearSampler : register(s0);

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

// Interleaved gradient noise: a stable per-pixel pattern.
float grain(float2 p)
{
    return frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715))));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float4 c = tex.Sample(linearSampler, input.texCoord);
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));

    // Softer colour and slightly lifted, warm blacks.
    c.rgb = lerp(c.rgb, float3(lum, lum, lum), 0.1 * strength);
    c.rgb = c.rgb * (1.0 - 0.03 * strength) + 0.015 * strength * float3(1.0, 0.96, 0.9);

    // Warmer highlights when strong.
    c.rgb *= lerp(float3(1.0, 1.0, 1.0), float3(1.03, 1.0, 0.95), strong_flag * smoothstep(0.5, 1.0, lum));

    // Fine film grain.
    c.rgb += (grain(floor(input.position.xy)) - 0.5) * (0.018 + 0.017 * strong_flag);

    // A gentle vignette.
    float2 d = input.texCoord - 0.5;
    float r = length(d * float2(1.0, 1.1));
    c.rgb *= 1.0 - smoothstep(0.6, 1.0, r) * 0.1 * strength;

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
