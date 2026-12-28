// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Wabi-sabi desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time (grain and paper are fixed patterns).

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

float hash(float2 p)
{
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float noise(float2 p)
{
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(hash(i), hash(i + float2(1.0, 0.0)), u.x),
                lerp(hash(i + float2(0.0, 1.0)), hash(i + float2(1.0, 1.0)), u.x), u.y);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float4 c = tex.Sample(linearSampler, input.texCoord);
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));

    // Faded colour, like a print that has seen some sun.
    c.rgb = lerp(c.rgb, float3(lum, lum, lum), 0.12 * strength + 0.1 * strong_flag);

    // Warm paper in the highlights, warm sumi instead of black.
    c.rgb = lerp(c.rgb, c.rgb * float3(1.0, 0.95, 0.86), smoothstep(0.35, 1.0, lum) * 0.3 * strength);
    c.rgb += float3(0.05, 0.04, 0.03) * (1.0 - smoothstep(0.0, 0.3, lum)) * strength;

    // Strong: the uneven tone of old handmade paper, and a trace of the
    // theme's muted accent in the midtones.
    float blot = noise(input.position.xy / 90.0) * 0.6 + noise(input.position.xy / 23.0) * 0.4;
    c.rgb *= 1.0 - (blot - 0.5) * 0.05 * strong_flag;
    c.rgb = lerp(c.rgb, c.rgb * (0.75 + 0.35 * accent.rgb), strong_flag * 0.1 * (1.0 - abs(lum - 0.5) * 2.0));

    // Paper grain.
    c.rgb += (grain(floor(input.position.xy)) - 0.5) * (0.02 + 0.02 * strong_flag);

    // Edges aged to brown rather than darkened to black.
    float2 d = input.texCoord - 0.5;
    float r = length(d * float2(1.0, 1.1));
    c.rgb = lerp(c.rgb, c.rgb * float3(0.84, 0.75, 0.62), smoothstep(0.55, 1.0, r) * 0.3 * strength);

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
