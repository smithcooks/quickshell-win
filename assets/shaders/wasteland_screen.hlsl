// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Wasteland desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time (the grit is a fixed pattern).

cbuffer Uniforms : register(b0)
{
    float4 accent;
    float4 accent2;    // hazard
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
    float3 hazard = accent2.rgb;

    // Bleach bypass: the picture overlaid with its own greys, so colour
    // drains and contrast bites.
    float3 g = float3(lum, lum, lum);
    float3 over = lerp(2.0 * c.rgb * g, 1.0 - 2.0 * (1.0 - c.rgb) * (1.0 - g), step(0.5, g));
    c.rgb = lerp(c.rgb, over, 0.3 * strength + 0.25 * strong_flag);
    c.rgb = lerp(c.rgb, g, 0.1 * strength + 0.12 * strong_flag);

    // Dust in the light: amber highlights, brown instead of black.
    c.rgb = lerp(c.rgb, c.rgb * (0.6 + 0.45 * hazard), smoothstep(0.5, 1.0, lum) * 0.12 * strength);
    c.rgb += float3(0.045, 0.03, 0.015) * (1.0 - smoothstep(0.0, 0.35, lum)) * strength;

    // Strong: a rust-orange cast over everything.
    c.rgb *= lerp(float3(1.0, 1.0, 1.0), float3(1.06, 0.93, 0.78), strong_flag * 0.8);

    // Grit, and the edges darkened.
    float2 d = input.texCoord - 0.5;
    float r = length(d * float2(1.0, 1.12));
    c.rgb *= 1.0 - smoothstep(0.45, 0.95, r) * (0.14 * strength + 0.1 * strong_flag);
    c.rgb += (grain(floor(input.position.xy)) - 0.5) * (0.022 + 0.03 * strong_flag);

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
