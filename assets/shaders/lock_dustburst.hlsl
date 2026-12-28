// SPDX-License-Identifier: GPL-3.0-or-later
// A cloud of dust thrown up along the floor when the "Blast Door" shutter
// slams down (Wasteland): billows rise from the bottom edge and spread,
// then settle and thin out as `progress` runs 0 -> 1. Premultiplied.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 dustColor;  // opaque
    float itemWidth;
    float itemHeight;
    float progress;
    float opacity;
};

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
        p = p * 2.03 + float2(17.3, 9.1);
        a *= 0.5;
    }
    return v;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 uv = input.uv;
    float p = clamp(progress, 0.0, 1.0);
    if (p <= 0.0 || p >= 1.0)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    float aspect = itemWidth / max(itemHeight, 1.0);
    // Height the billows have reached, and how they churn as they rise.
    float rise = 1.0 - (0.25 + 0.75 * sqrt(p));
    float2 q = float2(uv.x * aspect * 2.5, uv.y * 2.0 + p * 0.8);
    float n = fbm(q + float2(p * 0.6, 0.0));
    float body = smoothstep(rise - 0.1, rise + 0.25, uv.y + (n - 0.5) * 0.45);
    float thin = 1.0 - smoothstep(0.35, 1.0, p);
    float a = body * thin * (0.45 + 0.55 * n);
    float3 c = dustColor.rgb * (0.75 + 0.45 * n);
    return float4(c * a, a) * 0.9 * opacity;
}
