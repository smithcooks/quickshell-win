// SPDX-License-Identifier: GPL-3.0-or-later
// A paper talisman of the Cave Abode power menu: long fibres and darkened
// worn edges on `source`, spirit-light cinnabar script + golden aura (`glow`),
// and upward burning embers (`burn`). Premultiplied.

cbuffer Uniforms : register(b0)
{
    float4 auraColor;  // opaque
    float4 emberColor; // opaque
    float itemWidth;
    float itemHeight;
    float pad;         // px of margin round the paper
    float glow;        // 0..1
    float burn;        // 0..1
    float seed;
    float shadow;      // 0..1 its shadow on what's behind
    float opacity;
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
        p = p * 2.07 + float2(11.7, 3.9);
        a *= 0.5;
    }
    return v;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 size = float2(itemWidth, itemHeight);
    float2 uv = input.texCoord;
    float2 px = uv * size;
    float margin = pad;
    float2 lo = float2(margin, margin);
    float2 hi = size - margin;

    float4 s = source.Sample(linearSampler, uv);

    // Distance from the sheet's edge: < 0 inside.
    float2 q = max(lo - px, px - hi);
    float dOut = length(max(q, float2(0.0, 0.0))) + min(max(q.x, q.y), 0.0);

    float3 col = s.rgb;
    if (s.a > 0.0)
    {
        float3 rgb = s.rgb / s.a;
        float fib = fbm(px * float2(0.09, 0.012) + seed * 17.0);
        float speck = noise(px * 0.35 + seed * 5.0);
        rgb *= 0.9 + 0.14 * fib - 0.05 * smoothstep(0.75, 1.0, speck);
        float worn = smoothstep(0.0, 16.0, -dOut + (fbm(px * 0.06 + seed) - 0.5) * 10.0);
        rgb *= lerp(0.72, 1.0, worn);
        float ink = smoothstep(0.25, 0.45, rgb.r - rgb.g);
        rgb *= 1.0 + 0.1 * glow * (1.0 - ink);
        rgb = lerp(rgb, float3(1.0, 0.3, 0.12), ink * glow * 0.62);
        col = rgb * s.a;
    }
    float alpha = s.a;

    if (burn > 0.0)
    {
        float v = clamp((hi.y - px.y) / (hi.y - lo.y), 0.0, 1.0);
        float n = fbm(px * 0.03 + seed * 3.0);
        float front = burn * 1.32 - 0.16 + (n - 0.5) * 0.24;
        float ahead = v - front;
        float keep = smoothstep(-0.004, 0.008, ahead);
        float toast = 1.0 - smoothstep(0.02, 0.2, ahead);
        col = lerp(col, float3(0.42, 0.2, 0.06) * alpha, toast * 0.45);
        float scorch = 1.0 - smoothstep(0.0, 0.05, ahead);
        col = lerp(col, float3(0.12, 0.06, 0.03) * alpha, scorch * 0.85);
        float ember = exp(-abs(ahead) * 60.0) * step(dOut, 1.0);
        col *= keep;
        alpha *= keep;
        col += emberColor.rgb * ember * (0.95 + 0.6 * noise(px * 0.07 + seed));
        alpha = max(alpha, clamp(ember * 1.2, 0.0, 1.0));
    }

    float left = 1.0 - smoothstep(0.0, 0.3, burn);
    float aura = dOut > 0.0 ? exp(-dOut / (margin * 0.3)) * glow * 0.5 * left : 0.0;
    float2 sq = max(lo + float2(6.0, 11.0) - px, px - hi - float2(6.0, 11.0));
    float dShadow = length(max(sq, float2(0.0, 0.0))) + min(max(sq.x, sq.y), 0.0);
    float shade = (1.0 - smoothstep(-6.0, 14.0, dShadow)) * 0.5 * shadow * left;
    float4 under = float4(auraColor.rgb * aura, aura);
    under += float4(0.0, 0.0, 0.0, shade) * (1.0 - under.a);
    float4 outc = float4(col, alpha) + under * (1.0 - alpha);

    return outc * opacity;
}
