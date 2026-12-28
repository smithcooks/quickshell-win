// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Devaloka desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time (the weave is a fixed pattern).

cbuffer Uniforms : register(b0)
{
    float4 accent;     // gold
    float4 accent2;    // pigment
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
    float3 gold = accent.rgb;
    float3 pigment = accent2.rgb;

    // Lamplight in the temple: marigold warmth in the highlights, the
    // shadows deepened towards lac red, a breath of the pigment in the
    // darkest of them.
    float shade = 1.0 - smoothstep(0.0, 0.45, lum);
    float high = smoothstep(0.5, 1.0, lum);
    c.rgb = lerp(c.rgb, c.rgb * float3(0.94, 0.8, 0.76), shade * 0.28 * strength);
    c.rgb += pigment * shade * shade * 0.014 * strength;
    float3 lamp = lerp(float3(1.08, 0.98, 0.84), gold / max(max(gold.r, max(gold.g, gold.b)), 0.2), 0.25);
    c.rgb = lerp(c.rgb, c.rgb * lamp, high * 0.26 * strength);

    // Strong: an old pattachitra. The colour settles a third of the way
    // into the painters' pigments (lamp black, conch white, vermilion,
    // orpiment yellow, indigo, leaf green), the whites go to the cream of
    // the chalked cloth, and a fine weave runs through it all.
    static const float3 pal[6] = {
        float3(0.09, 0.07, 0.06), float3(0.93, 0.89, 0.8), float3(0.76, 0.2, 0.12),
        float3(0.88, 0.68, 0.2), float3(0.16, 0.2, 0.44), float3(0.2, 0.44, 0.3)
    };
    // Weighted by nearness, so neighbouring colours never part along a
    // hard edge.
    float3 settled = float3(0.0, 0.0, 0.0);
    float weight = 0.0;
    for (int i = 0; i < 6; i++)
    {
        float3 d = c.rgb - pal[i];
        float w = exp(-dot(d, d) * 12.0);
        settled += pal[i] * w;
        weight += w;
    }
    settled /= max(weight, 1e-5);
    c.rgb = lerp(c.rgb, settled, 0.32 * strong_flag);
    c.rgb = lerp(c.rgb, c.rgb * float3(0.99, 0.95, 0.86), high * 0.3 * strong_flag);
    float2 fc = floor(input.position.xy);
    float weave = step(1.5, glsl_mod(fc.x, 3.0)) * 0.5 + step(1.5, glsl_mod(fc.y, 3.0)) * 0.5;
    c.rgb *= 1.0 - (weave - 0.5) * 0.05 * strong_flag;

    // A soft vignette, darker at the edges of the cloth, and a little grain.
    float2 d = input.texCoord - 0.5;
    float r = length(d * float2(1.0, 1.15));
    c.rgb *= 1.0 - smoothstep(0.4, 0.95, r) * (0.15 * strength + 0.1 * strong_flag);
    c.rgb += (grain(fc) - 0.5) * (0.008 + 0.018 * strong_flag);

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
