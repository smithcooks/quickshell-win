// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Neon Noir desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time (the grain is a fixed pattern).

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

// Interleaved gradient noise: a stable per-pixel pattern.
float grain(float2 p)
{
    return frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715))));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 d = input.texCoord - 0.5;
    float r = length(d * float2(1.0, 1.1));

    // Chromatic aberration towards the edges only: red and blue part along
    // the radius (a pixel or so in the corners), the middle stays sharp.
    float4 c = tex.Sample(linearSampler, input.texCoord);
    float ca = smoothstep(0.34, 0.8, r) * (0.0006 + 0.0009 * strong_flag);
    if (ca > 0.0)
    {
        float2 dir = d / max(length(d), 0.0001);
        c.r = tex.SampleLevel(linearSampler, input.texCoord + dir * ca, 0.0).r;
        c.b = tex.SampleLevel(linearSampler, input.texCoord - dir * ca, 0.0).b;
    }

    // Noir bite: a touch more contrast.
    c.rgb = clamp((c.rgb - 0.5) * (1.0 + 0.05 * strength) + 0.5, 0.0, 1.0);

    // Neon split-toning: the second neon pools in the shadows, the first
    // tints the highlights.
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));
    c.rgb += accent2.rgb * (1.0 - smoothstep(0.0, 0.38, lum)) * 0.045 * strength;
    c.rgb = lerp(c.rgb, c.rgb * (0.6 + 0.5 * accent.rgb), smoothstep(0.55, 1.0, lum) * 0.06 * strength);

    // Noir vignette.
    c.rgb *= 1.0 - smoothstep(0.45, 0.95, r) * 0.2 * strength;

    // Neon grain when strong, leaning to one neon or the other per pixel.
    float g = grain(floor(input.position.xy)) - 0.5;
    c.rgb += lerp(accent2.rgb, accent.rgb, step(0.0, g)) * abs(g) * 0.06 * strong_flag;

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
