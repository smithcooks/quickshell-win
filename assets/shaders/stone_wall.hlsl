// SPDX-License-Identifier: GPL-3.0-or-later
// The parapet of the Siege power menu: an ashlar wall under the moon with
// battlemented merlons and crenels, mortar joints, chipped stone, moonlight
// on top edges, and firelight warmth around up to six torches.

cbuffer Uniforms : register(b0)
{
    float4 torchA;     // two torches: x, y, x, y
    float4 torchB;
    float4 torchC;
    float4 stoneColor; // opaque
    float4 moonColor;  // opaque
    float4 fireColor;  // opaque
    float itemWidth;
    float itemHeight;
    float merlon;      // px
    float depth;       // px from merlons' tops to crenels' floors
    float course;      // px, height of a course of stones
    float light;       // 0..1 the torches
    float reach;       // px
    float opacity;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
}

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

float warmth(float2 px, float2 t)
{
    float2 d = (px - t) / reach;
    return exp(-dot(d, d));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 size = float2(itemWidth, itemHeight);
    float2 px = input.texCoord * size;

    // Battlements.
    float m = merlon;
    float period = m * 1.65;
    float sx = px.x - size.x * 0.5 + m * 0.5;
    float f = sx - floor(sx / period) * period;
    bool onMerlon = f < m;
    float topY = onMerlon ? 0.0 : depth;
    if (px.y < topY)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    // Ashlar.
    float row = floor(px.y / course);
    float w = course * 2.1;
    float off = glsl_mod(row, 2.0) * 0.5 * w;
    float colIdx = floor((px.x + off) / w);
    float2 cell = float2(colIdx, row);
    float2 inCell = float2(px.x + off - colIdx * w, px.y - row * course);
    float mortar = 1.0 - smoothstep(1.0, 3.0, min(min(inCell.x, w - inCell.x), min(inCell.y, course - inCell.y)));
    float stone = 0.78 + 0.34 * hash(cell);
    float grit = noise(px * 0.35) * 0.5 + noise(px * 0.09 + cell) * 0.5;
    float3 c = stoneColor.rgb * stone * (0.82 + 0.3 * grit);
    c = lerp(c, stoneColor.rgb * 0.25, mortar * 0.85);
    c *= 1.0 - 0.35 * smoothstep(0.82, 0.9, noise(px * 0.06 + cell * 3.1));

    // Moonlight.
    float edge = 1.0 - smoothstep(0.0, 5.0, px.y - topY);
    c = lerp(c, moonColor.rgb * 0.6, edge * 0.5);
    c *= lerp(0.9, 0.3, smoothstep(0.0, size.y, px.y));

    // Torches' warmth.
    float t = warmth(px, torchA.xy) + warmth(px, torchA.zw) + warmth(px, torchB.xy)
            + warmth(px, torchB.zw) + warmth(px, torchC.xy) + warmth(px, torchC.zw);
    c += fireColor.rgb * c * t * 1.6 * light;

    float aa = smoothstep(topY - 0.5, topY + 1.0, px.y);
    return float4(c, 1.0) * aa * opacity;
}
