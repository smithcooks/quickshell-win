// SPDX-License-Identifier: GPL-3.0-or-later
// Smoke and embers over the wallpaper for the Siege desktop theme: the pall
// of a burning town hanging along the top and sides, the glow of fires below
// the bottom edge lighting it from beneath, and embers carried up on the heat.
// Premultiplied.

cbuffer Uniforms : register(b0)
{
    float4 smokeColor;
    float4 fireColor;
    float4 emberColor;
    float itemWidth;
    float itemHeight;
    float boot;        // 0..1 as the theme switches on
    float lineScale;   // screen px per layer px, inverted (previews)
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

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 uv = input.texCoord;
    float aspect = res.x / res.y;
    float2 frag = uv * res;
    float bootClamped = clamp(boot, 0.0, 1.0);

    // The pall.
    float2 q = float2(uv.x * aspect, uv.y) * 2.4;
    float2 warp = float2(fbm(q + float2(3.1, 0.0)), fbm(q + float2(0.0, 7.7))) - 0.5;
    float billow = fbm(q + warp * 1.6 + float2(0.0, 1.3));
    float top = 1.0 - smoothstep(0.0, 0.46, uv.y + (billow - 0.5) * 0.22);
    float side = (1.0 - smoothstep(0.0, 0.2, min(uv.x, 1.0 - uv.x))) * (1.0 - smoothstep(0.2, 0.75, uv.y)) * 0.6;
    float density = smoothstep(0.3, 0.72, billow) * max(top, side);
    density *= smoothstep(0.0, 0.7, bootClamped);
    float smoke = density * 0.56;

    // Fires below the bottom edge.
    float fromBottom = 1.0 - uv.y;
    float tongues = fbm(float2(uv.x * aspect * 3.2, fromBottom * 2.0 - 0.3));
    float glowBase = 1.0 - smoothstep(0.0, 0.34 + 0.16 * tongues, fromBottom);
    float glow = glowBase * glowBase;
    glow *= 0.55 + 0.7 * tongues;
    glow *= smoothstep(0.1, 0.9, bootClamped);
    float3 fire = fireColor.rgb * glow * 0.2;
    float3 smokeCol = lerp(smokeColor.rgb, fireColor.rgb * 0.5, glow * 0.6);

    // Embers on the heat.
    float3 embers = float3(0.0, 0.0, 0.0);
    float lw = max(1.0, lineScale);
    for (int li = 0; li < 2; li++)
    {
        float cell = li == 0 ? 96.0 : 61.0;
        float2 g = frag / cell;
        float2 id = floor(g) + (float)li * 31.7;
        float chance = hash(id + 0.37);
        float height = 1.0 - (floor(g.y) * cell) / res.y;
        float low = max(0.0, 1.0 - height);
        float low2 = low * low;
        float thresh = li == 0
            ? lerp(0.015, 0.42, low > 0.0 ? pow(low, 2.2) : 0.0)
            : lerp(0.0, 0.3, low2 * low);
        float keep = step(chance, thresh);
        float2 at = (floor(g) + float2(hash(id + 1.3), hash(id + 5.1)) * 0.8 + 0.1) * cell;
        float size = (0.7 + 1.5 * hash(id + 2.2)) * lw;
        float2 d = frag - at;
        float streakLen = (4.0 + 10.0 * hash(id + 8.8)) * lw;
        float along = clamp(d.y / streakLen, 0.0, 1.0);
        float dxNorm = d.x / (size * 0.6);
        float streak = exp(-(dxNorm * dxNorm)) * step(0.0, d.y) * (1.0 - along) * step(d.y, streakLen);
        float pt = exp(-dot(d, d) / (size * size));
        float heat = 0.55 + 0.45 * hash(id + 4.4);
        float e = (pt + streak * 0.45) * keep * heat;
        embers += lerp(emberColor.rgb, float3(1.0, 0.86, 0.5), heat * pt) * e;
    }
    embers *= smoothstep(0.3, 1.0, bootClamped) * 0.9;

    // A little darker at the corners.
    float2 c = uv - 0.5;
    float vig = smoothstep(0.45, 0.85, length(c * float2(aspect * 0.8, 1.0))) * 0.22 * bootClamped;

    float a = clamp(smoke + vig, 0.0, 1.0);
    float3 rgb = smokeCol * smoke + fire + embers;
    return float4(rgb, a) * opacity;
}
