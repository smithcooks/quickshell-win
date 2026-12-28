// SPDX-License-Identifier: GPL-3.0-or-later
// One leaf of the "Express Elevator" lock's doors (Art Deco). Black lacquer
// in a double gold frame stepped at the corners; an engraved panel showing
// the wallpaper as gold linework on lacquer (each leaf engraved with its own
// half, so the closed doors show the whole picture); a band of chevrons; and
// a brass kick plate with half a sunburst, the two halves meeting at the
// seam. The right leaf is the left one mirrored (`mirror`).
//
// `flash` gilds everything (the unlock's ding), `alarm` warms it red (a
// wrong floor). Static otherwise; the leaves move as items.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 goldColor;    // opaque
    float4 jewelColor;   // opaque
    float4 lacquerColor; // opaque
    float itemWidth;
    float itemHeight;
    float screenWidth;
    float closedX;       // where this leaf's left edge sits when closed
    float mirror;        // 1 for the right leaf
    float uiScale;       // layout scale (px per reference px)
    float flash;         // 0..1
    float alarm;         // 0..1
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

static const float PI = 3.14159265;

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

// Distance outside a box stepped at its corners (<= 0 inside), with
// `c` the step.
float steppedBox(float2 p, float2 lo, float2 hi, float c)
{
    float2 q = min(p - lo, hi - p); // distance to each side, inside > 0
    float inside = min(q.x, q.y);
    // Cut the corner squares out.
    float2 k = step(q, float2(c, c));
    float corner = k.x * k.y;
    return corner > 0.5 ? max(c - q.x, c - q.y) : -inside;
}

float strokeLine(float d, float w)
{
    return smoothstep(w, w * 0.3, abs(d));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 px = input.uv * res;
    float s = uiScale;
    // x from the seam: 0 at the seam, growing outwards.
    float fromSeam = mirror > 0.5 ? px.x : res.x - px.x;
    // A layout mirrored so both leaves read the same: seam on the right.
    float2 p = float2(res.x - fromSeam, px.y);
    float3 gold = goldColor.rgb;
    float3 lacquer = lacquerColor.rgb;
    float lw = max(1.0, 1.2 * s);

    // Lacquer, catching a little light towards the seam and the top.
    float3 col = lacquer * (1.0 + 0.5 * smoothstep(res.x, 0.0, fromSeam) + 0.25 * smoothstep(res.y * 0.6, 0.0, px.y));
    col += lacquer * (vnoise(float2(px.x / 3.0, px.y / 240.0)) - 0.5) * 0.4;

    // Frame: a double gold rule, stepped at the corners
    float2 lo = float2(28.0 * s, 26.0 * s);
    float2 hi = float2(res.x - 16.0 * s, res.y - 26.0 * s);
    float f1 = steppedBox(p, lo, hi, 14.0 * s);
    float f2 = steppedBox(p, lo + 7.0 * s, hi - 7.0 * s, 10.0 * s);
    col = lerp(col, gold, strokeLine(f1, lw) * 0.95);
    col = lerp(col, gold * 0.8, strokeLine(f2, lw * 0.8) * 0.6);

    // The engraved panel
    float2 plo = float2(74.0 * s, 70.0 * s);
    float2 phi = float2(res.x - 48.0 * s, res.y * 0.62);
    float pd = steppedBox(p, plo, phi, 12.0 * s);
    float2 wuv = float2((closedX + px.x) / max(screenWidth, 1.0), (px.y + res.y * 0.05) / max(res.y * 1.1, 1.0));
    float2 dwuvdx = ddx(wuv);
    float2 dwuvdy = ddy(wuv);
    if (pd < 0.0)
    {
        // This leaf's half of the wallpaper, where it sits when closed.
        float3 w = wallTex.SampleGrad(linearSampler, clamp(wuv, 0.0, 1.0), dwuvdx, dwuvdy).rgb;
        float lum = pow(max(dot(w, float3(0.299, 0.587, 0.114)), 0.0), 0.85);
        // Engraving: horizontal lines, fatter where the picture is bright.
        float pitch = 4.0 * s;
        float fy = abs(frac(px.y / max(pitch, 1e-4)) - 0.5) * 2.0;
        float cut = smoothstep(lum + 0.12, lum - 0.12, fy);
        float3 etched = lerp(lacquer * 1.4, gold * (0.75 + 0.35 * lum), cut);
        // A trace of the picture's own colour, as if the gold were tinted.
        etched = lerp(etched, etched * (0.6 + 0.8 * w), 0.25);
        col = lerp(col, etched, smoothstep(0.0, -1.5, pd));
    }
    col = lerp(col, gold, strokeLine(pd, lw) * 0.9);

    // Chevrons under the panel
    float cy = res.y * 0.665;
    float band = 26.0 * s;
    if (abs(px.y - cy) < band * 0.5 && p.x > lo.x + 14.0 * s && p.x < hi.x - 8.0 * s)
    {
        float zig = abs(frac(p.x / max(band * 1.2, 1e-4)) - 0.5) * band * 1.2;
        float d1 = abs(px.y - cy - zig + band * 0.3);
        col = lerp(col, gold, smoothstep(lw * 1.2, lw * 0.3, d1) * 0.85);
        float d2 = abs(px.y - cy - zig + band * 0.3 + 8.0 * s);
        col = lerp(col, gold * 0.7, smoothstep(lw, lw * 0.3, d2) * 0.5);
    }

    // Kick plate with half a sunburst
    float ky = res.y * 0.735;
    float2 klo = float2(lo.x + 16.0 * s, ky);
    float2 khi = float2(hi.x - 10.0 * s, res.y - lo.y - 18.0 * s);
    if (p.x > klo.x && p.x < khi.x && px.y > klo.y && px.y < khi.y)
    {
        // Brushed brass.
        float3 brass = gold * (0.3 + 0.1 * vnoise(float2(px.x / 90.0, px.y / 1.5)) + 0.06 * vnoise(float2(px.x / 12.0, px.y / 0.8)));
        // Rays from the foot of the seam, alternately bright and dark.
        float2 o = float2(res.x, khi.y);
        float2 d = p - o;
        float ang = (d.x == 0.0 && d.y == 0.0) ? 0.0 : atan2(-d.y, -d.x); // 0 along the floor, up to PI/2 at the seam
        float ray = floor(ang / (PI / 34.0));
        brass *= glsl_mod(ray, 2.0) < 0.5 ? 1.35 : 0.7;
        float r = length(d);
        // The sun: a gilt half disc with a lacquer rim and a gold ring.
        float sun = smoothstep(118.0 * s + 1.0, 118.0 * s - 1.0, r);
        brass = lerp(brass, gold * (0.95 + 0.1 * vnoise(p / 3.0)), sun);
        brass = lerp(brass, lacquer, strokeLine(r - 126.0 * s, lw * 2.2) * 0.95);
        brass = lerp(brass, gold, strokeLine(r - 134.0 * s, lw) * 0.8);
        col = brass;
    }
    col = lerp(col, gold, strokeLine(steppedBox(p, klo, khi, 8.0 * s), lw) * 0.9);

    // The seam: shadow, then a lit edge
    col *= 1.0 - smoothstep(4.0 * s, 0.0, fromSeam) * 0.7;
    col = lerp(col, gold * 1.2, strokeLine(fromSeam - 5.0 * s, lw * 0.8) * 0.5);

    // The ding (gilded) and a wrong floor (warmed red)
    col = lerp(col, col + gold * 0.35, flash);
    col = lerp(col, col * float3(1.35, 0.55, 0.5), alarm * 0.6);

    return float4(col, 1.0) * opacity;
}
