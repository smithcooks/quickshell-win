// SPDX-License-Identifier: GPL-3.0-or-later
// A salvaged steel plate for the Wasteland theme: brushed steel gone dull,
// scratched, with rust blooming in from the edges and around the rivet holes,
// and a worn highlight along the top edge. Premultiplied.

cbuffer Uniforms : register(b0)
{
    float4 steelColor; // opaque
    float4 rustColor;  // opaque
    float itemWidth;
    float itemHeight;
    float seed;
    float rust;        // 0..1 how far the rust has got
    float fill;        // 0..1 opacity of the plate
    float inset;       // rivets' distance from the corners, px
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

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 px = input.texCoord * res;
    float2 sd = float2(seed * 13.7, seed * 7.3);

    float brush = noise(float2(px.x / 90.0, px.y / 1.6) + sd) * 0.6 + noise(float2(px.x / 30.0, px.y / 0.9) + sd) * 0.4;
    float3 steel = steelColor.rgb * (0.86 + 0.24 * brush);
    steel *= 0.9 + 0.18 * fbm(px / 40.0 + sd);

    float scratch = 0.0;
    for (int i = 0; i < 5; i++)
    {
        float fi = (float)i + seed * 5.0;
        float2 o = float2(hash(float2(fi, 1.0)), hash(float2(fi, 2.0))) * res;
        float a = hash(float2(fi, 3.0)) * 3.1416;
        float2 dir = float2(cos(a), sin(a));
        float2 d = px - o;
        float len = 30.0 + 90.0 * hash(float2(fi, 4.0));
        float along = dot(d, dir);
        float dist = abs(dot(d, float2(-dir.y, dir.x)));
        scratch = max(scratch, smoothstep(0.9, 0.0, dist) * step(abs(along), len) * (0.4 + 0.6 * noise(float2(along / 6.0, fi))));
    }
    steel = lerp(steel, float3(0.78, 0.76, 0.7), scratch * 0.35);

    float edge = min(min(px.x, res.x - px.x), min(px.y, res.y - px.y));
    float ins = inset;
    float2 cr = min(px, res - px) - ins;
    float rivet = length(cr);
    float r = fbm(px / 14.0 + sd * 2.0);
    float amount = rust * (smoothstep(26.0, 0.0, edge + (r - 0.5) * 30.0) + smoothstep(14.0, 2.0, rivet) * 0.8);
    float rustMask = smoothstep(0.35, 0.55, amount * (0.6 + r));
    float3 rustCol = rustColor.rgb * (0.6 + 0.7 * noise(px / 2.5 + sd)) * (0.8 + 0.4 * r);
    float3 colr = lerp(steel, rustCol, rustMask * 0.85);

    colr *= 1.0 + smoothstep(2.0, 0.0, px.y) * 0.35 - smoothstep(3.0, 0.0, res.y - px.y) * 0.35;
    colr *= 1.0 - smoothstep(2.0, 0.0, min(px.x, res.x - px.x)) * 0.2;

    return float4(colr, 1.0) * fill * opacity;
}
