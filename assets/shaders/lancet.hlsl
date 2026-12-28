// SPDX-License-Identifier: GPL-3.0-or-later
// A lancet window for the Cathedral power menu: a tall pane under an
// equilateral pointed arch, glazed in diamond quarries of two jewel glasses
// held in lead, warmed from the foot by a candle. Premultiplied.

cbuffer Uniforms : register(b0)
{
    float4 glassA;     // opaque
    float4 glassB;     // opaque
    float4 leadColor;  // opaque
    float4 warmColor;  // opaque
    float itemWidth;
    float itemHeight;
    float light;       // 0..1
    float candle;      // 0..1
    float seed;
    float quarry;      // px across a quarry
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

// Signed distance inside the lancet (> 0 inside), px.
float lancetDist(float2 p, float w, float h)
{
    float spring = w * 0.866;
    float side = min(p.x, w - p.x);
    float foot = h - p.y;
    float d = min(side, foot);
    if (p.y < spring)
    {
        float a = w - length(p - float2(w, spring));
        float b = w - length(p - float2(0.0, spring));
        d = min(d, min(a, b));
    }
    return d;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 size = float2(itemWidth, itemHeight);
    float2 p = input.texCoord * size;
    float d = lancetDist(p, size.x, size.y);
    float insideMask = smoothstep(-0.8, 0.8, d);
    if (insideMask <= 0.0)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    // Diamond quarries.
    float s = quarry;
    float2 q = float2(p.x + p.y, p.x - p.y) / s;
    float2 cell = floor(q);
    float2 f = frac(q) - 0.5;
    float lead = smoothstep(0.43, 0.47, max(abs(f.x), abs(f.y)));
    float h = hash(cell + seed);
    float3 glass = lerp(glassA.rgb, glassB.rgb, step(0.62, h));
    glass *= 0.75 + 0.35 * hash(cell * 1.7 + seed + 3.0);
    glass = lerp(glass, float3(0.86, 0.82, 0.7), step(0.92, h) * 0.5);

    float day = lerp(0.12, 1.0, light);
    float through = day * (0.75 + 0.25 * (1.0 - p.y / size.y));
    float3 col = glass * through;
    float warm = candle * exp(-max(0.0, size.y - p.y) / (size.y * 0.35)) * 0.55;
    col += warmColor.rgb * warm * (0.4 + 0.6 * glass);

    float edge = 1.0 - smoothstep(2.5, 4.5, d);
    float leadA = max(lead, edge);
    col = lerp(col, leadColor.rgb, leadA);

    return float4(col, 1.0) * insideMask * opacity;
}
