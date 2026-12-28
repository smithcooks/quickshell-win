// SPDX-License-Identifier: GPL-3.0-or-later
// Abyss desktop theme: the wallpaper sunk under the sea. `source` is the
// wallpaper as drawn; it's refracted a touch and seen through water that soaks
// up red first, then green, and fills with its own blue-green haze.
// Static: no time uniform; `flood` rises the waterline on switch-on.

cbuffer Uniforms : register(b0)
{
    float4 glowColor;   // bioluminescence
    float4 lumeColor;   // sea-glow
    float4 waterColor;  // the water's own colour
    float4 sunColor;    // light from the surface
    float itemWidth;
    float itemHeight;
    float depth;        // 0 surface .. 1 the trenches
    float flood;        // 0..1 the water rising as it switches on
    float lineScale;    // > 1 when drawn scaled down
    float opacity;
    float2 _pad0;
};

Texture2D source : register(t0);
SamplerState linearSampler : register(s0);

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

float hash(float2 p)
{
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float2 hash2(float2 p)
{
    return frac(sin(float2(dot(p, float2(127.1, 311.7)), dot(p, float2(269.5, 183.3)))) * 43758.5453);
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
    for (int i = 0; i < 4; i++)
    {
        v += a * noise(p);
        p = p * 2.03 + float2(17.3, 9.1);
        a *= 0.5;
    }
    return v;
}

// Distance to the nearest cell border of a jittered grid.
float border(float2 p)
{
    float2 g = floor(p);
    float2 f = frac(p);
    float d1 = 8.0;
    float d2 = 8.0;
    for (int j = -1; j <= 1; j++)
    {
        for (int i = -1; i <= 1; i++)
        {
            float2 o = float2((float)i, (float)j);
            float2 r = o + hash2(g + o) * 0.9 + 0.05 - f;
            float d = dot(r, r);
            if (d < d1)
            {
                d2 = d1;
                d1 = d;
            }
            else if (d < d2)
            {
                d2 = d;
            }
        }
    }
    return sqrt(d2) - sqrt(d1);
}

// Caustic light net.
float caustics(float2 p)
{
    float2 w = p + 0.8 * float2(fbm(p * 0.45), fbm(p * 0.45 + 5.2)) - 0.4;
    float a = exp(-border(w) * 17.0);
    float b = exp(-border(w * 1.7 + 3.7) * 19.0);
    return a * 0.7 + b * 0.35 + a * b * 0.8;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 uv = input.texCoord;
    float2 duvdx = ddx(uv);
    float2 duvdy = ddy(uv);
    float2 res = float2(itemWidth, itemHeight);
    float aspect = res.x / max(1.0, res.y);
    float2 sp = float2(uv.x * aspect, uv.y);
    float d = clamp(depth, 0.0, 1.0);
    float px = 1.0 / max(1.0, res.y);

    float4 dry = source.Sample(linearSampler, uv);

    // The waterline, rising as the theme comes on.
    float level = 1.06 - flood * 1.18;
    float surf = level + 0.012 * sin(uv.x * 17.0 + 1.3) + 0.006 * sin(uv.x * 43.0 + 0.4);
    float under = smoothstep(surf - px, surf + px, uv.y);
    if (under <= 0.0)
    {
        return dry * opacity;
    }

    // Refraction: the picture swims a little.
    float2 wob = float2(fbm(sp * 3.1 + 2.0), fbm(sp * 3.1 + 7.3)) - 0.5;
    float3 wall = source.SampleGrad(linearSampler, clamp(uv + wob * 0.006, 0.0, 1.0), duvdx, duvdy).rgb;

    // Water between us and the picture.
    float path = lerp(0.35, 2.4, d) + uv.y * lerp(0.35, 0.9, d);
    float3 absorb = float3(0.6, 0.17, 0.09);
    float3 through = exp(-absorb * path * 1.35);
    float ambient = lerp(1.0, 0.5, d > 0.0 ? pow(d, 0.8) : 0.0);
    float3 haze = waterColor.rgb * (1.0 - exp(-0.85 * path)) * lerp(1.15, 0.45, d);
    float3 col = wall * through * ambient + haze;

    // Daylight from the surface, fading with depth.
    float invD = 1.0 - d;
    float day = invD > 0.0 ? pow(invD, 1.6) : 0.0;
    col += sunColor.rgb * exp(-uv.y * 5.5) * 0.16 * day;
    float2 src = float2(0.38 * aspect, -0.35);
    float2 toSrc = sp - src;
    float ang = (toSrc.x == 0.0 && toSrc.y == 0.0) ? 0.0 : atan2(toSrc.x, toSrc.y);
    float sn1 = noise(float2(ang * 16.0, 0.5));
    float sn2 = noise(float2(ang * 41.0, 3.0));
    float shafts = (sn1 * sn1 * sn1) * 0.8 + (sn2 * sn2 * sn2 * sn2) * 0.5;
    shafts *= smoothstep(1.4, 0.1, length(toSrc)) * smoothstep(-0.1, 0.25, uv.y + 0.1);
    col += sunColor.rgb * shafts * 0.2 * day;
    float net = caustics(sp * float2(4.6, 6.2) + float2(0.0, uv.y * 1.5));
    col += sunColor.rgb * net * 0.1 * day * smoothstep(0.8, 0.0, uv.y);

    // Marine snow.
    float2 g = sp * 70.0;
    float2 cell = floor(g);
    float2 h = hash2(cell);
    float fleck = step(0.93, hash(cell + 11.0)) * smoothstep(0.09, 0.0, length(frac(g) - h));
    float2 g2 = sp * 17.0;
    float2 cell2 = floor(g2);
    float blur = step(0.88, hash(cell2 + 4.0)) * smoothstep(0.28, 0.0, length(frac(g2) - hash2(cell2 + 2.0)));
    float snowLight = lerp(0.5, 0.18, d);
    col += lumeColor.rgb * 0.15 * (fleck * 0.9 + blur * 0.28) * snowLight + float3(0.8, 0.8, 0.8) * fleck * 0.12 * snowLight;

    // Bioluminescence.
    float2 g3 = sp * 26.0;
    float2 cell3 = floor(g3);
    float r3 = hash(cell3 + 21.0);
    float lit = step(1.0 - 0.07 * smoothstep(0.25, 1.0, d), r3);
    float dist3 = length(frac(g3) - hash2(cell3 + 8.0) * 0.8 - 0.1);
    float3 tint = lerp(glowColor.rgb, lumeColor.rgb, step(0.5, hash(cell3 + 3.0)));
    float spark = lit * (exp(-dist3 * 38.0) * 1.1 + exp(-dist3 * 9.0) * 0.18);
    col += tint * spark * smoothstep(0.2, 0.9, d) * 0.9;

    // Porthole vignette.
    float2 c = (uv - 0.5) * float2(aspect / 1.6, 1.0);
    col *= 1.0 - smoothstep(0.45, 1.05, length(c)) * lerp(0.28, 0.45, d);

    // Meniscus while the water rises.
    float lineMask = exp(-abs(uv.y - surf) / (2.5 * px * lineScale)) * step(flood, 0.999);
    col = lerp(col, sunColor.rgb, lineMask * 0.55);

    float3 outc = lerp(dry.rgb, col, under);
    return float4(outc, 1.0) * opacity;
}
