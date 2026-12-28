// SPDX-License-Identifier: GPL-3.0-or-later
// Characters written with a loaded brush: the glyphs of a brush face
// (`source`, white on clear) given a brush's edges, eaten and swollen by
// the ink's spread; dry streaks through the strokes; a faint bleed of ink;
// and written in as `progress` runs from top right down and left.

cbuffer Uniforms : register(b0)
{
    float4 inkColor;
    float itemWidth;
    float itemHeight;
    float progress;  // 0..1 written
    float seed;
    float dry;       // 0..1 how dry the brush runs
    float bleed;     // 0..1 how far the ink spreads
    float opacity;
    float _pad0;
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
        p = p * 2.07 + float2(11.3, 4.7);
        a *= 0.5;
    }
    return v;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 uv = input.texCoord;
    float2 px = uv * res;
    float s = seed * 13.7;
    float scale = res.y / 400.0;

    float a = source.Sample(linearSampler, uv).a;
    float2 r1 = float2(5.0 * scale, 5.0 * scale) / res;
    float2 r2 = float2(14.0 * scale, 14.0 * scale) / res;
    float nearAcc = 0.0;
    float farAcc = 0.0;
    for (int i = 0; i < 8; i++)
    {
        float ang = (float)i * 0.7853982 + 0.39;
        float2 d = float2(cos(ang), sin(ang));
        nearAcc += source.Sample(linearSampler, uv + d * r1).a;
        farAcc += source.Sample(linearSampler, uv + d * r2).a;
    }
    nearAcc /= 8.0;
    farAcc /= 8.0;

    // A brush's edge: eaten in and swollen out by the ink.
    float n = fbm(px / (9.0 * scale) + s);
    float edgy = lerp(a, nearAcc, 0.45) + (n - 0.5) * 0.3;
    float ink = smoothstep(0.38, 0.6, edgy);

    // Dry streaks where the brush ran out.
    float2 e = float2(4.0 * scale, 4.0 * scale) / res;
    float2 grad = float2(
        source.Sample(linearSampler, uv + float2(e.x, 0.0)).a - source.Sample(linearSampler, uv - float2(e.x, 0.0)).a,
        source.Sample(linearSampler, uv + float2(0.0, e.y)).a - source.Sample(linearSampler, uv - float2(0.0, e.y)).a
    );
    float slope = length(grad);
    float2 nrm = slope > 0.02 ? grad / slope : float2(0.0, 1.0);
    float across = dot(px, nrm);
    float along = dot(px, float2(-nrm.y, nrm.x));
    float comb = noise(float2(along / (26.0 * scale), across / (1.6 * scale)) + s);
    float clump = smoothstep(0.35, 0.75, noise(px / (60.0 * scale) + s * 1.3));
    float band = smoothstep(0.05, 0.5, slope) * clump;
    ink *= 1.0 - band * dry * (1.0 - smoothstep(0.32, 0.5, comb));

    // A faint bleed of ink round the strokes.
    float halo = smoothstep(0.02, 0.5, farAcc) * (1.0 - ink) * 0.16 * bleed;

    // Written in: top right first, then down and to the left.
    float order = (1.0 - uv.x) * 0.38 + uv.y * 0.62 + (fbm(px / (40.0 * scale) + s * 0.7) - 0.5) * 0.22;
    float front = progress * 1.35 - 0.2;
    float drawn = smoothstep(front + 0.03, front - 0.03, order);

    float shade = 0.84 + 0.16 * n;
    float alpha = max(ink, halo) * drawn * inkColor.a;
    float3 col = inkColor.rgb * lerp(1.0, shade, ink);
    return float4(col * alpha, alpha) * opacity;
}
