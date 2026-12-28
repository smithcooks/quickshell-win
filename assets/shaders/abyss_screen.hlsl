// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Abyss desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time.

cbuffer Uniforms : register(b0)
{
    float4 accent;     // glow
    float4 accent2;    // lume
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

float4 PSMain(PSInput input) : SV_TARGET
{
    float4 c = tex.Sample(linearSampler, input.texCoord);
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));
    float3 lume = accent2.rgb;

    // Under water: red is the first light the sea takes, then some green.
    float3 through = exp(-float3(0.2, 0.05, 0.015) * (0.6 * strength + 1.6 * strong_flag));
    c.rgb *= through;
    // Cool, blue-green shadows, a breath of the lume's colour in the dark.
    float shade = 1.0 - smoothstep(0.0, 0.4, lum);
    c.rgb = lerp(c.rgb, c.rgb * float3(0.78, 1.0, 1.08), shade * 0.35 * strength);
    c.rgb += lume * shade * 0.012 * strength;

    // Strong: a veil of water over everything, the contrast softened.
    float3 water = float3(0.03, 0.16, 0.2);
    c.rgb = lerp(c.rgb, water + c.rgb * 0.85, 0.16 * strong_flag);
    float waterLum = dot(c.rgb, float3(0.3, 0.59, 0.11));
    c.rgb = lerp(c.rgb, float3(waterLum, waterLum, waterLum) * float3(0.8, 1.0, 1.05), 0.18 * strong_flag);

    // The rim, as round a porthole: round, not following the screen.
    float2 d = (input.texCoord - 0.5) * float2(1.6, 1.0);
    float r = length(d);
    c.rgb *= 1.0 - smoothstep(0.55, 1.05, r) * (0.2 * strength + 0.12 * strong_flag);

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
