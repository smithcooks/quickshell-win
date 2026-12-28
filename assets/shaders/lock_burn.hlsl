// SPDX-License-Identifier: GPL-3.0-or-later
// The Grimoire lock's way in and out (modules/lock/themes/grimoire/
// GrimoireSurface.qml), and the wallpaper's change in the same theme:
// the picture burns away like a page held to a candle, from its edges and
// a few spots inward along a ragged front, the front glowing with the
// witchfire, the paper just ahead of it scorched brown, flakes of it
// lifting off as ash. `progress` 0 is the picture whole, 1 burnt away
// (what's under it shows through). Premultiplied.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 fireColor;
    float4 hotColor;
    float itemWidth;
    float itemHeight;
    float progress;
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
        p = p * 2.07 + float2(13.1, 7.7);
        a *= 0.5;
    }
    return v;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 uv = input.uv;
    float2 res = float2(max(itemWidth, 1.0), max(itemHeight, 1.0));
    float aspect = res.x / res.y;
    float2 q = float2(uv.x * aspect, uv.y);

    // When each point catches: the edges first (the bottom soonest, as
    // fire climbs), a few spots in the open, all of it ragged.
    float edge = min(min(uv.x, 1.0 - uv.x) * aspect, min(uv.y * 1.25, (1.0 - uv.y) * 0.7));
    float spots = 1.0 - smoothstep(0.0, 0.32, length((uv - float2(0.3, 0.62)) * float2(aspect, 1.0)) - 0.05)
        + 1.0 - smoothstep(0.0, 0.28, length((uv - float2(0.74, 0.35)) * float2(aspect, 1.0)) - 0.03);
    float catchAt = clamp(edge * 1.5, 0.0, 1.0) * 0.62 + fbm(q * 3.2) * 0.5 - spots * 0.22;
    catchAt = clamp(catchAt, 0.0, 1.0);

    // The front sweeps from before the first point catches to past the last.
    float t = progress * 1.3 - 0.15;
    float d = catchAt - t; // < 0 burnt, 0 the front, > 0 still paper
    float px = 1.0 / res.y;
    float glowW = 0.018;
    float scorchW = 0.075;

    float4 paper = sourceTex.Sample(linearSampler, uv);
    // Scorched brown ahead of the front, blackening as it nears.
    float scorch = 1.0 - smoothstep(0.0, scorchW, d);
    float3 col = paper.rgb;
    col = lerp(col, col * float3(0.55, 0.36, 0.22), scorch * 0.85);
    col = lerp(col, float3(0.04, 0.025, 0.02), smoothstep(scorchW * 0.35, 0.0, d) * 0.9);

    // The front, glowing: white-hot at its heart, witchfire round it.
    float front = 1.0 - smoothstep(0.0, glowW, abs(d));
    float hot = 1.0 - smoothstep(0.0, glowW * 0.35, abs(d + glowW * 0.15));
    col = lerp(col, fireColor.rgb * 1.25, front * 0.95);
    col = lerp(col, hotColor.rgb, hot * 0.8);

    // Burnt: gone, but for flakes of ash lifting just behind the front.
    float gone = smoothstep(-px * 1.5, px * 1.5, -d);
    float2 cell = floor(q * 90.0);
    float flake = step(0.82, hash(cell)) * (1.0 - smoothstep(0.0, 0.05, -d)) * gone;
    float a = (1.0 - gone) + flake * 0.85;
    col = lerp(col, lerp(float3(0.16, 0.14, 0.13), fireColor.rgb, 0.35 * (1.0 - smoothstep(0.0, 0.02, -d))), flake * gone);

    a = clamp(a, 0.0, 1.0) * paper.a;
    return float4(col * a, a) * opacity;
}
