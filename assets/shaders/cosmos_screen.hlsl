// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Astral desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time.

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

float4 PSMain(PSInput input) : SV_TARGET
{
    float4 c = tex.Sample(linearSampler, input.texCoord);
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));

    // A little more colour.
    c.rgb = lerp(float3(lum, lum, lum), c.rgb, 1.0 + 0.08 * strength);

    // Deep-space shadows: the darkest tones take on a nebula blend of the two
    // accents across the screen.
    float shadow = 1.0 - smoothstep(0.0, 0.3, lum);
    c.rgb += lerp(accent.rgb, accent2.rgb, input.texCoord.x) * 0.035 * strength * shadow;

    // Deep vignette.
    float2 d = input.texCoord - 0.5;
    float r = length(d * float2(1.0, 1.1));
    c.rgb *= 1.0 - smoothstep(0.45, 0.95, r) * 0.2 * strength;

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
