// SPDX-License-Identifier: GPL-3.0-or-later
// The "Samudra Manthan" lock's way in and out (modules/lock/themes/devaloka):
// the desktop is churned into the ocean of milk. It starts to turn round
// the churning point (`centre`), faster near it, streaks of foam wheeling
// through it as it goes; its colour whitens to milk; then it thins away
// from the churn outwards to show the scene behind. Run backwards on the
// way out. At `progress` 0 it is exactly the desktop; at 1, transparent.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 milkColor;
    float2 centre;     // 0..1
    float itemWidth;
    float itemHeight;
    float progress;
    float opacity;
    float _pad0;
    float _pad1;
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

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 uv = input.uv;
    float p = clamp(progress, 0.0, 1.0);
    if (p <= 0.0)
    {
        return sourceTex.Sample(linearSampler, uv) * opacity;
    }

    float aspect = itemWidth / max(1.0, itemHeight);
    float2 d = (uv - centre) * float2(aspect, 1.0);
    float r = length(d);
    // The turn: more near the churn, gathering pace.
    float turn = pow(max(p, 0.0), 1.7) * 5.5 * exp(-r / 0.55);
    float c = cos(turn);
    float s = sin(turn);
    float2 rd = float2(d.x * c - d.y * s, d.x * s + d.y * c);
    float2 suv = clamp(centre + rd / float2(aspect, 1.0), 0.0, 1.0);
    float4 img = sourceTex.Sample(linearSampler, suv);

    // Streaks of foam along the flow, and the milk rising through it.
    float a = (d.x == 0.0 && d.y == 0.0) ? 0.0 : atan2(d.y, d.x);
    float streak = smoothstep(0.75, 1.0, sin(a * 5.0 + turn * 3.0 + log(r + 0.02) * 9.0 + vnoise(float2(cos(a), sin(a)) * 2.5 + float2(r * 8.0, 0.0)) * 2.0));
    float milky = smoothstep(0.08, 0.7, p) * (0.35 + 0.65 * exp(-r * 1.2));
    float3 col = lerp(img.rgb, milkColor.rgb, milky * 0.85);
    col = lerp(col, float3(1.0, 1.0, 1.0), streak * smoothstep(0.05, 0.4, p) * (1.0 - smoothstep(0.75, 1.0, p)) * 0.55);

    // In the second half it thins away from the churn outwards, the front
    // ragged, out past the farthest corner.
    float front = (p - 0.5) / 0.45 * 1.6 - 0.15;
    float ragged = r + (vnoise(float2(cos(a), sin(a)) * 3.0 + float2(r * 6.0, 0.0)) - 0.5) * 0.25;
    float alpha = smoothstep(front - 0.05, front + 0.15, ragged);
    alpha *= 1.0 - smoothstep(0.92, 1.0, p);
    return float4(col * alpha, alpha) * opacity;
}
