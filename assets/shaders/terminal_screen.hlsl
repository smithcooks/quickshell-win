// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Mainframe desktop theme, ported to HLSL Shader Model 5.0.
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

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float4 c = tex.Sample(linearSampler, input.texCoord);
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));

    // Phosphor: the shadows (and, when strong, the whole picture) lean
    // towards a monochrome ramp in the accent colour.
    float3 phosphor = accent.rgb * (0.3 + 0.9 * lum);
    float tint = 0.06 * strength * (1.0 - smoothstep(0.0, 0.35, lum)) + 0.12 * strong_flag;
    c.rgb = lerp(c.rgb, phosphor, tint);

    // Scanlines: every third pixel row slightly darker, every other when strong.
    float row = strong_flag > 0.5 ? step(1.0, glsl_mod(input.position.y, 2.0)) : step(2.0, glsl_mod(input.position.y, 3.0));
    c.rgb *= 1.0 - (0.05 + 0.04 * strong_flag) * row;

    // Tube vignette.
    float2 d = input.texCoord - 0.5;
    float r = length(d * float2(1.0, 1.15));
    c.rgb *= 1.0 - smoothstep(0.5, 0.95, r) * (0.12 + 0.16 * strong_flag);

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
