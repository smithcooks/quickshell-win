// SPDX-License-Identifier: GPL-3.0-or-later
// Washi backdrop for the "Ensō" lock theme.
//
// Warm handmade paper with its long fibres and uneven tone, the wallpaper
// printed on it faintly in sumi (with a trace of its own colour), edges aged
// brown, and a few things of the season drifting down: cherry petals in
// spring, fireflies in summer, maple leaves in autumn, snow in winter. What
// moves is a function of `time`, which only advances while the lock screen is
// awake.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 paperColor; // opaque
    float4 inkColor;   // opaque
    float4 ageColor;   // opaque
    float itemWidth;
    float itemHeight;
    float time;
    float season;      // 0 spring, 1 summer, 2 autumn, 3 winter
    float inkPrint;    // 0..1 how strongly the wallpaper shows
    float opacity;
    float _pad0;
    float _pad1;
};

Texture2D wallTex : register(t0);
SamplerState linearSampler : register(s0);

struct PSInput
{
    float4 pos : SV_POSITION;
    float2 uv : TEXCOORD0;
};

static const float TAU = 6.28318530718;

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
        p = p * 2.03 + float2(17.3, 9.1);
        a *= 0.5;
    }
    return v;
}

float fibres(float2 px, float2 dir, float seed)
{
    float2 n = float2(-dir.y, dir.x);
    float2 q = float2(dot(px, dir), dot(px, n));
    float v = vnoise(float2(q.x * 0.004, q.y * 0.06) + seed);
    return smoothstep(0.035, 0.0, abs(v - 0.5)) * vnoise(q * float2(0.01, 0.02) + seed * 3.0);
}

// One layer of falling things; returns (colour, coverage).
float4 fall(float2 px, float cell, float speed, float seed, float t, float s)
{
    float2 p = px / cell;
    p.y -= t * speed / cell;
    float2 id = floor(p);
    float h = hash(id + seed);
    if (h > 0.16)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }
    float2 f = frac(p) - 0.5;
    float ph = hash(id + seed + 5.0) * TAU;
    f.x -= sin(t * 0.9 + ph) * 0.22;
    f.x += (hash(id + seed + 9.0) - 0.5) * 0.3;
    // Tumbling.
    float a = t * (0.6 + hash(id + seed + 2.0)) + ph;
    float2 r = float2(f.x * cos(a) - f.y * sin(a), f.x * sin(a) + f.y * cos(a));
    float size = 0.6 + 0.4 * hash(id + seed + 13.0);
    float cover = 0.0;
    float3 tone = float3(0.0, 0.0, 0.0);
    if (s < 0.5)
    {
        // Cherry petal: a notched ellipse.
        float2 e = r / (float2(0.07, 0.045) * size);
        float body = smoothstep(1.08, 0.92, length(e));
        float notch = smoothstep(0.32, 0.26, length(e - float2(1.0, 0.0)));
        cover = body * (1.0 - notch);
        tone = lerp(float3(0.95, 0.76, 0.8), float3(0.98, 0.9, 0.9), hash(id + seed + 3.0));
    }
    else if (s < 1.5)
    {
        // Firefly: a warm speck with a halo, pulsing.
        float d = length(f);
        float pulse = 0.5 + 0.5 * sin(t * 2.5 + ph * 3.0);
        cover = (smoothstep(0.03, 0.0, d) + smoothstep(0.12, 0.0, d) * 0.35) * pulse;
        tone = float3(0.72, 0.66, 0.2);
    }
    else if (s < 2.5)
    {
        // Maple leaf: five pointed lobes with deep notches, on a stem.
        float ang = (r.x == 0.0 && r.y == 0.0) ? 0.0 : atan2(r.y, r.x);
        float rad = length(r) / size;
        float lobe = 0.022 + 0.05 * (1.0 - sqrt(abs(sin(ang * 2.5))));
        cover = smoothstep(lobe + 0.005, lobe - 0.005, rad);
        float2 st = r / size;
        cover = max(cover, smoothstep(0.006, 0.002, abs(st.x)) * step(0.0, st.y) * step(st.y, 0.075));
        tone = lerp(float3(0.72, 0.2, 0.1), float3(0.85, 0.5, 0.15), hash(id + seed + 3.0));
    }
    else
    {
        // Snow.
        float d = length(f) / size;
        cover = smoothstep(0.045, 0.03, d);
        tone = float3(0.8, 0.84, 0.88);
    }
    return float4(tone, cover);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(max(itemWidth, 1.0), max(itemHeight, 1.0));
    float2 uv = input.uv;
    float2 px = uv * res;
    float aspect = res.x / res.y;
    float t = time;

    // Paper: uneven tone and fibres.
    float3 col = paperColor.rgb * (0.96 + 0.06 * fbm(uv * float2(aspect, 1.0) * 6.0));
    float fib = fibres(px, normalize(float2(1.0, 0.35)), 1.7) + fibres(px, normalize(float2(0.4, 1.0)), 8.3) * 0.7;
    col = lerp(col, float3(1.0, 1.0, 1.0), clamp(fib, 0.0, 1.0) * 0.18);

    // The wallpaper, printed faintly in sumi.
    float2 o = 3.0 / res;
    float3 w = (wallTex.Sample(linearSampler, uv).rgb * 2.0
              + wallTex.Sample(linearSampler, uv + float2(o.x, 0.0)).rgb
              + wallTex.Sample(linearSampler, uv - float2(o.x, 0.0)).rgb
              + wallTex.Sample(linearSampler, uv + float2(0.0, o.y)).rgb
              + wallTex.Sample(linearSampler, uv - float2(0.0, o.y)).rgb) / 6.0;
    float l = dot(w, float3(0.2126, 0.7152, 0.0722));
    float3 ink = lerp(inkColor.rgb, lerp(float3(l, l, l), w, 0.5) * 0.7, 0.3);
    col = lerp(col, ink, pow(max(1.0 - l, 0.0), 1.3) * inkPrint);

    // Aged edges.
    float2 c = uv - 0.5;
    c.x *= aspect;
    float edge = smoothstep(0.5, 1.15, length(c) + (fbm(uv * 4.0 + 2.0) - 0.5) * 0.3);
    col = lerp(col, col * ageColor.rgb * 1.3, edge * 0.55);

    // The season, drifting down.
    float4 a = fall(px, 170.0, 38.0, 1.0, t, season);
    float4 b = fall(px + float2(61.0, 0.0), 110.0, 24.0, 7.0, t, season);
    col = lerp(col, a.rgb, clamp(a.a, 0.0, 1.0) * 0.9);
    col = lerp(col, b.rgb, clamp(b.a, 0.0, 1.0) * 0.6);

    return float4(col, 1.0) * opacity;
}
