// SPDX-License-Identifier: GPL-3.0-or-later
// Ageing transition for the "Ensō" lock theme (sabi: the beauty of age).
//
// As progress runs 0 -> 1 the captured desktop yellows like an old print
// along an uneven front, a tea-coloured stain gathers at its edge, and it
// fades away into the paper beneath. Run back from 1 to 0 it comes back from
// the paper. At progress 0 the capture passes through untouched.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 paperColor; // opaque
    float4 stainColor; // opaque
    float itemWidth;
    float itemHeight;
    float progress;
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
        p = p * 2.03 + float2(17.3, 9.1);
        a *= 0.5;
    }
    return v;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 uv = input.uv;
    float4 col = sourceTex.Sample(linearSampler, uv);
    float p = progress;
    if (p <= 0.0)
    {
        return col * opacity;
    }

    float aspect = itemWidth / max(itemHeight, 1.0);
    float n = fbm(uv * float2(aspect, 1.0) * 2.6) * 0.8 + fbm(uv * float2(aspect, 1.0) * 9.0) * 0.2;
    float front = p * 1.45;
    float aged = smoothstep(n - 0.2, n + 0.05, front);
    float gone = smoothstep(n + 0.12, n + 0.3, front);

    // Yellowing towards sepia, and towards the paper.
    float lum = dot(col.rgb, float3(0.2126, 0.7152, 0.0722));
    float3 sepia = float3(lum, lum, lum) * float3(1.08, 0.95, 0.76) * col.a;
    float3 c = lerp(col.rgb, sepia, aged * 0.9);
    c = lerp(c, paperColor.rgb * col.a, aged * 0.3);

    // A tea stain where it's about to go.
    float rim = smoothstep(0.0, 0.1, gone) * (1.0 - smoothstep(0.1, 0.45, gone));
    c = lerp(c, stainColor.rgb * col.a, rim * 0.55);

    float keep = 1.0 - gone;
    return float4(c, col.a) * keep * opacity;
}
