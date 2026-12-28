// SPDX-License-Identifier: GPL-3.0-or-later
// Still starfield for the Astral desktop theme, drawn over the wallpaper: a
// light veil, a faint nebula in the two theme colours, a galactic band, three
// layers of stars and a vignette. Premultiplied and translucent; static.

cbuffer Uniforms : register(b0)
{
    float4 veilColor;  // opaque
    float4 tintA;      // opaque
    float4 tintB;      // opaque
    float itemWidth;
    float itemHeight;
    float starScale;   // star size multiplier
    float veil;        // 0..1 darkening veil
    float nebula;      // 0..1
    float vignette;    // 0..1
    float opacity;
    float _pad0;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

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

float fbm(float2 p)
{
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 5; i++)
    {
        v += a * noise(p);
        p = p * 2.1 + float2(5.2, 1.3);
        a *= 0.5;
    }
    return v;
}

// One layer of stars: a random star in some grid cells.
float3 stars(float2 p, float density, float size, float seed)
{
    float2 cell = floor(p);
    float h = hash(cell + seed);
    if (h > density)
        return float3(0.0, 0.0, 0.0);
    float2 pos = float2(hash(cell + seed + 1.3), hash(cell + seed + 7.9)) * 0.8 + 0.1;
    float d = length(frac(p) - pos);
    float s = size * starScale;
    float core = smoothstep(s, 0.0, d);
    float halo = smoothstep(s * 4.0, 0.0, d) * 0.25;
    float3 tint = lerp(float3(0.75, 0.85, 1.0), float3(1.0, 0.9, 0.75), hash(cell + seed + 3.7));
    return tint * (core + halo) * (0.45 + 0.55 * hash(cell + seed + 5.1));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 uv = input.texCoord;
    float2 p = float2(uv.x * res.x / res.y, uv.y);

    // Veil and vignette (premultiplied black-ish over the wallpaper).
    float2 c = uv - 0.5;
    c.x *= res.x / res.y;
    float v = smoothstep(0.4, 1.2, length(c)) * vignette;
    float a = veil;
    float3 col = veilColor.rgb * a;
    col *= 1.0 - v;
    a = v + a * (1.0 - v);

    // Light, added on top.
    float n1 = fbm(p * 1.6);
    float n2 = fbm(p * 2.8 + 13.0);
    col += tintA.rgb * smoothstep(0.5, 0.95, n1) * 0.16 * nebula;
    col += tintB.rgb * smoothstep(0.55, 1.0, n2) * 0.12 * nebula;

    float bandArg = (uv.y - 0.35 - 0.25 * uv.x) * 3.2;
    float band = exp(-(bandArg * bandArg));
    col += lerp(tintA.rgb, float3(0.85, 0.88, 1.0), 0.6) * band * 0.04 * (0.6 + 0.4 * n2);

    col += stars(p * 90.0, 0.16 + band * 0.1, 0.05, 1.0) * 0.5;
    col += stars(p * 48.0, 0.12, 0.06, 17.0) * 0.8;
    col += stars(p * 22.0, 0.07, 0.07, 31.0) * 1.1;

    return float4(col, a) * opacity;
}
