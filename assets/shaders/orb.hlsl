// SPDX-License-Identifier: GPL-3.0-or-later
// A disc of the sky for the Observatory theme: the Moon in its phase
// (mode 0) or the Sun with the Moon drawing across it (mode 1: solar eclipse
// with corona at totality).

cbuffer Uniforms : register(b0)
{
    float4 lightColor;
    float4 darkColor;
    float4 coronaColor;
    float mode;
    float illum;       // mode 0: lit fraction, 0..1
    float side;        // mode 0: 1 waxing, -1 waning
    float cover;       // mode 1: 0 clear .. 1 total
    float glow;        // halo, 0..1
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
    float2 p = (input.texCoord - 0.5) * 2.0 / 0.62;
    float r = length(p);
    float aa = max(fwidth(r), 1e-4) * 1.2;
    float disc = 1.0 - smoothstep(1.0 - aa, 1.0 + aa, r);
    float3 col;
    float alpha;

    if (mode < 0.5)
    {
        float xt = (1.0 - 2.0 * illum) * sqrt(max(0.0, 1.0 - p.y * p.y));
        float lit = smoothstep(xt - aa * 1.5, xt + aa * 1.5, p.x * side);
        float maria = noise(p * 2.3 + 1.7) * 0.65 + noise(p * 5.1) * 0.35;
        float3 face = lightColor.rgb * (0.78 + 0.26 * smoothstep(0.35, 0.75, maria));
        face *= 1.0 - 0.18 * (1.0 - sqrt(max(0.0, 1.0 - r * r)));
        float3 shade = darkColor.rgb + lightColor.rgb * 0.06;
        col = lerp(shade, face, lit);
        alpha = disc * lerp(0.85, 1.0, lit);
        float halo = glow * illum * 0.35 * exp(-max(0.0, r - 1.0) * 5.0) * (1.0 - disc);
        col = lerp(col, lightColor.rgb, halo / max(alpha + halo, 1e-4));
        alpha = alpha + halo * (1.0 - alpha);
    }
    else
    {
        float3 sun = lightColor.rgb * (1.0 - 0.4 * (1.0 - sqrt(max(0.0, 1.0 - r * r))));
        float2 m = float2(0.72, -0.69) * (1.0 - cover) * 2.1;
        float rm = length(p - m);
        float moon = 1.0 - smoothstep(1.02 - aa, 1.02 + aa, rm);
        col = lerp(sun, darkColor.rgb, moon);
        alpha = disc;
        float total = smoothstep(0.9, 1.0, cover);
        float glare = glow * (1.0 - total) * 0.3 * exp(-max(0.0, r - 1.0) * 6.0) * (1.0 - disc);
        float ang = (p.x == 0.0 && p.y == 0.0) ? 0.0 : atan2(p.y, p.x);
        float streak = 0.55 + 0.45 * noise(float2(ang * 3.2, 0.5)) + 0.25 * noise(float2(ang * 9.0, 3.1));
        float corona = total * exp(-max(0.0, r - 1.0) * (3.2 / streak)) * (1.0 - disc) * 0.9;
        float3 outer = lerp(lightColor.rgb, coronaColor.rgb, total);
        float o = max(glare, corona);
        col = lerp(col, outer, o / max(alpha + o, 1e-4));
        alpha = alpha + o * (1.0 - alpha);
        float ringMask = total * smoothstep(aa * 3.0, 0.0, abs(rm - 1.02)) * 0.8;
        col = lerp(col, coronaColor.rgb, ringMask);
        alpha = max(alpha, ringMask);
    }

    return float4(col * alpha, alpha) * opacity;
}
