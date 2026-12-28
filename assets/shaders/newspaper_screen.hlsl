// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Broadsheet desktop theme, ported to HLSL Shader Model 5.0.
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
    float3 paper = float3(0.925, 0.905, 0.855);
    float3 ink = float3(0.106, 0.102, 0.09);

    // Newsprint: softened colour, grey-cream paper in the highlights.
    c.rgb = lerp(c.rgb, float3(lum, lum, lum), 0.28 * strength);
    c.rgb = lerp(c.rgb, c.rgb * paper, smoothstep(0.4, 1.0, lum) * 0.5 * strength);

    // Strong: yesterday's paper, black ink on newsprint with the shadows
    // crushed a little, as cheap ink does.
    float t = smoothstep(0.06, 0.94, lum);
    c.rgb = lerp(c.rgb, lerp(ink, paper, t), 0.85 * strong_flag);

    // The paper: an uneven tone and a grain.
    c.rgb *= 1.0 - (noise(input.position.xy / 70.0) - 0.5) * (0.02 + 0.03 * strong_flag);
    c.rgb += (grain(floor(input.position.xy)) - 0.5) * (0.02 + 0.025 * strong_flag);

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
