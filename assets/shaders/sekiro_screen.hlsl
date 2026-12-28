// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Sekiro desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time.

cbuffer Uniforms : register(b0)
{
    float4 accent;     // blood
    float4 accent2;    // season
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

float3 hsv(float3 c)
{
    float4 K = float4(0.0, -1.0 / 3.0, 2.0 / 3.0, -1.0);
    float4 p = lerp(float4(c.bg, K.wz), float4(c.gb, K.xy), step(c.b, c.g));
    float4 q = lerp(float4(p.xyw, c.r), float4(c.r, p.yzx), step(p.x, c.r));
    float d = q.x - min(q.w, q.y);
    return float3(abs(q.z + (q.w - q.y) / (6.0 * d + 1e-10)), d / (q.x + 1e-10), q.x);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float4 c = tex.Sample(linearSampler, input.texCoord);
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));
    float3 blood = accent.rgb;

    // Ashina at dusk: a painter's grade. Colour settles a little, except
    // the reds and the oranges (maples, blood, fire), which keep burning;
    // the shadows go cool and blue-grey, the light warm, and the corners
    // darken.
    float3 h = hsv(c.rgb);
    float dr = min(h.x, 1.0 - h.x);
    float warm = (1.0 - smoothstep(0.06, 0.12, dr)) * smoothstep(0.15, 0.4, h.y);
    c.rgb = lerp(c.rgb, float3(lum, lum, lum), 0.2 * strength * (1.0 - warm));
    c.rgb = lerp(c.rgb, c.rgb * float3(1.08, 0.97, 0.95), warm * 0.25 * strength);
    float shade = 1.0 - smoothstep(0.0, 0.45, lum);
    c.rgb = lerp(c.rgb, c.rgb * float3(0.86, 0.9, 1.02), shade * 0.35 * strength);
    float high = smoothstep(0.55, 1.0, lum);
    c.rgb = lerp(c.rgb, c.rgb * float3(1.06, 0.99, 0.88), high * 0.22 * strength);
    float2 d = input.texCoord - 0.5;
    float vig = smoothstep(0.38, 0.85, length(d * float2(1.25, 1.0)));
    c.rgb *= 1.0 - vig * 0.22 * strength * (1.0 - strong_flag);

    // Strong: the path of the Shura. The world as the asura sees it: in
    // ink and blood, its light gone to embers, the edges burning.
    float l2 = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));
    float3 ink = float3(0.04, 0.022, 0.024);
    float3 ember = float3(1.0, 0.74, 0.5);
    float3 duo = lerp(ink, blood * 0.42, smoothstep(0.02, 0.42, l2));
    duo = lerp(duo, blood * 0.95, smoothstep(0.38, 0.78, l2));
    duo = lerp(duo, ember, smoothstep(0.76, 1.0, l2));
    // Reds stay red, a little brighter.
    duo = lerp(duo, c.rgb * float3(1.15, 0.85, 0.8), warm * 0.35);
    c.rgb = lerp(c.rgb, duo, 0.82 * strong_flag);
    float burn = smoothstep(0.3, 0.8, length(d * float2(1.3, 1.0)));
    c.rgb = lerp(c.rgb, c.rgb * float3(0.55, 0.16, 0.1) + float3(0.06, 0.0, 0.0), burn * 0.55 * strong_flag);
    c.rgb += (grain(input.position.xy) - 0.5) * 0.035 * strong_flag;

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
