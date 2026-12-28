// SPDX-License-Identifier: GPL-3.0-or-later
// Ink dissolve for the "Sealed Cave Abode" lock theme.
//
// The captured desktop dissolves along an organic front spreading from
// `origin` (distance mixed with fbm noise) as progress runs 0 -> 1: ahead of
// the front the picture bleeds into ink, the front itself burns with a thin
// gold rim, and behind it the pixels are gone. `inward` flips the order so
// that, run back from 1 to 0, the desktop re-forms from the centre out.
// `desat` greys the intact picture towards an ink-wash tone. At progress 0 and
// desat 0 the capture passes through untouched.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 inkColor;   // opaque
    float4 goldColor;  // opaque
    float2 origin;
    float itemWidth;
    float itemHeight;
    float progress;
    float desat;
    float inward;
    float opacity;
};

Texture2D sourceTex : register(t0);
SamplerState linearSampler : register(s0);

struct PSInput
{
    float4 pos : SV_POSITION;
    float2 uv : TEXCOORD0;
};

float hash(float2 p)
{
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float vnoise(float2 p)
{
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(hash(i), hash(i + float2(1.0, 0.0)), u.x),
                lerp(hash(i + float2(0.0, 1.0)), hash(i + float2(1.0, 1.0)), u.x), u.y);
}

float fbm(float2 p)
{
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 5; i++)
    {
        v += a * vnoise(p);
        p = p * 2.07 + float2(11.7, 3.9);
        a *= 0.5;
    }
    return v;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(max(itemWidth, 1.0), max(itemHeight, 1.0));
    float2 uv = input.uv;
    float4 col = sourceTex.Sample(linearSampler, uv);

    if (progress <= 0.0)
    {
        if (desat > 0.0)
        {
            float lum0 = dot(col.rgb, float3(0.2126, 0.7152, 0.0722));
            float3 wash0 = lerp(inkColor.rgb * col.a, float3(lum0, lum0, lum0), 0.75);
            col.rgb = lerp(col.rgb, wash0, desat);
        }
        return col * opacity;
    }

    float2 aspect = float2(res.x / res.y, 1.0);
    float2 o = origin;
    float reach = length(max(o, 1.0 - o) * aspect);
    float d = length((uv - o) * aspect) / max(reach, 0.001);
    if (inward > 0.5)
    {
        d = 1.0 - d;
    }
    float n = fbm(uv * float2(res.x / res.y, 1.0) * 3.5);
    float v = clamp(d * 0.62 + n * 0.38, 0.0, 1.0);

    const float w = 0.1;
    float t = progress * (1.0 + w) - w;
    if (v < t)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    float lum = dot(col.rgb, float3(0.2126, 0.7152, 0.0722));
    float3 wash = lerp(inkColor.rgb * col.a, float3(lum, lum, lum), 0.75);
    col.rgb = lerp(col.rgb, wash, desat);

    // Near the front the picture bleeds into ink, with a burning gold rim.
    float k = (v - t) / w;
    if (k < 1.0)
    {
        col.rgb = lerp(inkColor.rgb * col.a, col.rgb, smoothstep(0.0, 1.0, k));
        float rim = 1.0 - smoothstep(0.0, 0.18, k);
        col.rgb = lerp(col.rgb, goldColor.rgb * col.a, rim * 0.9);
    }

    return col * opacity;
}
