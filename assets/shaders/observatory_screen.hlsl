// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Observatory desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time (the hatching is a fixed pattern).

cbuffer Uniforms : register(b0)
{
    float4 accent;     // brass
    float4 accent2;    // enamel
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

float grain(float2 p)
{
    return frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715))));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float4 c = tex.Sample(linearSampler, input.texCoord);
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));
    float3 brass = accent.rgb;
    float3 enamel = accent2.rgb;

    // Nightfall under the dome: the shadows cool towards the sky's enamel,
    // the highlights warm as if by lamplight.
    float3 night = enamel / max(max(enamel.r, max(enamel.g, enamel.b)), 0.2);
    float shade = 1.0 - smoothstep(0.0, 0.45, lum);
    float high = smoothstep(0.5, 1.0, lum);
    c.rgb = lerp(c.rgb, c.rgb * (0.72 + 0.34 * night), shade * 0.3 * strength);
    c.rgb = lerp(c.rgb, c.rgb * float3(1.07, 0.99, 0.86), high * 0.28 * strength);

    // Strong: an old copperplate: the colour faded towards ink and warm
    // paper, and a fine engraver's hatching in the shadows, crossed in the
    // deepest of them.
    float3 ink = float3(0.1, 0.1, 0.13);
    float3 paper = lerp(float3(0.93, 0.88, 0.76), brass, 0.12);
    float3 plate = lerp(ink, paper, smoothstep(0.02, 0.95, lum));
    c.rgb = lerp(c.rgb, plate, 0.42 * strong_flag);
    float2 fc = floor(input.position.xy);
    float hatchA = step(1.5, glsl_mod(fc.x + fc.y, 4.0));
    float hatchB = step(1.5, glsl_mod(fc.x - fc.y, 4.0));
    float hatch = hatchA * (1.0 - smoothstep(0.15, 0.4, lum)) + hatchB * (1.0 - smoothstep(0.05, 0.2, lum));
    c.rgb *= 1.0 - hatch * 0.1 * strong_flag;

    // The dome's shadow round the edges, and a little grain.
    float2 d = input.texCoord - 0.5;
    float r = length(d * float2(1.0, 1.1));
    c.rgb *= 1.0 - smoothstep(0.42, 0.95, r) * (0.16 * strength + 0.08 * strong_flag);
    c.rgb += (grain(fc) - 0.5) * (0.01 + 0.02 * strong_flag);

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
