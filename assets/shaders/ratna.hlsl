// SPDX-License-Identifier: GPL-3.0-or-later
// One of the treasures of the churning: a brilliant-cut gem in a gold collet
// with six claws, `lit` glow, `twinkle` star, and `spoil` poison darkening.

cbuffer Uniforms : register(b0)
{
    float4 gemColor;
    float4 goldColor;
    float4 poisonColor;
    float itemWidth;
    float lit;
    float twinkle;
    float spoil;
    float opacity;
    float3 _pad0;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

static const float PI = 3.14159265;
static const float TAU = 6.28318531;

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
}

float inside(float d, float px)
{
    return 1.0 - smoothstep(-px, px, d);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 p = (input.texCoord - 0.5) * 2.0 / 0.62;
    float px = 2.0 / 0.62 / max(1.0, itemWidth);
    float r = length(p);
    float a = (p.x == 0.0 && p.y == 0.0) ? 0.0 : atan2(p.y, p.x);

    // Facets.
    float sector = TAU / 8.0;
    float kk = floor((a + sector * 0.5) / sector);
    float local = a - kk * sector;
    float k = glsl_mod(kk, 8.0);
    float oct = r * cos(local) / cos(sector * 0.5);
    float table = inside(oct - 0.48, px);
    float star = step(oct, 0.7) * (1.0 - table);
    float sub = star > 0.0 ? 1.0 : (local > 0.0 ? 2.0 : 3.0);
    float facet = 0.55 + 0.45 * sin(k * 2.39 + sub * 1.71 + 0.6);
    facet *= 0.8 + 0.3 * cos(a + 2.3) * step(0.48, oct);
    float3 gem = gemColor.rgb;
    float3 col = gem * (0.35 + 0.75 * facet) * (0.55 + 0.55 * lit);
    col = lerp(col, gem * 1.25 + 0.12, table * 0.45);

    float edge = 0.0;
    edge = max(edge, 1.0 - smoothstep(0.0, px * 1.4, abs(oct - 0.48)));
    edge = max(edge, (1.0 - smoothstep(0.0, px * 1.2, abs(local) * r)) * step(0.48, oct));
    edge = max(edge, (1.0 - smoothstep(0.0, px * 1.2, abs(oct - 0.7))) * step(r, 0.84));
    col *= 1.0 - edge * 0.35;

    // Collet and claws.
    float3 gold = goldColor.rgb;
    float band = step(0.84, r) * inside(r - 0.96, px);
    float light = 0.85 + 0.25 * cos(a + 2.3);
    col = lerp(col, gold * light, band);
    float claw = 0.0;
    for (int i = 0; i < 6; i++)
    {
        float ca = (float)i * TAU / 6.0 + PI / 6.0;
        claw = max(claw, inside(length(p - float2(cos(ca), sin(ca)) * 0.86) - 0.085, px));
    }
    col = lerp(col, gold * (light + 0.2), claw);
    float alpha = max(inside(r - 0.96, px), claw);

    // Poison spoils it.
    col = lerp(col, poisonColor.rgb * (0.4 + 0.3 * facet), spoil * 0.85 * (1.0 - band - claw));

    // Twinkle and halo.
    float2 sp = p - float2(-0.22, -0.22);
    float twinkleVal = twinkle * (exp(-abs(sp.x) * 40.0) * exp(-abs(sp.y) * 6.0) + exp(-abs(sp.y) * 40.0) * exp(-abs(sp.x) * 6.0));
    col += float3(1.0, 1.0, 1.0) * twinkleVal * 0.9 * alpha;
    float halo = lit * exp(-max(0.0, r - 0.9) * 3.2) * step(0.9, r) * 0.55 * (1.0 - spoil);
    col = lerp(col, gem, halo * (1.0 - alpha));
    alpha = max(alpha, halo);

    return float4(col * alpha, alpha) * opacity;
}
