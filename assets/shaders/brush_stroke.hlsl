// SPDX-License-Identifier: GPL-3.0-or-later
// A single stroke of a sumi brush, left to right across the item: lands in
// a round, wet blot, runs on thinning and wavering, and lifts off dry with
// bristles parting into streaks. Premultiplied ink.

cbuffer Uniforms : register(b0)
{
    float4 inkColor;
    float itemWidth;
    float itemHeight;
    float seed;
    float reveal;   // 0..1
    float dry;      // 0 wet .. 1 a dry brush
    float weight;   // stroke thickness, share of height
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

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 px = input.texCoord * res;
    float u = input.texCoord.x;
    float s = seed * 7.31;
    float h = res.y;

    float centre = h * (0.5 + 0.035 * sin(u * 2.6 + s) + 0.02 * sin(u * 7.3 + s * 1.7));
    float half0 = 0.5 * h * clamp(weight, 0.05, 1.0);
    float half1 = half0 * (1.0 - 0.22 * u) * (1.0 + 0.08 * (noise(float2(u * 5.0, s)) - 0.5));
    half1 *= lerp(1.0, 0.42, smoothstep(0.72, 1.0, u));
    float capR = half0 * 1.04;
    float cap = px.x < capR ? sqrt(max(0.0, capR * capR - (capR - px.x) * (capR - px.x))) : 1e5;
    float halfW = min(half1, cap);

    float dy = px.y - centre;
    float side = dy > 0.0 ? 1.0 : -1.0;
    float rag = (noise(float2(px.x / 5.0, side * 3.1 + s)) - 0.5) * 0.16 * half0
              + (noise(float2(px.x / 1.7, side * 5.3 + s)) - 0.5) * 0.07 * half0;
    float edge = halfW + rag;
    float aa = 0.9;
    float body = smoothstep(edge + aa, edge - aa, abs(dy));

    float across = dy / max(half0, 1.0);
    float bristle = noise(float2(px.x / 42.0 + s, across * 7.5 + s * 0.3));
    float fine = noise(float2(px.x / 11.0, across * 19.0 + s));
    float dryness = dry * (0.1 + 0.9 * smoothstep(0.18, 1.0, u));
    float streak = smoothstep(dryness - 0.08, dryness + 0.08, bristle * 0.75 + fine * 0.25);

    float density = lerp(1.0, 0.8, u) * (0.88 + 0.12 * fine);
    density = lerp(density, 1.0, smoothstep(0.55, 1.0, abs(across)) * 0.3);

    float lag = (noise(float2(across * 6.0 + s, 1.7)) - 0.5) * 0.07;
    float front = reveal * 1.1 - 0.05 + lag;
    float drawn = smoothstep(front + 0.012, front - 0.012, u);

    float a = body * streak * density * drawn * inkColor.a;
    return float4(inkColor.rgb * a, a) * opacity;
}
