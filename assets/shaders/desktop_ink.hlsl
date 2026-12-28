// SPDX-License-Identifier: GPL-3.0-or-later
// Ink and mist for the Cave Abode desktop theme, drawn over the wallpaper:
// ink bleeding in from the edges along a broken fbm line, mist banks that
// thicken towards the valleys at the bottom, and a few still motes of qi.
// Premultiplied and translucent. Static.

cbuffer Uniforms : register(b0)
{
    float4 inkColor;   // opaque
    float4 mistColor;  // opaque
    float4 moteColor;  // opaque
    float itemWidth;
    float itemHeight;
    float ink;         // 0..1 edge ink
    float mist;        // 0..1 mist banks
    float motes;       // 0..1 qi motes
    float moteScale;   // mote size multiplier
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

    // Ink from the edges.
    float2 c = uv - 0.5;
    c.x *= aspect;
    float edge = smoothstep(0.5, 1.15, length(c) + (fbm(uv * 3.0 + 3.0) - 0.5) * 0.4);
    float inkA = edge * ink;
    float4 col = float4(inkColor.rgb * inkA, inkA);

    // Mist banks, thicker towards the bottom.
    float m = fbm(uv * float2(2.4, 5.2));
    float m2 = fbm(uv * float2(4.8, 9.0) + 7.0);
    float bank = smoothstep(0.45, 0.85, m * 0.7 + m2 * 0.3);
    float depthVal = 0.04 + 0.6 * smoothstep(0.4, 1.0, uv.y);
    float mistA = bank * depthVal * mist;
    col = float4(mistColor.rgb * mistA + col.rgb * (1.0 - mistA), mistA + col.a * (1.0 - mistA));

    // Still motes of qi, more of them low down.
    float2 p = float2(uv.x * aspect, uv.y) * 16.0;
    float2 cell = floor(p);
    float h = hash(cell + 3.0);
    if (h > 0.9 - 0.12 * uv.y)
    {
        float2 f = frac(p) - 0.5 - (float2(hash(cell + 7.0), hash(cell + 13.0)) - 0.5) * 0.6;
        float d = length(f);
        float glow = smoothstep(0.06 * moteScale, 0.0, d) + smoothstep(0.2 * moteScale, 0.0, d) * 0.25;
        col.rgb += moteColor.rgb * glow * motes * (0.4 + 0.6 * hash(cell + 21.0));
    }

    return col * opacity;
}
