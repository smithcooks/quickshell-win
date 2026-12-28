// SPDX-License-Identifier: GPL-3.0-or-later
// A field of susuki, the silver grass of the Ashina Reservoir, for the
// Sekiro lock and power menu: two depths of stalks and silky plumes swaying
// in the wind, rising from below the foot. Premultiplied.

cbuffer Uniforms : register(b0)
{
    float4 stalkColor;
    float4 plumeColor;
    float itemWidth;
    float itemHeight;
    float time;
    float rise;        // 0..1
    float wind;        // sway, 0..1
    float gust;        // -1..1, the whole field bent at once
    float unit;        // layout scale
    float opacity;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

float hash1(float x)
{
    return frac(sin(x * 12.9898) * 43758.5453);
}

float hash2(float2 p)
{
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float noise(float2 p)
{
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(hash2(i), hash2(i + float2(1.0, 0.0)), u.x),
                lerp(hash2(i + float2(0.0, 1.0)), hash2(i + float2(1.0, 1.0)), u.x), u.y);
}

float4 field(float2 px, float pitch, float tall, float seed, float shade)
{
    float4 acc = float4(0.0, 0.0, 0.0, 0.0);
    float h = itemHeight;
    float k0 = floor(px.x / pitch);
    for (int j = -4; j <= 4; j++)
    {
        float k = k0 + (float)j;
        float r1 = hash1(k * 1.13 + seed);
        float r2 = hash1(k * 2.71 + seed * 3.1);
        float r3 = hash1(k * 0.37 + seed * 7.7);
        float height = tall * (0.4 + 0.6 * r1);
        float baseX = (k + 0.15 + 0.7 * r2) * pitch;
        float up = (h - px.y) / height;
        if (up < 0.0 || up > 1.2)
            continue;
        float sway = sin(time * (0.8 + 0.5 * r3) + k * 0.7 + seed) * 0.6 + sin(time * 2.1 + k * 1.9) * 0.15;
        float lean = (r3 - 0.5) * 0.4 + gust * 0.7 + sway * wind * 0.22;
        float x = baseX + lean * height * up * up * 0.55;
        float d = px.x - x;
        float w = lerp(1.3, 0.35, clamp(up, 0.0, 1.0)) * (pitch / 8.0);
        float stalk = smoothstep(w + 0.6, w - 0.6, abs(d)) * step(up, 1.0);
        float t = clamp((up - 0.74) / 0.42, 0.0, 1.0);
        float has = step(0.25, r2);
        float droop = lean * height * 0.32 * t * t;
        float dp = px.x - (x + droop);
        float sinT = max(0.0, sin(t * 3.14159));
        float plumeW = (1.0 + 5.5 * (sinT > 0.0 ? pow(sinT, 0.7) : 0.0)) * (pitch / 8.0) * (0.75 + 0.5 * r1);
        float feather = smoothstep(plumeW + 0.8, plumeW - 1.2, abs(dp)) * step(0.74, up) * step(up, 1.16) * has;
        feather *= 0.55 + 0.45 * noise(float2(dp * 0.9 + k * 7.0, px.y * 0.07));
        float a = max(stalk * 0.95, feather * 0.7);
        float3 sc = lerp(stalkColor.rgb, plumeColor.rgb * 0.35, clamp(up, 0.0, 1.0) * 0.5) * shade;
        float3 pc = plumeColor.rgb * (0.7 + 0.3 * r2) * shade;
        float3 col = feather > stalk ? pc : sc;
        acc.rgb = acc.rgb * (1.0 - a) + col * a;
        acc.a = acc.a + a * (1.0 - acc.a);
    }
    return acc;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 px = input.texCoord * float2(itemWidth, itemHeight);
    px.y += (1.0 - clamp(rise, 0.0, 1.0)) * itemHeight;
    float u = max(unit, 0.05);
    float4 back = field(px + float2(37.0, 0.0), 7.0 * u, itemHeight * 0.6, 1.7, 1.2);
    back.rgb *= 0.7;
    back.a *= 0.7;
    float4 front = field(px, 11.0 * u, itemHeight * 0.92, 4.3, 0.9);
    float ground = smoothstep(itemHeight * 0.82, itemHeight, px.y) * 0.85;
    float4 col = back;
    col = float4(col.rgb * (1.0 - front.a) + front.rgb, front.a + col.a * (1.0 - front.a));
    col = float4(col.rgb * (1.0 - ground) + stalkColor.rgb * 0.6 * ground, ground + col.a * (1.0 - ground));
    return col * opacity;
}
