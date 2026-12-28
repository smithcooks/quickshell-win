// SPDX-License-Identifier: GPL-3.0-or-later
// A heater shield painted with arms: field, ordinary (chevron, bend, fess,
// pale, cross, saltire, or chief), charges (mullets, roundels, crescents,
// annulets, or lozenges), bowed wood lighting, steel rim, and wear.

cbuffer Uniforms : register(b0)
{
    float4 fieldColor;
    float4 metalColor;   // the ordinary
    float4 chargeColor;
    float4 rimColor;
    float4 glowColor;
    float itemWidth;
    float itemHeight;
    float ordinary;      // 0 none .. 7 chief
    float charge;        // 0 none .. 5 lozenge
    float lone;          // 1: a single large charge
    float rim;           // rim width, px (0: none)
    float worn;          // 0..1
    float glow;          // 0..1, gilt light over the whole
    float seed;          // varies the wear
    float opacity;
    float2 _pad0;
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

float heater(float2 p, float hs)
{
    float y0 = max(0.12 * hs, hs - 0.866);
    float k = (hs - y0) / 0.866;
    float2 q = float2(p.x, y0 + (p.y - y0) / k);
    float lens = max(length(q - float2(0.5, y0)), length(q - float2(-0.5, y0))) - 1.0;
    lens *= min(k, 1.0);
    float body = max(abs(p.x) - 0.5, -p.y);
    return max(body, min(p.y - y0, lens));
}

float band(float2 p, float2 a, float2 dir)
{
    float2 d = p - a;
    return abs(d.x * dir.y - d.y * dir.x);
}

float star5(float2 p, float r, float rf)
{
    static const float2 k1 = float2(0.809016994375, -0.587785252292);
    static const float2 k2 = float2(-0.809016994375, 0.587785252292);
    p.x = abs(p.x);
    p -= 2.0 * max(dot(k1, p), 0.0) * k1;
    p -= 2.0 * max(dot(k2, p), 0.0) * k2;
    p.x = abs(p.x);
    p.y -= r;
    float2 ba = rf * float2(-k1.y, k1.x) - float2(0.0, 1.0);
    float h = clamp(dot(p, ba) / dot(ba, ba), 0.0, r);
    return length(p - ba * h) * sign(p.y * ba.x - p.x * ba.y);
}

float chargeAt(float2 p, float2 c, float r, int kind)
{
    float2 q = p - c;
    if (kind == 1)
        return star5(float2(q.x, -q.y), r, 0.42);
    if (kind == 2)
        return length(q) - r * 0.82;
    if (kind == 3)
    {
        float outer = length(q) - r * 0.86;
        float inner = length(q - float2(0.0, -r * 0.34)) - r * 0.68;
        return max(outer, -inner);
    }
    if (kind == 4)
        return abs(length(q) - r * 0.64) - r * 0.2;
    if (kind == 5)
    {
        float2 a = abs(q) / float2(0.62 * r, r);
        return (a.x + a.y - 1.0) * 0.6 * r;
    }
    return 1.0;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float w = res.x;
    float hs = res.y / w;
    float2 p = float2(input.texCoord.x - 0.5, input.texCoord.y * hs);
    float px = 1.0 / w;
    int ord = (int)(ordinary + 0.5);
    int kind = (int)(charge + 0.5);

    float d = heater(p, hs);
    float wear = clamp(worn, 0.0, 1.0);
    for (int i = 0; i < 4; i++)
    {
        float fi = (float)i;
        float2 nick = float2(hash(float2(fi, seed)) - 0.5, hash(float2(seed, fi + 3.0)) * hs * 0.8);
        nick.x = (nick.x < 0.0 ? -0.5 : 0.5);
        if (i == 3)
            nick = float2(hash(float2(fi, seed + 7.0)) * 0.8 - 0.4, 0.0);
        float rn = (0.012 + 0.02 * hash(float2(fi + 9.0, seed))) * wear;
        d = max(d, -(length(p - nick) - rn));
    }
    float alpha = 1.0 - smoothstep(-px, px, d);
    if (alpha <= 0.0)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    float rimW = rim * px;
    float inRim = rimW > 0.0 ? smoothstep(-rimW - px, -rimW + px, d) : 0.0;

    // The arms.
    float3 col = fieldColor.rgb;
    float cy = 0.44 * hs;
    float ordMask = 0.0;
    float bw = 0.12;
    if (ord == 1)
    {
        float2 apex = float2(0.0, 0.3 * hs);
        float2 dl = normalize(float2(-0.5, 0.48 * hs));
        float2 dr = normalize(float2(0.5, 0.48 * hs));
        float l = p.x <= 0.0 ? band(p, apex, dl) : band(p, apex, dr);
        ordMask = 1.0 - smoothstep(0.105 - px, 0.105 + px, l);
    }
    else if (ord == 2)
    {
        float2 dir = normalize(float2(1.0, 0.85 * hs));
        ordMask = 1.0 - smoothstep(bw - px, bw + px, band(p, float2(-0.5, 0.0), dir));
    }
    else if (ord == 3)
    {
        ordMask = 1.0 - smoothstep(bw - px, bw + px, abs(p.y - cy));
    }
    else if (ord == 4)
    {
        ordMask = 1.0 - smoothstep(bw - px, bw + px, abs(p.x));
    }
    else if (ord == 5)
    {
        float c = min(abs(p.x), abs(p.y - cy));
        ordMask = 1.0 - smoothstep(0.1 - px, 0.1 + px, c);
    }
    else if (ord == 6)
    {
        float2 ctr = float2(0.0, cy);
        float a = band(p, ctr, normalize(float2(-0.5, -cy)));
        float b = band(p, ctr, normalize(float2(0.5, -cy)));
        ordMask = 1.0 - smoothstep(0.1 - px, 0.1 + px, min(a, b));
    }
    else if (ord == 7)
    {
        ordMask = 1.0 - smoothstep(0.3 * hs - px, 0.3 * hs + px, p.y);
    }
    col = lerp(col, metalColor.rgb, ordMask);

    if (kind > 0)
    {
        float cd = 1.0;
        if (lone > 0.5)
        {
            cd = chargeAt(p, float2(0.0, 0.42 * hs), 0.3, kind);
        }
        else if (ord == 0)
        {
            cd = min(min(chargeAt(p, float2(-0.2, 0.26 * hs), 0.12, kind), chargeAt(p, float2(0.2, 0.26 * hs), 0.12, kind)),
                     chargeAt(p, float2(0.0, 0.62 * hs), 0.12, kind));
        }
        else if (ord == 1)
        {
            cd = min(min(chargeAt(p, float2(-0.26, 0.19 * hs), 0.095, kind), chargeAt(p, float2(0.26, 0.19 * hs), 0.095, kind)),
                     chargeAt(p, float2(0.0, 0.68 * hs), 0.095, kind));
        }
        else if (ord == 2)
        {
            cd = min(chargeAt(p, float2(0.22, 0.2 * hs), 0.1, kind), chargeAt(p, float2(-0.2, 0.7 * hs), 0.1, kind));
        }
        else if (ord == 3)
        {
            cd = min(min(chargeAt(p, float2(-0.22, 0.17 * hs), 0.09, kind), chargeAt(p, float2(0.22, 0.17 * hs), 0.09, kind)),
                     chargeAt(p, float2(0.0, 0.72 * hs), 0.09, kind));
        }
        else if (ord == 4)
        {
            cd = min(chargeAt(p, float2(-0.3, 0.42 * hs), 0.085, kind), chargeAt(p, float2(0.3, 0.42 * hs), 0.085, kind));
        }
        else if (ord == 5)
        {
            cd = min(min(chargeAt(p, float2(-0.28, 0.19 * hs), 0.08, kind), chargeAt(p, float2(0.28, 0.19 * hs), 0.08, kind)),
                     min(chargeAt(p, float2(-0.22, 0.7 * hs), 0.075, kind), chargeAt(p, float2(0.22, 0.7 * hs), 0.075, kind)));
        }
        else if (ord == 6)
        {
            cd = min(min(chargeAt(p, float2(0.0, 0.12 * hs), 0.075, kind), chargeAt(p, float2(0.0, 0.76 * hs), 0.075, kind)),
                     min(chargeAt(p, float2(-0.33, cy), 0.075, kind), chargeAt(p, float2(0.33, cy), 0.075, kind)));
        }
        else if (ord == 7)
        {
            cd = min(min(chargeAt(p, float2(-0.25, 0.145 * hs), 0.075, kind), chargeAt(p, float2(0.0, 0.145 * hs), 0.075, kind)),
                     chargeAt(p, float2(0.25, 0.145 * hs), 0.075, kind));
        }
        col = lerp(col, chargeColor.rgb, 1.0 - smoothstep(-px, px, cd));
    }

    // Paint on a curved board.
    float grain = noise(p * float2(30.0, 90.0) + seed) * 0.5 + noise(p * 140.0) * 0.5;
    col *= 0.94 + 0.1 * grain;
    float bow = p.x / 0.5;
    float bowArg = (bow + 0.45) * 2.2;
    float light = 1.02 - 0.2 * bow - 0.14 * (p.y / hs) + 0.1 * exp(-(bowArg * bowArg));
    col *= light;
    col *= 1.0 - 0.28 * smoothstep(-rimW - 0.06, -rimW, d);

    // Scratches.
    for (int si = 0; si < 7; si++)
    {
        float fi = (float)si;
        float2 a = float2(hash(float2(fi, seed + 1.0)) - 0.5, hash(float2(fi + 2.0, seed)) * hs);
        float ang = hash(float2(seed, fi * 1.7)) * 3.14159;
        float2 dir = float2(cos(ang), sin(ang));
        float2 rel = p - a;
        float along = dot(rel, dir);
        float len = 0.06 + 0.12 * hash(float2(fi, fi + seed));
        float s = band(p, a, dir) + max(0.0, abs(along) - len);
        float cut = (1.0 - smoothstep(0.0, 1.5 * px, s)) * step(fi, wear * 7.0);
        col = lerp(col, float3(0.74, 0.66, 0.55) * light, cut * 0.55);
    }

    // The rim.
    if (rimW > 0.0)
    {
        float3 steel = rimColor.rgb;
        float2 e = float2(px * 2.0, 0.0);
        float2 n = normalize(float2(heater(p + e.xy, hs) - heater(p - e.xy, hs), heater(p + e.yx, hs) - heater(p - e.yx, hs)) + float2(1e-6, 1e-6));
        float lit = dot(n, normalize(float2(-0.7, -0.7)));
        float across = clamp(-d / max(rimW, px), 0.0, 1.0);
        float3 r = steel * (0.72 + 0.4 * lit * (1.0 - across) + 0.12 * noise(p * 200.0));
        float litPos = max(0.0, lit);
        float lit2 = litPos * litPos;
        float lit6 = lit2 * lit2 * lit2;
        r = lerp(r, steel * 1.25, lit6 * 0.5);
        col = lerp(col, r, inRim);
        float jointArg = (d + rimW) / (px * 0.9);
        float joint = exp(-(jointArg * jointArg));
        col *= 1.0 - 0.45 * joint;
    }

    col *= 1.0 - 0.55 * (1.0 - smoothstep(-2.0 * px, -0.5 * px, d));
    col += glowColor.rgb * glow * (0.25 + 0.35 * max(0.0, 1.0 - bow));

    return float4(col * alpha, alpha) * opacity;
}
