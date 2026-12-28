// SPDX-License-Identifier: GPL-3.0-or-later
// An enso: one brushstroke round a circle, drawn clockwise from `start`
// for `sweep` of the way, with kasure dry streaks, ghost trace, up to four
// kintsugi cracks, and a tip ink blot. Premultiplied output.

cbuffer Uniforms : register(b0)
{
    float4 crackAt;    // turns along the stroke
    float4 inkColor;   // opaque
    float4 goldColor;  // opaque
    float itemWidth;
    float itemHeight;
    float sweep;       // 0..1 of the circle drawn
    float start;       // turns clockwise from twelve o'clock
    float thickness;   // stroke width as a fraction of the radius
    float ghost;       // 0..1 faint trace of the whole circle
    float bleed;       // 0..1 ink blot at the tip
    float cracks;      // how many of crackAt are in use (0..4)
    float gold;        // 0..1 cracks filled with gold
    float seed;
    float opacity;
    float _pad0;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

static const float TAU = 6.28318530718;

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

float vec4At(float4 v, int i)
{
    return i == 0 ? v.x : (i == 1 ? v.y : (i == 2 ? v.z : v.w));
}

float ringRadius(float s, float r0)
{
    return r0 * (1.0 + 0.022 * sin(s * TAU * 1.3 + seed * 3.1) + 0.03 * (noise(float2(s * 5.0, seed)) - 0.5) + 0.025 * s);
}

float strokeWidth(float s, float r0)
{
    float w = r0 * thickness * (0.72 + 0.4 * (1.0 - s)) * (1.0 + 0.4 * exp(-s * 30.0));
    w *= 1.0 + 0.14 * (noise(float2(s * 11.0, seed + 4.0)) - 0.5);
    return w * (1.0 - 0.85 * smoothstep(sweep - 0.08, sweep, s));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 p = (input.texCoord - 0.5) * res;
    float r0 = min(res.x, res.y) * 0.4;
    float r = length(p);
    float rawA = (p.x == 0.0 && p.y == 0.0) ? 0.0 : atan2(p.x, -p.y);
    float a = frac(rawA / TAU);
    float s = frac(a - start);

    float R = ringRadius(s, r0);
    float across = r - R;
    float4 col = float4(0.0, 0.0, 0.0, 0.0);

    // Trace of the whole circle.
    if (ghost > 0.0)
    {
        float gw = r0 * thickness * 0.35;
        float g = smoothstep(gw * 0.5 + 0.8, gw * 0.5 - 0.8, abs(across)) * ghost * 0.22;
        col = float4(inkColor.rgb * g, g);
    }

    // The stroke.
    float cover = 0.0;
    float cracked = 0.0;
    if (s <= sweep && sweep > 0.0)
    {
        float w = strokeWidth(s, r0);
        float rough = ((noise(float2(s * 60.0, sign(across) * 7.0 + seed)) - 0.5) * 0.06
                     + (noise(float2(s * 260.0, sign(across) * 3.0 + seed)) - 0.5) * 0.03) * w;
        cover = smoothstep(w * 0.5 + rough + 0.8, w * 0.5 + rough - 0.8, abs(across));

        float dry = smoothstep(0.3, 1.0, s) * 0.55 + smoothstep(sweep - 0.2, sweep, s) * 0.35;
        float streak = noise(float2(across / max(w, 1.0) * 16.0 + seed * 11.0, s * 4.0));
        cover *= lerp(1.0, smoothstep(dry - 0.12, dry + 0.05, streak), step(0.02, dry));

        float crackW = lerp(1.6, 2.4, gold);
        for (int i = 0; i < 4; i++)
        {
            if ((float)i >= cracks)
                break;
            float at = vec4At(crackAt, i);
            float arc = (s - at) * TAU * r;
            float jag = (noise(float2(across * 0.2 + (float)i * 9.0, seed + (float)i)) - 0.5) * 16.0
                      + (noise(float2(across * 1.1, (float)i * 3.0)) - 0.5) * 4.0;
            cracked = max(cracked, smoothstep(crackW + 0.9, crackW - 0.6, abs(arc - jag)));
        }
    }

    // Where the brush landed.
    if (sweep > 0.0)
    {
        float a0 = start * TAU;
        float2 p0 = float2(sin(a0), -cos(a0)) * ringRadius(0.0, r0);
        float w0 = strokeWidth(0.0, r0) * 0.5;
        float land = smoothstep(w0 + 0.8, w0 - 0.8, length(p - p0) + (noise(p * 0.15 + seed) - 0.5) * w0 * 0.25);
        cover = max(cover, land);
    }

    // Blot swelling at the tip.
    if (bleed > 0.0 && sweep > 0.0)
    {
        float tipA = (start + sweep) * TAU;
        float tipR = ringRadius(sweep, r0);
        float2 tip = float2(sin(tipA), -cos(tipA)) * tipR;
        float br = r0 * thickness * (0.25 + 0.3 * bleed);
        float blot = smoothstep(br + 0.8, br - 0.8, length(p - tip) + (noise(p * 0.2) - 0.5) * br * 0.5);
        cover = max(cover, blot * bleed);
    }

    float3 ink = inkColor.rgb * (0.9 + 0.1 * smoothstep(0.0, 1.0, abs(across) / max(strokeWidth(s, r0) * 0.5, 1.0)));
    float inkA = cover * (1.0 - cracked * (1.0 - gold));
    col = float4(ink * inkA + col.rgb * (1.0 - inkA), inkA + col.a * (1.0 - inkA));
    float goldA = cover * cracked * gold;
    col = float4(goldColor.rgb * goldA + col.rgb * (1.0 - goldA), goldA + col.a * (1.0 - goldA));

    return col * opacity;
}
