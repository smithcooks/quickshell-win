// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Cave Abode desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time (the paper grain is a fixed pattern).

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

float grain(float2 p)
{
    return frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715))));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float4 c = tex.Sample(linearSampler, input.texCoord);
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));

    // Ink and paper: colour fades towards a ramp from ink to warm paper,
    // tinged with the wallpaper's tertiary colour (accent2).
    float3 ink = float3(0.05, 0.055, 0.07);
    float3 paper = lerp(float3(0.93, 0.89, 0.8), accent2.rgb, 0.15);
    c.rgb = lerp(c.rgb, lerp(ink, paper, lum), 0.12 * strength + 0.18 * strong_flag);

    // Paper grain when strong.
    c.rgb += (grain(floor(input.position.xy)) - 0.5) * 0.03 * strong_flag;

    // Ink gathering at the edges.
    float2 d = input.texCoord - 0.5;
    float r = length(d * float2(1.0, 1.15));
    c.rgb *= 1.0 - smoothstep(0.45, 0.95, r) * 0.2 * strength;

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
