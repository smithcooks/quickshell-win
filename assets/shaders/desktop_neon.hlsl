// SPDX-License-Identifier: GPL-3.0-or-later
// Neon Noir over the wallpaper: a noir shade deepening towards the edges,
// neon light spilling in from signs just off screen, city haze glowing low
// down, and still rain streaks catching the light. Premultiplied & static.

cbuffer Uniforms : register(b0)
{
    float4 nightColor; // opaque
    float4 neonA;      // opaque
    float4 neonB;      // opaque
    float itemWidth;
    float itemHeight;
    float shade;       // 0..1 noir darkening
    float spill;       // 0..1 neon light from the sides
    float haze;        // 0..1 lit fog low down
    float rain;        // 0..1 rain streaks
    float lineScale;   // >1 thickens the rain in small previews
    float opacity;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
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

float fbm(float2 p)
{
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 4; i++)
    {
        v += a * noise(p);
        p = p * 2.07 + float2(11.3, 5.7);
        a *= 0.5;
    }
    return v;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 uv = input.texCoord;
    float2 px = uv * res;
    float aspect = res.x / res.y;

    // Noir shade, heavier at the edges.
    float2 c = uv - 0.5;
    c.x *= aspect;
    float vig = smoothstep(0.3, 1.1, length(c));
    float dark = shade * (0.3 + 0.5 * vig);
    float3 rgb = nightColor.rgb * dark;

    // Neon spilling in from off-screen signs.
    float left = exp(-uv.x * 7.0) * (0.45 + 0.55 * smoothstep(0.15, 0.85, uv.y));
    float right = exp(-(1.0 - uv.x) * 7.0) * (0.35 + 0.65 * smoothstep(0.05, 0.7, uv.y));
    rgb += (neonA.rgb * left + neonB.rgb * right) * 0.13 * spill;

    // City haze: patchy fog low down, lit by the second neon.
    float fog = smoothstep(0.5, 1.0, uv.y) * (0.45 + 0.55 * fbm(float2(uv.x * aspect * 2.2, uv.y * 3.5)));
    rgb += lerp(neonB.rgb, neonA.rgb, 0.25) * fog * 0.14 * haze;

    // Rain: streaks slanting slightly left, in columns of random segments.
    float ang = 0.16;
    float2 r = float2(px.x * cos(ang) - px.y * sin(ang), px.x * sin(ang) + px.y * cos(ang));
    float colW = 9.0 * lineScale;
    float segL = 110.0 * lineScale;
    float2 cell = floor(float2(r.x / colW, r.y / segL));
    float h = hash(cell);
    if (h < 0.3)
    {
        float x0 = (0.2 + 0.6 * hash(cell + 3.1)) * colW;
        float start = hash(cell + 7.3) * 0.5;
        float len = 0.25 + 0.45 * hash(cell + 11.9);
        float along = frac(r.y / segL) - start;
        float body = step(0.0, along) * step(along, len);
        float taper = smoothstep(0.0, len * 0.4, along) * (1.0 - smoothstep(len * 0.6, len, along));
        float dx = abs(glsl_mod(r.x, colW) - x0);
        float rainLine = smoothstep(0.9 * lineScale, 0.0, dx) * body * taper;
        float3 wet = lerp(float3(0.72, 0.78, 0.9), lerp(neonA.rgb, neonB.rgb, uv.x), 0.45);
        rgb += wet * rainLine * (0.06 + 0.16 * hash(cell + 17.7)) * rain * (0.6 + 0.4 * (1.0 - uv.y));
    }

    return float4(rgb, dark) * opacity;
}
