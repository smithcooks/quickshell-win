// SPDX-License-Identifier: GPL-3.0-or-later
// The Cave Abode power menu's night (modules/power/XianxiaPower.qml): the
// grabbed desktop sinks into an ink-wash painting by moonlight, its lights
// turned to mist and its darks to ink, while ink bleeds in from the edges
// along a broken line, mist banks drift low in the valleys and motes of qi
// rise through the dark. `amount` takes it there (0: the desktop as it was).
// `dissolve` then eats the picture away from `origin` into plain ink, the
// front burning with a thin gold rim (a burned talisman's spell taking
// hold). Opaque.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 inkColor;   // opaque
    float4 mistColor;  // opaque
    float4 goldColor;  // opaque
    float4 moteColor;  // opaque
    float2 origin;     // normalised
    float itemWidth;
    float itemHeight;
    float amount;      // 0..1 the desktop into the night
    float dissolve;    // 0..1 into plain ink from `origin`
    float time;        // seconds, for the mist and the motes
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
    float2 res = float2(max(itemWidth, 1.0), max(itemHeight, 1.0));
    float2 uv = input.uv;
    float aspect = res.x / res.y;
    float a = amount;
    float t = time;

    float3 src = sourceTex.Sample(linearSampler, uv).rgb;

    // The picture as an ink painting: its darks in ink, its lights in mist,
    // by moonlight.
    float lum = dot(src, float3(0.299, 0.587, 0.114));
    float3 wash = lerp(inkColor.rgb, mistColor.rgb, pow(max(smoothstep(0.04, 1.0, lum), 0.0), 1.3) * 0.46);
    // A breath of the picture's own colour left in it.
    wash = lerp(wash, src * 0.4, 0.1);
    // Night deepest overhead.
    wash *= lerp(0.72, 1.0, smoothstep(0.0, 0.7, uv.y));
    // A pool of shadow where the talismans hang, so they and their names
    // stand out.
    float2 pc = (uv - float2(0.5, 0.42)) * float2(aspect * 0.9, 1.6);
    wash *= 1.0 - 0.38 * exp(-dot(pc, pc) * 2.2);
    float3 col = lerp(src, wash, a);

    // Ink bleeding in from the edges, the front spreading as it comes.
    float2 c = uv - 0.5;
    c.x *= aspect;
    float n = fbm(uv * 3.0 + 3.0);
    float edge = smoothstep(0.42, 1.05, length(c) + (n - 0.5) * 0.42 + (1.0 - a) * 0.5);
    col = lerp(col, inkColor.rgb, edge * a * 0.94);

    // Mist banks in the valleys, drifting very slowly.
    float2 mp = uv * float2(2.2, 5.0) + float2(t * 0.008, 0.0);
    float m = fbm(mp);
    float m2 = fbm(uv * float2(4.6, 8.0) + float2(7.0 - t * 0.012, 7.0));
    float bank = smoothstep(0.46, 0.86, m * 0.7 + m2 * 0.3);
    float depth = 0.05 + 0.5 * smoothstep(0.45, 1.0, uv.y);
    col = lerp(col, mistColor.rgb * 0.62, bank * depth * a);

    // Into plain ink, from the origin out, behind a thin gold rim.
    if (dissolve > 0.0)
    {
        float2 o = origin;
        float2 d2 = uv - o;
        d2.x *= aspect;
        // Ink spreading through wet paper: a soft, fingered edge.
        float2 w = uv + (float2(fbm(uv * 2.0 + 5.0), fbm(uv * 2.0 + 9.0)) - 0.5) * 0.12;
        float d = length(d2) + (fbm(w * 2.6 + 11.0) - 0.5) * 0.3 + (fbm(w * 11.0) - 0.5) * 0.05;
        float front = dissolve * 2.0 - 0.1;
        float behind = 1.0 - smoothstep(front - 0.05, front + 0.02, d);
        col = lerp(col, inkColor.rgb * 0.55, behind);
        float rim = exp(-abs(d - front) * 150.0) * (1.0 - smoothstep(0.55, 0.9, dissolve));
        col += goldColor.rgb * rim * 0.3;
    }

    // Motes of qi rising through the dark, a few of them always.
    float2 p = float2(uv.x * aspect, uv.y + t * 0.012) * 15.0;
    float2 cell = floor(p);
    float h = hash(cell + 3.0);
    if (h > 0.86)
    {
        float2 jitter = float2(hash(cell + 7.0), hash(cell + 13.0)) - 0.5;
        float2 f = frac(p) - 0.5 - jitter * 0.6 - float2(sin(t * 0.6 + h * 40.0) * 0.08, 0.0);
        float dm = length(f);
        float twinkle = 0.55 + 0.45 * sin(t * (1.0 + h * 2.0) + h * 60.0);
        float glow = smoothstep(0.055, 0.0, dm) + smoothstep(0.2, 0.0, dm) * 0.3;
        col += moteColor.rgb * glow * a * twinkle * (0.45 + 0.55 * hash(cell + 21.0));
    }

    return float4(col, 1.0) * opacity;
}
