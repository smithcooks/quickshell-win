// SPDX-License-Identifier: GPL-3.0-or-later
// Deep-space backdrop for the "Astral" lock theme: three parallax layers of
// twinkling stars drifting past, an fbm nebula tinted with the two theme
// colours, and a faint galactic band. Motion comes from `time`, which only
// advances while the lock screen is awake.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 baseColor;  // opaque
    float4 tintA;      // opaque
    float4 tintB;      // opaque
    float itemWidth;
    float itemHeight;
    float time;
    float nebula;      // 0..1 nebula strength
    float opacity;
    float _pad0;
    float _pad1;
    float _pad2;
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
        p = p * 2.1 + float2(5.2, 1.3);
        a *= 0.5;
    }
    return v;
}

// One layer of stars: a random star in some grid cells.
float3 stars(float2 p, float density, float size, float t, float seed)
{
    float2 cell = floor(p);
    float h = hash(cell + seed);
    if (h > density)
    {
        return float3(0.0, 0.0, 0.0);
    }
    float2 starPos = float2(hash(cell + seed + 1.3), hash(cell + seed + 7.9)) * 0.8 + 0.1;
    float d = length(frac(p) - starPos);
    float twinkle = 0.65 + 0.35 * sin(t * (1.0 + h * 3.0) + h * 60.0);
    float core = smoothstep(size, 0.0, d);
    float halo = smoothstep(size * 4.0, 0.0, d) * 0.25;
    float3 tint = lerp(float3(0.75, 0.85, 1.0), float3(1.0, 0.9, 0.75), hash(cell + seed + 3.7));
    return tint * (core + halo) * twinkle * (0.45 + 0.55 * hash(cell + seed + 5.1));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(max(itemWidth, 1.0), max(itemHeight, 1.0));
    float2 uv = input.uv;
    float2 p = float2(uv.x * res.x / res.y, uv.y);
    float t = time;

    float3 col = baseColor.rgb;

    // Nebula: two tinted fbm clouds, drifting slowly.
    float n1 = fbm(p * 1.6 + float2(t * 0.006, -t * 0.003));
    float n2 = fbm(p * 2.8 - float2(t * 0.004, t * 0.005) + 13.0);
    col += tintA.rgb * smoothstep(0.45, 0.95, n1) * 0.32 * nebula;
    col += tintB.rgb * smoothstep(0.5, 1.0, n2) * 0.22 * nebula;

    // Galactic band across the sky.
    float bandArg = (uv.y - 0.35 - 0.25 * uv.x) * 3.2;
    float band = exp(-(bandArg * bandArg));
    col += lerp(tintA.rgb, float3(0.8, 0.85, 1.0), 0.6) * band * 0.06 * (0.6 + 0.4 * n2);

    // Stars in three parallax layers.
    col += stars(p * 90.0 + float2(t * 0.35, 0.0), 0.16 + band * 0.1, 0.05, t, 1.0) * 0.55;
    col += stars(p * 48.0 + float2(t * 0.8, 0.0), 0.12, 0.06, t, 17.0) * 0.85;
    col += stars(p * 22.0 + float2(t * 1.6, 0.0), 0.07, 0.07, t, 31.0) * 1.2;

    // Vignette.
    float2 c = uv - 0.5;
    c.x *= res.x / res.y;
    col *= lerp(1.0, 0.55, smoothstep(0.4, 1.2, length(c)));

    return float4(col, 1.0) * opacity;
}
