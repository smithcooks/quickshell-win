// SPDX-License-Identifier: GPL-3.0-or-later
// A diver's watch for the Abyss theme: ceramic bezel graduated for sixty
// minutes with a lume pip at zero and a coin edge, wave-engraved dial, lume
// markers and sword hands, glowing faintly in the dark.

cbuffer Uniforms : register(b0)
{
    float4 lumeColor;
    float4 dialColor;
    float4 bezelColor;
    float4 metalColor;
    float itemWidth;
    float itemHeight;
    float hour;        // 0..12, fractional
    float minute;      // 0..60, fractional
    float bezel;       // bezel turned, degrees
    float glow;        // how brightly the lume glows, 0..1
    float opacity;
    float _pad0;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

static const float PI = 3.14159265;
static const float TAU = 6.28318531;

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
}

float box(float2 p, float2 b)
{
    float2 d = abs(p) - b;
    return length(max(d, float2(0.0, 0.0))) + min(max(d.x, d.y), 0.0);
}

float sword(float2 p, float len, float w)
{
    float y = p.y;
    float half_ = y < 0.0
        ? w * 0.35 * (1.0 + y / 0.12)
        : (y < len * 0.3 ? lerp(w * 0.35, w * 0.5, y / (len * 0.3)) : w * 0.5 * (1.0 - (y - len * 0.3) / (len * 0.7)));
    return max(abs(p.x) - max(half_, 0.0), max(-0.12 - y, y - len));
}

float2 rot2(float2 p, float a)
{
    float c = cos(a);
    float s = sin(a);
    return float2(c * p.x - s * p.y, s * p.x + c * p.y);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float R = 0.5 * min(res.x, res.y) / 1.08;
    float2 p = (input.texCoord * res - res * 0.5) / R * float2(1.0, -1.0);
    float px = 1.0 / R;
    float r = length(p);
    float rawAng = (p.x == 0.0 && p.y == 0.0) ? 0.0 : atan2(p.x, p.y);
    float ang = glsl_mod(rawAng, TAU);
    float light = 0.85 + 0.25 * dot(normalize(p + float2(1e-4, 1e-4)), normalize(float2(-0.5, 0.85))) * smoothstep(0.0, 0.4, r);
    float3 lume = lumeColor.rgb;
    float3 metal = metalColor.rgb;

    float alpha = smoothstep(1.0 + px, 1.0 - px, r);
    float3 col = float3(0.0, 0.0, 0.0);
    float glowField = 0.0;

    // Bezel.
    float3 ceramic = bezelColor.rgb * (0.9 + 0.15 * light) + float3(0.03, 0.03, 0.03) * smoothstep(0.7, 1.0, light);
    col = ceramic;
    float grooves = step(0.965, r) * (0.5 + 0.5 * sin(ang * 120.0));
    col = lerp(col, metal * 0.55 * light, step(0.965, r));
    col *= 1.0 - grooves * 0.35;

    float ba = glsl_mod(ang - radians(bezel), TAU);
    float m = ba / TAU * 60.0;
    float fromMin = abs(frac(m + 0.5) - 0.5) * TAU / 60.0 * r / px;
    float fromFive = abs(frac(m / 5.0 + 0.5) - 0.5) * TAU / 12.0 * r / px;
    float firstQuarter = step(m, 15.5);
    float minuteTick = (1.0 - smoothstep(0.8, 1.8, fromMin)) * firstQuarter * step(0.9, r) * step(r, 0.955);
    float fiveTick = (1.0 - smoothstep(1.2, 2.2, fromFive)) * step(0.87, r) * step(r, 0.955);
    float engraved = max(minuteTick, fiveTick) * step(r, 0.96) * step(0.84, r);
    col = lerp(col, metal * 1.1, engraved * 0.85);

    // Zero pip.
    float2 pp = rot2(p, radians(bezel));
    float2 tp = pp - float2(0.0, 0.905);
    float tri = max(abs(tp.x) * 1.8 + tp.y * 0.9 - 0.045, -tp.y - 0.03);
    float pip = 1.0 - smoothstep(-px, px, tri);
    float cup = 1.0 - smoothstep(-px, px, length(tp - float2(0.0, -0.004)) - 0.055);
    col = lerp(col, metal * 1.15, cup * 0.9);
    col = lerp(col, lume, pip);
    glowField = max(glowField, pip);

    float chapter = smoothstep(0.84 + px, 0.84 - px, r);
    col = lerp(col, metal * 0.8 * light, chapter);

    // Dial.
    float onDial = smoothstep(0.815 + px, 0.815 - px, r);
    if (onDial > 0.0)
    {
        float3 dial = dialColor.rgb * lerp(1.15, 0.55, smoothstep(0.1, 0.82, r));
        float wave = sin((p.y + 0.035 * sin(p.x * 11.0)) * 70.0);
        dial *= 1.0 + 0.07 * wave * (0.6 + 0.4 * light);
        dial *= 0.95 + 0.1 * light;
        float mm = ang / TAU * 60.0;
        float trackD = abs(frac(mm + 0.5) - 0.5) * TAU / 60.0 * r / px;
        float track = (1.0 - smoothstep(0.6, 1.6, trackD)) * step(0.77, r) * step(r, 0.8);
        dial = lerp(dial, metal * 0.8, track * 0.7);
        col = lerp(col, dial, onDial);
    }

    // Markers.
    float hIdx = floor(ang / TAU * 12.0 + 0.5);
    float hA = hIdx * TAU / 12.0;
    float2 mp = rot2(p, hA);
    float marker;
    if (hIdx == 0.0 || hIdx == 12.0)
    {
        float2 t = mp - float2(0.0, 0.66);
        marker = max(abs(t.x) * 1.7 + t.y * 0.85 - 0.075, -t.y - 0.06);
    }
    else if (glsl_mod(hIdx, 3.0) == 0.0)
    {
        marker = box(mp - float2(0.0, 0.64), float2(0.028, 0.085)) - 0.006;
    }
    else
    {
        marker = length(mp - float2(0.0, 0.66)) - 0.045;
    }
    float mFill = 1.0 - smoothstep(-px, px, marker);
    float mRim = 1.0 - smoothstep(-px, px, marker - 0.012);
    col = lerp(col, metal * 1.1 * light, mRim * onDial);
    col = lerp(col, lume * 0.92, mFill * onDial);
    glowField = max(glowField, mFill * onDial);

    // Hands.
    float hourA = hour / 12.0 * TAU;
    float minA = minute / 60.0 * TAU;
    float2 hp = rot2(p, hourA);
    float2 mhp = rot2(p, minA);
    float hs = sword(rot2(p - float2(0.012, -0.018), hourA), 0.5, 0.1);
    float ms = sword(rot2(p - float2(0.014, -0.022), minA), 0.74, 0.075);
    float shadow = max(1.0 - smoothstep(-px * 3.0, px * 3.0, hs), 1.0 - smoothstep(-px * 3.0, px * 3.0, ms));
    col *= 1.0 - shadow * 0.45 * onDial;
    float hd = sword(hp, 0.5, 0.1);
    float md = sword(mhp, 0.74, 0.075);
    float hFill = 1.0 - smoothstep(-px, px, hd);
    float hLume = 1.0 - smoothstep(-px, px, hd + 0.014);
    float mFillH = 1.0 - smoothstep(-px, px, md);
    float mLumeH = 1.0 - smoothstep(-px, px, md + 0.012);
    col = lerp(col, metal * (1.0 + 0.2 * light), hFill);
    col = lerp(col, lume, hLume * step(0.02, hp.y));
    col = lerp(col, metal * (1.05 + 0.2 * light), mFillH);
    col = lerp(col, lume, mLumeH * step(0.02, mhp.y));
    glowField = max(glowField, max(hLume * step(0.02, hp.y), mLumeH * step(0.02, mhp.y)));

    // Pin.
    float pin = 1.0 - smoothstep(0.045 - px, 0.045 + px, r);
    col = lerp(col, metal * 1.25, pin);
    col = lerp(col, metal * 0.5, 1.0 - smoothstep(0.014 - px, 0.014 + px, r));

    // Lume glow.
    float nearMask = max(max(exp(-max(0.0, marker) * 28.0), exp(-max(0.0, hd + 0.014) * 30.0)), exp(-max(0.0, md + 0.012) * 30.0));
    col += lume * nearMask * 0.22 * glow * onDial;
    col += lume * glowField * 0.12 * glow;

    return float4(col * alpha, alpha) * opacity;
}
