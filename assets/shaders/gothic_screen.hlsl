// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Cathedral desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time (the grain is a fixed pattern).

cbuffer Uniforms : register(b0)
{
    float4 accent;     // glassA
    float4 accent2;    // glassB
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

float grain(float2 p)
{
    return frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715))));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float4 c = tex.Sample(linearSampler, input.texCoord);
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));
    float3 glassA = accent.rgb;
    float3 glassB = accent2.rgb;

    // Candlelight in the highlights, cool stone in the shadows.
    c.rgb = lerp(c.rgb, c.rgb * float3(1.06, 0.97, 0.84), smoothstep(0.45, 1.0, lum) * 0.35 * strength);
    c.rgb = lerp(c.rgb, c.rgb * float3(0.9, 0.95, 1.06), (1.0 - smoothstep(0.0, 0.4, lum)) * 0.4 * strength);

    // Strong: the nave at dusk, darker, the windows' light pooling in the
    // midtones (one glass) and the shadows (the other).
    float gammaVal = 1.0 + 0.18 * strong_flag;
    c.rgb = c.rgb > 0.0
        ? pow(abs(c.rgb), float3(gammaVal, gammaVal, gammaVal))
        : float3(0.0, 0.0, 0.0);
    float mid = 1.0 - abs(lum - 0.5) * 2.0;
    c.rgb = lerp(c.rgb, c.rgb * (0.7 + 0.5 * glassA), mid * 0.12 * strong_flag);
    c.rgb += glassB * (1.0 - smoothstep(0.0, 0.3, lum)) * 0.035 * strong_flag;

    // The aisles' shadow.
    float2 d = input.texCoord - 0.5;
    float r = length(d * float2(1.0, 1.15));
    c.rgb *= 1.0 - smoothstep(0.42, 0.95, r) * (0.2 * strength + 0.1 * strong_flag);
    c.rgb += (grain(floor(input.position.xy)) - 0.5) * 0.025 * strong_flag;

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
