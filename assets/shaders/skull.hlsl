// SPDX-License-Identifier: GPL-3.0-or-later
// A skull, front on, engraved: bone shaded with an engraver's hatching
// (crossed in the deepest shadow) and outlined in ink, built from SDFs
// (cranium, cheekbones, maxilla, mandible, sockets, nose, teeth) with
// optional witchfire in the sockets. Premultiplied.

cbuffer Uniforms : register(b0)
{
    float4 boneColor;
    float4 inkColor;
    float4 fireColor;
    float itemWidth;
    float itemHeight;
    float glow;        // 0..1, the fire in the sockets
    float hatch;       // px between hatching lines
    float lineScale;   // px of ink per item px, at least
    float worn;        // 0..1, cracks and wear on the bone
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

float2 rot2(float2 v, float a)
{
    float c = cos(a);
    float s = sin(a);
    return float2(c * v.x - s * v.y, s * v.x + c * v.y);
}

float sdEllipse(float2 p, float2 c, float2 r)
{
    float2 q = (p - c) / r;
    float k = length(q);
    return (k - 1.0) * min(r.x, r.y) / max(0.35, 0.5 + 0.5 * k);
}

float sdBox(float2 p, float2 c, float2 b, float r)
{
    float2 d = abs(p - c) - b + r;
    return length(max(d, float2(0.0, 0.0))) + min(max(d.x, d.y), 0.0) - r;
}

float sdTrapezoid(float2 p, float r1, float r2, float h)
{
    float2 k1 = float2(r2, h);
    float2 k2 = float2(r2 - r1, 2.0 * h);
    p.x = abs(p.x);
    float2 ca = float2(p.x - min(p.x, (p.y < 0.0) ? r1 : r2), abs(p.y) - h);
    float2 cb = p - k1 + k2 * clamp(dot(k1 - p, k2) / dot(k2, k2), 0.0, 1.0);
    float s = (cb.x < 0.0 && ca.y < 0.0) ? -1.0 : 1.0;
    return s * sqrt(min(dot(ca, ca), dot(cb, cb)));
}

float smin(float a, float b, float k)
{
    float h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return lerp(b, a, h) - k * h * (1.0 - h);
}

float smax(float a, float b, float k)
{
    return -smin(-a, -b, k);
}

float maxilla(float2 p)
{
    return sdTrapezoid(p - float2(0.0, 0.44), 0.44, 0.3, 0.2) - 0.05;
}

float mandible(float2 p)
{
    float m = sdTrapezoid(p - float2(0.0, 0.8), 0.34, 0.2, 0.16) - 0.08;
    float angles = sdEllipse(float2(abs(p.x), p.y), float2(0.33, 0.7), float2(0.11, 0.12));
    return smin(m, angles, 0.08);
}

float outline(float2 p)
{
    float cranium = sdEllipse(p, float2(0.0, -0.32), float2(0.78, 0.74));
    cranium = smax(cranium, -sdEllipse(float2(abs(p.x), p.y), float2(0.95, 0.12), float2(0.2, 0.3)), 0.08);
    float cheeks = sdEllipse(float2(abs(p.x), p.y), float2(0.5, 0.2), float2(0.27, 0.17));
    float d = smin(cranium, cheeks, 0.12);
    d = smin(d, maxilla(p), 0.1);
    d = smin(d, mandible(p), 0.05);
    return d;
}

float sockets(float2 p)
{
    float2 q = float2(abs(p.x), p.y) - float2(0.33, 0.08);
    q = rot2(q, -0.22);
    float e = sdEllipse(q, float2(0.0, 0.0), float2(0.21, 0.175));
    return smax(e, -(q.y + 0.155), 0.05);
}

float nose(float2 p)
{
    float t = sdTrapezoid(p - float2(0.0, 0.36), 0.03, 0.11, 0.11) - 0.035;
    float notch = length(p - float2(0.0, 0.5)) - 0.035;
    return smax(t, -notch, 0.02);
}

float2 mouth(float2 p)
{
    return float2(p.x, p.y + 0.45 * p.x * p.x);
}

float teethBand(float2 p)
{
    float2 q = mouth(p);
    return sdBox(q, float2(0.0, 0.665), float2(0.25, 0.085), 0.045);
}

float teethGaps(float2 p, float px)
{
    float2 q = mouth(p);
    float w = 0.072 * (1.0 - 0.35 * smoothstep(0.08, 0.26, abs(q.x)));
    float gx = abs(frac(q.x / w + 0.5) - 0.5) * w;
    float row = abs(q.y - 0.665);
    return min(gx, row) - px * 0.6;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 p = (input.texCoord - 0.5) * float2(2.0, 2.4);
    float px = 2.0 / max(res.x, 1.0);
    float ink = px * max(1.0, lineScale);

    float d = outline(p);
    float hs = sockets(p);
    float hn = nose(p);
    float holes = min(hs, hn);
    float body = smax(d, -holes, 0.02);

    float hgt = sqrt(clamp(-d / 0.5, 0.0, 1.0)) - 0.6 * (1.0 - smoothstep(0.0, 0.16, holes));
    float2 e = float2(0.01, 0.0);
    float hx = sqrt(clamp(-outline(p + e.xy) / 0.5, 0.0, 1.0)) - 0.6 * (1.0 - smoothstep(0.0, 0.16, min(sockets(p + e.xy), nose(p + e.xy))));
    float hy = sqrt(clamp(-outline(p + e.yx) / 0.5, 0.0, 1.0)) - 0.6 * (1.0 - smoothstep(0.0, 0.16, min(sockets(p + e.yx), nose(p + e.yx))));
    float3 n = normalize(float3(-(hx - hgt) / e.x, -(hy - hgt) / e.x, 3.2));
    float3 l = normalize(float3(-0.55, -0.7, 0.6));
    float shade = clamp(dot(n, l) * 1.15, 0.0, 1.0);
    shade *= 1.0 - 0.35 * (1.0 - smoothstep(0.0, 0.12, abs(p.y - 0.47))) * smoothstep(0.22, 0.42, abs(p.x));
    shade *= 1.0 - 0.3 * smoothstep(0.55, 0.85, abs(p.x)) * step(p.y, 0.3);

    // Hatching.
    float sp = max(hatch, 2.0) * px;
    float h1 = abs(frac((p.x + p.y) / sp) - 0.5) * sp;
    float h2 = abs(frac((p.x - p.y) / sp) - 0.5) * sp;
    float dark = 1.0 - shade;
    float w1 = sp * 0.5 * smoothstep(0.32, 0.95, dark) * 0.8;
    float w2 = sp * 0.5 * smoothstep(0.62, 1.0, dark) * 0.7;
    float hatchInk = max(1.0 - smoothstep(w1 - px * 0.5, w1 + px * 0.5, h1), 1.0 - smoothstep(w2 - px * 0.5, w2 + px * 0.5, h2));
    hatchInk *= step(0.001, w1);

    // Wear.
    float wear = worn;
    float crackLine = abs(p.x - 0.12 - 0.08 * sin(p.y * 9.0) - 0.04 * noise(p * 14.0));
    float crack = wear * (1.0 - smoothstep(ink * 0.6, ink * 1.6, crackLine)) * smoothstep(-0.2, -0.75, p.y) * step(-0.95, p.y);
    float pits = wear * smoothstep(0.86, 0.92, noise(p * 30.0) * 0.6 + noise(p * 61.0) * 0.4) * 0.35;

    // Teeth & detail lines.
    float tb = teethBand(p);
    float gaps = teethGaps(p, ink);
    float teethInk = (1.0 - smoothstep(-ink * 0.5, ink * 0.5, gaps)) * (1.0 - smoothstep(-ink, ink, tb));
    float teethEdge = 1.0 - smoothstep(ink * 0.5, ink * 1.5, abs(tb));

    float jawLine = abs(mandible(p));
    float jawInk = (1.0 - smoothstep(ink * 0.5, ink * 1.4, jawLine)) * step(0.6, p.y) * step(0.29, abs(p.x)) * 0.9;
    float cheekLine = abs(sdEllipse(float2(abs(p.x), p.y), float2(0.5, 0.2), float2(0.27, 0.17)));
    float cheekInk = (1.0 - smoothstep(ink * 0.5, ink * 1.3, cheekLine)) * step(0.26, p.y) * step(0.4, abs(p.x)) * 0.8;

    float edge = 1.0 - smoothstep(ink * 0.6, ink * 1.8, abs(body));
    float inkA = max(max(edge, hatchInk * 0.85), max(max(teethInk, teethEdge * 0.9), max(jawInk, cheekInk)));
    inkA = max(inkA, max(crack, pits));

    float inside = 1.0 - smoothstep(-px, px, body);
    float inHole = 1.0 - smoothstep(-px, px, holes);
    float silhouette = 1.0 - smoothstep(-px, px, d);

    float3 bone = boneColor.rgb * (0.82 + 0.22 * shade) * (0.95 + 0.08 * noise(p * 9.0));
    float3 col = lerp(bone, inkColor.rgb, inkA);
    float3 hole = inkColor.rgb * (0.6 + 0.4 * smoothstep(-0.12, 0.0, holes));
    col = lerp(col, hole, inHole);
    float a = max(inside, inHole * silhouette);

    // Witchfire in the sockets.
    float2 q = float2(abs(p.x) - 0.33, p.y - 0.1);
    float r = length(q * float2(1.0, 1.25));
    float core = exp(-r * r * 260.0);
    float halo = exp(-r * r * 26.0) * 0.55;
    float fire = glow * clamp(core + halo, 0.0, 1.0);
    float3 fireCol = lerp(fireColor.rgb, float3(1.0, 0.96, 0.85), core * 0.7);
    col = lerp(col, fireCol, fire * (inHole * 0.95 + (1.0 - inHole) * 0.35 * smoothstep(0.3, 0.0, r)));
    float spill = glow * exp(-r * r * 9.0) * 0.4 * (1.0 - a);
    col = lerp(col, fireColor.rgb, spill / max(a + spill, 1e-4));
    a = a + spill * (1.0 - a);

    return float4(col * a, a) * opacity;
}
