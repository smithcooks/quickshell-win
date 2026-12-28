// SPDX-License-Identifier: GPL-3.0-or-later
// Over the wallpaper for the Grimoire desktop theme: flakes of ash caught in
// the air, rising embers lit in the witchfire, haze and smoke along the foot,
// and the dark pressing in from the corners. Premultiplied.

cbuffer Uniforms : register(b0)
{
    float4 ashColor;
    float4 fireColor;   // the witchfire
    float4 smokeColor;
    float itemWidth;
    float itemHeight;
    float boot;         // 0..1 as the theme switches on
    float lineScale;    // screen px per layer px, inverted (previews)
    float drift;        // px risen since the start (the lock's, running)
    float chrome;       // 1 with the haze and the dark, 0 without
    float unit;         // layout scale: the lock's thumbnails draw it small
    float opacity;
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

float fbm(float2 p)
{
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 5; i++)
    {
        v += a * noise(p);
        p = p * 2.03 + float2(17.3, 9.1);
        a *= 0.5;
    }
    return v;
}

float2 rot2(float2 v, float a)
{
    float c = cos(a);
    float s = sin(a);
    return float2(c * v.x - s * v.y, s * v.x + c * v.y);
}

// A flake of ash at p (its own frame, about unit size): a torn scrap, curled at one edge.
float flake(float2 p, float seed)
{
    float a = (p.x == 0.0 && p.y == 0.0) ? 0.0 : atan2(p.y, p.x);
    float r = length(p);
    float edge = 0.62 + 0.22 * sin(a * 3.0 + seed * 6.0) + 0.14 * sin(a * 5.0 + seed * 11.0);
    return r - edge;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 uv = input.texCoord;
    float aspect = res.x / res.y;
    float2 frag = uv * res;
    float bootClamped = clamp(boot, 0.0, 1.0);
    float lw = max(1.0, lineScale);
    float unitSafe = max(unit, 0.05);

    // The dark at the edges.
    float2 c = uv - 0.5;
    float ragged = (fbm(uv * float2(aspect, 1.0) * 2.6 + 4.0) - 0.5) * 0.32;
    float dark = smoothstep(0.42, 0.98, length(c * float2(aspect * 0.72, 1.0)) + ragged) * 0.42;
    float2 bl = (uv - float2(0.0, 1.0)) * float2(aspect, 1.0);
    float2 br = (uv - float2(1.0, 1.0)) * float2(aspect, 1.0);
    float corner = max(1.0 - smoothstep(0.06, 0.52, length(bl * float2(0.8, 1.5))),
                       1.0 - smoothstep(0.06, 0.5, length(br * float2(0.8, 1.5))));
    dark = clamp(dark + corner * 0.36, 0.0, 0.85) * bootClamped * chrome;

    // Witchfire haze and smoke along the foot.
    float2 q = float2(uv.x * aspect, uv.y) * 2.0;
    float wisp = fbm(q + float2(fbm(q * 0.8 + 7.0) * 1.6, 0.0));
    float low = smoothstep(0.7, 1.02, uv.y + (wisp - 0.5) * 0.16);
    float smoke = low * smoothstep(0.38, 0.78, wisp) * 0.2 * smoothstep(0.0, 0.8, bootClamped) * chrome;
    float glowFoot = smoothstep(0.86, 1.0, uv.y) * (0.5 + 0.5 * wisp) * 0.1 * bootClamped * chrome;

    // Ash, caught in the air.
    float edge = max(1.0 - smoothstep(0.0, 0.24, min(uv.x, 1.0 - uv.x)), 1.0 - smoothstep(0.0, 0.32, uv.y));
    float3 col = float3(0.0, 0.0, 0.0);
    float cover = 0.0;
    for (int li = 0; li < 3; li++)
    {
        float cell = (li == 0 ? 124.0 : (li == 1 ? 66.0 : 38.0)) * unitSafe;
        float depthVal = li == 0 ? 1.4 : (li == 1 ? 1.0 : 0.55);
        float2 g = (frag + float2(12.0, -40.0) * (1.0 - bootClamped) * depthVal + float2(0.15, 0.35) * drift * depthVal) / cell;
        float2 id = floor(g) + (float)li * 37.7;
        float want = lerp(li == 0 ? 0.012 : 0.035, li == 0 ? 0.2 : (li == 1 ? 0.36 : 0.3), edge);
        if (hash(id + 0.31) > want)
            continue;
        float2 at = (floor(g) + float2(hash(id + 1.7), hash(id + 4.3)) * 0.76 + 0.12) * cell;
        float size = (li == 0 ? 9.0 : (li == 1 ? 4.6 : 2.0)) * (0.6 + 0.8 * hash(id + 2.9)) * lw * unitSafe;
        float2 d = rot2(frag - at, hash(id + 5.5) * 6.2832) / size;
        d.y /= 0.4 + 0.6 * hash(id + 8.1);
        float f = flake(d, hash(id + 9.7));
        float soft = li == 0 ? 0.55 : (li == 1 ? 0.1 : 0.25);
        float a = smoothstep(soft, -soft, f) * (li == 0 ? 0.2 + 0.16 * hash(id + 3.3) : 0.45 + 0.35 * hash(id + 3.3));
        a *= smoothstep(0.1 + 0.2 * (float)li, 0.9, bootClamped);
        float lit = clamp(0.5 - d.y * 0.5, 0.0, 1.0);
        float3 tint = ashColor.rgb * (0.55 + 0.3 * hash(id + 6.6) + 0.3 * lit);
        if (li == 1 && hash(id + 11.1) < 0.14)
        {
            float rim = smoothstep(-0.3, 0.0, f) * smoothstep(0.1, 0.8, d.x);
            tint = lerp(tint, fireColor.rgb * 1.25, rim * 0.9);
        }
        col = col * (1.0 - a) + tint * a;
        cover = cover + a * (1.0 - cover);
    }

    // Embers rising from below.
    float rising = smoothstep(0.15, 1.0, uv.y);
    {
        float cell = 96.0 * unitSafe;
        float2 g = (frag + float2(0.0, 1.0) * drift + float2(0.0, 50.0) * (1.0 - bootClamped)) / cell;
        float2 id = floor(g) + 91.3;
        float want = lerp(0.02, 0.16, rising) * lerp(1.0, 1.6, edge);
        if (hash(id + 0.77) < want)
        {
            float2 at = (floor(g) + float2(hash(id + 2.1), hash(id + 3.7)) * 0.8 + 0.1) * cell;
            float2 dv = (frag - at) / (lw * unitSafe);
            float r = length(dv);
            float heat = 0.4 + 0.6 * hash(id + 7.3);
            float core = exp(-r * r * 0.55) * heat;
            float halo = exp(-r * 0.42) * 0.22 * heat;
            float trail = exp(-dv.x * dv.x * 0.8) * smoothstep(0.0, 2.0, dv.y) * (1.0 - smoothstep(2.0, 4.0 + 10.0 * heat, dv.y)) * 0.3 * heat;
            float a = clamp(core + halo + trail, 0.0, 1.0) * smoothstep(0.3, 1.0, bootClamped);
            float3 tint = lerp(fireColor.rgb, float3(1.0, 0.93, 0.8), core * 0.55);
            col = col * (1.0 - a) + tint * a;
            cover = cover + a * (1.0 - cover);
        }
    }

    float3 under = smokeColor.rgb * smoke + fireColor.rgb * glowFoot;
    float underA = clamp(smoke + glowFoot + dark, 0.0, 1.0);
    float3 rgb = col + under * (1.0 - cover);
    float aOut = cover + underA * (1.0 - cover);
    return float4(rgb, aOut) * opacity;
}
