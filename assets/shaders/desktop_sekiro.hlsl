// SPDX-License-Identifier: GPL-3.0-or-later
// The season falling over the wallpaper for the Sekiro desktop theme:
// sakura petals in spring, fireflies in summer, maple leaves in autumn and
// snow in winter (`fall` 0..3), a low mist along the foot, and the bottom
// corners shaded. Premultiplied.

cbuffer Uniforms : register(b0)
{
    float4 mistColor;
    float4 tintA;       // the season's colours
    float4 tintB;
    float itemWidth;
    float itemHeight;
    float boot;         // 0..1 as the theme switches on
    float lineScale;    // screen px per layer px, inverted (previews)
    float fall;         // 0 sakura, 1 fireflies, 2 maple leaves, 3 snow
    float drift;        // px fallen since the start
    float chrome;       // 1 with the mist and the shading, 0 without
    float unit;         // layout scale
    float opacity;
    float3 _pad0;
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

// A petal at p: an egg narrowing to its base, a notch at its broad end.
float petal(float2 p)
{
    p.y += 0.15;
    float w = 0.36 + 0.24 * clamp(p.y + 0.5, 0.0, 1.0);
    float d = length(float2(p.x / w, p.y / 0.62)) - 1.0;
    float notch = length(float2(p.x * 2.2, p.y - 0.62)) - 0.16;
    return max(d, -notch);
}

// A maple leaf: seven pointed lobes round a heart, on a short stem.
float maple(float2 p)
{
    float a = (p.x == 0.0 && p.y == 0.0) ? 0.0 : atan2(p.x, -p.y);
    float r = length(p);
    float lobes = abs(cos(a * 3.5));
    float lobePow = lobes > 0.0 ? pow(lobes, 2.5) : 0.0;
    float bound = 0.36 + 0.5 * lobePow * smoothstep(3.1, 1.8, abs(a));
    float leaf = r - bound;
    float stem = max(abs(p.x) - 0.04, max(-p.y, p.y - 0.62));
    return min(leaf, stem);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 uv = input.texCoord;
    float aspect = res.x / res.y;
    float2 frag = uv * res;
    float bootClamped = clamp(boot, 0.0, 1.0);
    int fallMode = (int)(fall + 0.5);
    float lw = max(1.0, lineScale);
    float unitSafe = max(unit, 0.05);

    // Mist along the foot.
    float2 q = float2(uv.x * aspect, uv.y) * 2.2;
    float wisp = fbm(q + float2(fbm(q * 0.7 + 3.0) * 1.4, 0.0));
    float low = smoothstep(0.62, 1.0, uv.y + (wisp - 0.5) * 0.18);
    float mist = low * smoothstep(0.32, 0.75, wisp) * 0.22 * smoothstep(0.0, 0.8, bootClamped) * chrome;

    // Shade for the HUD in the bottom corners, and a vignette.
    float2 bl = (uv - float2(0.0, 1.0)) * float2(aspect, 1.0);
    float2 br = (uv - float2(1.0, 1.0)) * float2(aspect, 1.0);
    float corner = max(1.0 - smoothstep(0.08, 0.5, length(bl * float2(0.8, 1.6))),
                       1.0 - smoothstep(0.08, 0.55, length(br * float2(0.75, 1.5))));
    float shade = corner * 0.34 * bootClamped * chrome;
    float2 c = uv - 0.5;
    float vig = smoothstep(0.45, 0.9, length(c * float2(aspect * 0.78, 1.0))) * 0.24 * bootClamped * chrome;

    // The season, caught in the air.
    float edge = max(1.0 - smoothstep(0.0, 0.26, min(uv.x, 1.0 - uv.x)), 1.0 - smoothstep(0.0, 0.3, uv.y));
    float3 col = float3(0.0, 0.0, 0.0);
    float cover = 0.0;
    for (int li = 0; li < 2; li++)
    {
        float cell = (li == 0 ? 92.0 : 57.0) * unitSafe;
        float depthVal = li == 0 ? 1.0 : 0.6;
        float2 g = (frag + float2(-18.0, -60.0) * (1.0 - bootClamped) * depthVal - float2(0.3, 1.0) * drift * depthVal) / cell;
        float2 id = floor(g) + (float)li * 41.3;
        float chance = hash(id + 0.17);
        float want = lerp(0.03, li == 0 ? 0.38 : 0.26, edge);
        if (fallMode == 1)
            want = lerp(0.04, 0.22, max(edge, smoothstep(0.5, 1.0, uv.y)));
        if (chance > want)
            continue;
        float2 at = (floor(g) + float2(hash(id + 1.3), hash(id + 5.1)) * 0.76 + 0.12) * cell;
        float size = (li == 0 ? 7.5 : 5.0) * (0.7 + 0.6 * hash(id + 2.2)) * lw * unitSafe;
        if (fallMode == 0)
            size *= 1.55;
        else if (fallMode == 3)
            size *= 0.85;
        float2 d = (frag - at) / size;
        float spin = hash(id + 3.9) * 6.2832;
        float tone = hash(id + 7.7);
        float soft = (li == 0 ? 0.08 : 0.16) + 0.1 * hash(id + 9.1);
        float a = 0.0;
        float3 tint;
        if (fallMode == 0)
        {
            float2 pd = rot2(d, spin);
            pd.y /= 0.75 + 0.25 * abs(sin(spin * 2.0));
            a = smoothstep(soft, -soft, petal(pd));
            tint = lerp(tintA.rgb, tintB.rgb, tone) * (0.92 + 0.12 * smoothstep(0.3, -0.5, pd.y));
            a *= 0.8;
        }
        else if (fallMode == 1)
        {
            float r = length(d);
            float core = exp(-r * r * 3.5);
            float halo = exp(-r * 0.9) * 0.32;
            a = clamp(core + halo, 0.0, 1.0) * (0.45 + 0.55 * tone);
            tint = lerp(tintA.rgb, tintB.rgb, core);
        }
        else if (fallMode == 2)
        {
            float2 md = rot2(d, spin) * 0.62;
            md.y /= 0.7 + 0.3 * abs(cos(spin * 1.7));
            float m = maple(md);
            a = smoothstep(soft * 0.6, -soft * 0.6, m);
            float ma = (md.x == 0.0 && md.y == 0.0) ? 0.0 : atan2(md.x, -md.y);
            float vein = smoothstep(0.035, 0.0, abs(sin(ma * 3.5)) * length(md)) * 0.25;
            tint = lerp(tintA.rgb, tintB.rgb, tone) * (0.85 + 0.25 * smoothstep(0.5, 0.0, length(md)) - vein);
            a *= 0.86;
        }
        else
        {
            float r = length(d) * (0.8 + 0.4 * tone);
            a = smoothstep(0.9, 0.2 - soft, r) * (0.5 + 0.5 * tone);
            tint = lerp(tintA.rgb, tintB.rgb, tone);
        }
        a *= smoothstep(0.1 + 0.25 * (float)li, 0.9, bootClamped);
        col = col * (1.0 - a) + tint * a;
        cover = cover + a * (1.0 - cover);
    }

    // Mist and shade beneath the season.
    float dark = clamp(shade + vig, 0.0, 1.0);
    float3 under = mistColor.rgb * mist;
    float underA = clamp(mist + dark, 0.0, 1.0);
    float3 rgb = col + under * (1.0 - cover);
    float aOut = cover + underA * (1.0 - cover);
    return float4(rgb, aOut) * opacity;
}
