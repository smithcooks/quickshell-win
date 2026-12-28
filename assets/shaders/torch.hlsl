// SPDX-License-Identifier: GPL-3.0-or-later
// A torch's flame for the "Portcullis" lock screen: a tongue of fire rising
// from the foot of the item's middle, swaying and guttering with `time`.
// Premultiplied; the glow is added light.

cbuffer Uniforms : register(b0)
{
    float itemWidth;
    float itemHeight;
    float time;
    float flare;
    float seed;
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

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 uv = input.texCoord;
    float t = time + seed * 13.0;
    float flareVal = max(flare, 0.0);

    float tall = res.y * 0.74 * (0.92 + 0.12 * noise(float2(t * 2.3, seed)) + 0.35 * flareVal);
    float2 p = float2((uv.x - 0.5) * res.x, (0.94 - uv.y) * res.y) / tall;
    float y = p.y;
    float sway = (noise(float2(y * 2.2 - t * 1.6, t * 0.5 + seed)) - 0.5) * 0.36 * y;
    float x = p.x - sway;
    float py0 = max(y, 0.0);
    float py1 = max(1.0 - y, 0.0);
    float w = 0.2 * (py0 > 0.0 ? pow(py0, 0.4) : 0.0) * (py1 > 0.0 ? pow(py1, 0.85) : 0.0) + 0.02;
    float d = abs(x) / w;
    d += (noise(float2(x * 9.0, y * 6.0 - t * 5.0)) - 0.5) * 0.55;
    float inside = step(0.0, y) * step(y, 1.0);
    float body = (1.0 - smoothstep(0.55, 1.0, d)) * inside;
    float core = (1.0 - smoothstep(0.0, 0.5, d)) * inside * (1.0 - smoothstep(0.35, 0.8, y));
    float3 col = lerp(float3(0.85, 0.18, 0.05), float3(1.0, 0.55, 0.12), smoothstep(0.1, 0.8, 1.0 - d));
    col = lerp(col, float3(1.0, 0.93, 0.7), core);
    float alpha = body * (1.0 - smoothstep(0.55, 1.0, y) * 0.6);

    float2 g = (uv - float2(0.5, 0.72)) * res / res.y;
    float glow = exp(-dot(g, g) * 16.0) * (0.22 + 0.25 * flareVal) * (0.9 + 0.2 * noise(float2(t * 3.0, 1.0)));

    return float4(col * alpha + float3(1.0, 0.55, 0.2) * glow, alpha) * opacity;
}
