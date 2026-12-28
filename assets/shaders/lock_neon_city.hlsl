// SPDX-License-Identifier: GPL-3.0-or-later
// Neon-noir city backdrop for the "Black ICE" lock theme.
//
// The wallpaper is softened, darkened and regraded: shadows sink into the
// night with the second neon in them, highlights light up in the first, as
// if the picture were lit by signs. Over it, haze drifts low down and rain
// falls in two layers. Everything that moves is a function of `time`, which
// only advances while the lock screen is awake.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 nightColor; // opaque
    float4 neonA;      // opaque
    float4 neonB;      // opaque
    float itemWidth;
    float itemHeight;
    float time;
    float rain;        // 0..1
    float opacity;
    float _pad0;
    float _pad1;
    float _pad2;
};

Texture2D wallTex : register(t0);
SamplerState linearSampler : register(s0);

struct PSInput
{
    float4 pos : SV_POSITION;
    float2 uv : TEXCOORD0;
};

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
}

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
    for (int i = 0; i < 4; i++)
    {
        v += a * vnoise(p);
        p = p * 2.07 + float2(11.3, 5.7);
        a *= 0.5;
    }
    return v;
}

// One layer of rain: streaks in columns, falling.
float rainLayer(float2 px, float colW, float segL, float speed, float seed, float t)
{
    float ang = 0.16;
    float2 r = float2(px.x * cos(ang) - px.y * sin(ang), px.x * sin(ang) + px.y * cos(ang));
    r.y -= t * speed;
    float2 cell = floor(float2(r.x / colW, r.y / segL));
    float h = hash(cell + seed);
    if (h > 0.32)
    {
        return 0.0;
    }
    float x0 = (0.2 + 0.6 * hash(cell + seed + 3.1)) * colW;
    float start = hash(cell + seed + 7.3) * 0.5;
    float len = 0.2 + 0.4 * hash(cell + seed + 11.9);
    float along = frac(r.y / segL) - start;
    float taper = smoothstep(0.0, len * 0.5, along) * (1.0 - smoothstep(len * 0.5, len, along)) * step(0.0, along) * step(along, len);
    float dx = abs(glsl_mod(r.x, colW) - x0);
    return smoothstep(1.0, 0.0, dx) * taper * (0.4 + 0.6 * hash(cell + seed + 17.7));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(max(itemWidth, 1.0), max(itemHeight, 1.0));
    float2 uv = input.uv;
    float2 px = uv * res;
    float t = time;

    // Soft 9-tap sample of the wallpaper.
    float2 o = 4.0 / res;
    float3 w = float3(0.0, 0.0, 0.0);
    for (int x = -1; x <= 1; x++)
    {
        for (int y = -1; y <= 1; y++)
        {
            w += wallTex.Sample(linearSampler, uv + float2((float)x, (float)y) * o).rgb;
        }
    }
    w /= 9.0;
    float l = dot(w, float3(0.2126, 0.7152, 0.0722));

    // Noir grade lit by signs.
    float3 tint = lerp(neonB.rgb, neonA.rgb, smoothstep(0.25, 0.85, l));
    float3 col = lerp(float3(l, l, l), w, 0.35) * 0.4;
    col = lerp(col, col * tint * 1.7, 0.4);
    col += tint * (l * l * l) * 0.28;
    col = lerp(nightColor.rgb, col, 0.35 + 0.65 * smoothstep(0.0, 0.5, l));

    // Haze drifting low down.
    float fog = fbm(uv * float2(2.6, 2.0) + float2(t * 0.015, 0.0)) * smoothstep(0.35, 1.0, uv.y);
    col += lerp(neonB.rgb, neonA.rgb, 0.3) * fog * 0.14;

    // Rain, two layers.
    float3 wet = lerp(float3(0.75, 0.8, 0.92), lerp(neonA.rgb, neonB.rgb, uv.x), 0.5);
    float drops = rainLayer(px, 11.0, 150.0, 900.0, 1.0, t) * 0.22 + rainLayer(px, 7.0, 90.0, 520.0, 9.0, t) * 0.12;
    col += wet * drops * rain;

    // Vignette and faint scanlines.
    float2 c = uv - 0.5;
    c.x *= res.x / res.y;
    col *= lerp(1.0, 0.45, smoothstep(0.35, 1.15, length(c)));
    col *= 1.0 - 0.06 * step(2.0, glsl_mod(px.y, 3.0));

    return float4(col, 1.0) * opacity;
}
