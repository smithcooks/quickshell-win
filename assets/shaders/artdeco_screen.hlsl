// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Art Deco desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time (the grain is a fixed pattern).

cbuffer Uniforms : register(b0)
{
    float4 accent;     // gold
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

float grain(float2 p)
{
    return frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715))));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float4 c = tex.Sample(linearSampler, input.texCoord);
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));
    float3 gold = accent.rgb;

    // Lacquer: a gentle S-curve deepens the blacks.
    float3 s = c.rgb * c.rgb * (3.0 - 2.0 * c.rgb);
    c.rgb = lerp(c.rgb, s, 0.22 * strength);

    // Gilt: a gold sheen in the highlights.
    c.rgb = lerp(c.rgb, c.rgb * (0.55 + 0.6 * gold), smoothstep(0.55, 1.0, lum) * 0.12 * strength);

    // Strong: a black-and-gold poster, colour drained towards a ramp from
    // lacquer through gold to ivory.
    float3 lacquer = float3(0.05, 0.04, 0.03);
    float3 ivory = float3(0.96, 0.92, 0.82);
    float3 ramp = lum < 0.55
        ? lerp(lacquer, gold * 0.85, lum / 0.55)
        : lerp(gold * 0.85, ivory, (lum - 0.55) / 0.45);
    c.rgb = lerp(c.rgb, ramp, 0.5 * strong_flag);

    // A soft vignette, and a fine grain when strong.
    float2 d = input.texCoord - 0.5;
    float r = length(d * float2(1.0, 1.1));
    c.rgb *= 1.0 - smoothstep(0.5, 0.95, r) * 0.18 * strength;
    c.rgb += (grain(floor(input.position.xy)) - 0.5) * 0.025 * strong_flag;

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
