// SPDX-License-Identifier: GPL-3.0-or-later
// The sun wheel of Konark: cast in temple gold, eight broad spokes for the
// eight praharas, eight slender spokes, sixty beads per prahar along the
// felloe, enamelled medallions, beaded hub with 16-petalled lotus, and the
// Sun hand.

cbuffer Uniforms : register(b0)
{
    float4 goldColor;
    float4 pigmentColor;
    float4 groundColor;
    float4 lightColor;
    float itemWidth;
    float itemHeight;
    float hour;        // 0..24, local time
    float glow;        // light in the current prahar, 0..1
    float inset;       // item size / wheel size
    float opacity;
    float2 _pad0;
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

float ring(float d, float w, float px)
{
    return 1.0 - smoothstep(w * 0.5, w * 0.5 + px, abs(d));
}

float inside(float d, float px)
{
    return 1.0 - smoothstep(-px, px, d);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float R = 0.5 * min(res.x, res.y) / max(1.0, inset);
    float2 p = (input.texCoord * res - res * 0.5) / R * float2(1.0, -1.0);
    float px = 1.0 / R;
    float r = length(p);
    float rawAng = (p.x == 0.0 && p.y == 0.0) ? 0.0 : atan2(p.x, p.y);
    float ang = glsl_mod(rawAng, TAU);
    float lw = max(1.0, R / 190.0) * px;
    float hourNow = glsl_mod(hour, 24.0);

    float2 dirL = normalize(float2(-0.6, 0.8));
    float light = 0.84 + 0.3 * dot(p / max(r, 1e-4), dirL) * smoothstep(0.0, 0.3, r);
    float grain = noise(float2(r * 260.0, ang * 24.0)) * 0.05 + noise(p * 46.0) * 0.06;
    float3 gold = goldColor.rgb;
    float3 metal = gold * (0.8 + grain) * light;
    float3 dark = lerp(groundColor.rgb, gold * 0.12, 0.25);

    float hAt = glsl_mod(12.0 + ang / TAU * 24.0, 24.0);
    float prStart = floor(hourNow / 3.0) * 3.0;
    float inPrahar = step(prStart, hAt) * step(hAt, prStart + 3.0);

    // Spokes.
    float sector = TAU / 8.0;
    float aMaj = (frac(ang / sector + 0.5) - 0.5) * sector;
    float aMin = (frac(ang / sector) - 0.5) * sector;
    float dMaj = abs(sin(aMaj)) * r;
    float dMin = abs(sin(aMin)) * r;
    float along = clamp((r - 0.25) / 0.61, 0.0, 1.0);
    float wMaj = lerp(0.072, 0.052, along);
    float wMin = 0.022;
    float spokeBand = step(0.2, r) * step(r, 0.87);
    float majIn = inside(dMaj - wMaj, px) * spokeBand * step(0.0, cos(aMaj));
    float minIn = inside(dMin - wMin, px) * spokeBand * step(0.0, cos(aMin));
    float angMaj = ang - aMaj;
    float angMin = ang - aMin;
    float2 cMaj = float2(sin(angMaj), cos(angMaj)) * 0.56;
    float2 cMin = float2(sin(angMin), cos(angMin)) * 0.56;
    float dMed = length(p - cMaj);
    float dBead = length(p - cMin);
    float medIn = inside(dMed - 0.105, px);
    float beadIn = inside(dBead - 0.034, px);

    // Rim and hub.
    float rimIn = step(0.855, r) * inside(r - 1.0, px);
    float hubIn = inside(r - 0.25, px);
    float solid = max(max(max(majIn, minIn), max(medIn, beadIn)), max(rimIn, hubIn));

    float3 col = dark;
    float alpha = inside(r - 1.0, px);
    float opening = alpha * (1.0 - solid);
    float warm = inPrahar * glow * smoothstep(0.22, 0.5, r) * (1.0 - smoothstep(0.62, 0.86, r) * 0.35);
    col = lerp(col, lightColor.rgb * 0.7 + dark * 0.4, warm * 0.72);

    // Spokes shading.
    float3 spokeCol = metal * (0.96 + 0.08 * sign(aMaj) * -1.0);
    spokeCol *= 1.0 - ring(dMaj - wMaj + lw * 1.5, lw, px) * 0.35;
    spokeCol *= 1.0 - ring(dMaj, lw * 0.8, px) * 0.3 * step(0.3, r) * step(dMed, 2.0) * step(0.125, dMed);
    col = lerp(col, spokeCol, majIn);
    col = lerp(col, metal * 0.94, minIn * (1.0 - majIn));
    col *= 1.0 - ring(dMaj - wMaj, lw, px) * 0.55 * spokeBand * step(0.0, cos(aMaj)) * (1.0 - step(0.87, r));
    col *= 1.0 - ring(dMin - wMin, lw, px) * 0.45 * spokeBand * step(0.0, cos(aMin)) * (1.0 - majIn) * (1.0 - step(0.87, r));

    // Medallions.
    if (medIn > 0.0)
    {
        float2 q = p - cMaj;
        float qa = ((q.x == 0.0 && q.y == 0.0) ? 0.0 : atan2(q.x, q.y)) - angMaj;
        float qr = length(q);
        float cqa = abs(cos(qa * 4.0));
        float petal = 0.03 + 0.042 * (cqa > 0.0 ? pow(cqa, 0.7) : 0.0);
        float3 enamel = pigmentColor.rgb * (0.62 + 0.18 * noise(q * 90.0)) * (0.9 + 0.2 * (light - 0.84));
        float3 m = metal * 1.04;
        m = lerp(m, enamel, inside(qr - 0.078, px));
        m = lerp(m, metal * 1.1, inside(qr - petal, px));
        m *= 1.0 - ring(qr - petal, lw * 0.8, px) * 0.4 * step(0.02, qr);
        m = lerp(m, metal * 0.55, inside(qr - 0.016, px));
        m *= 1.0 - ring(qr - 0.078, lw, px) * 0.5;
        col = lerp(col, m, medIn);
        col *= 1.0 - ring(dMed - 0.105, lw, px) * 0.6;
    }
    col = lerp(col, metal * 1.08, beadIn * (1.0 - medIn));
    col *= 1.0 - ring(dBead - 0.034, lw, px) * 0.5 * (1.0 - medIn);

    // Felloe.
    if (rimIn > 0.0)
    {
        float3 m = metal;
        float bead = floor(hAt * 20.0);
        float hb = (bead + 0.5) / 20.0;
        float bAng = glsl_mod((hb - 12.0) / 24.0 * TAU, TAU);
        float2 bc = float2(sin(bAng), cos(bAng)) * 0.8775;
        float bSize = min(0.0155, TAU * 0.8775 / 480.0 * 0.42);
        float bd = length(p - bc);
        float onBead = inside(bd - bSize, px * 0.7) * step(0.86, r) * step(r, 0.895);
        float litBead = step(prStart, hb) * step(hb, hourNow) * onBead;
        float3 bm = metal * (1.08 + 0.3 * (0.5 - clamp(bd / max(bSize, 1e-4), 0.0, 1.0)));
        m = lerp(metal * 0.62, bm, onBead);
        m = lerp(m, lightColor.rgb * 1.15, litBead * (0.55 + 0.45 * glow));

        float band = step(0.9, r) * step(r, 0.955);
        float vine = ring(r - (0.9275 + 0.011 * sin(ang * 72.0)), lw * 1.2, px);
        float leaf = inside(length(float2((frac(ang * 72.0 / TAU * 0.5 + 0.25) - 0.5) * TAU * 0.9275 / 36.0, r - 0.9275)) - 0.009, px);
        m = lerp(m, metal * 0.92, band);
        m *= 1.0 - (vine * 0.45 + leaf * 0.25) * band;

        float mould = step(0.955, r);
        m = lerp(m, metal * (1.1 + 0.25 * (light - 0.84)), mould);
        m *= 1.0 - ring(r - 0.978, lw * 0.8, px) * 0.35;
        col = lerp(col, m, rimIn);
        col *= 1.0 - ring(r - 0.9, lw, px) * 0.5;
        col *= 1.0 - ring(r - 0.955, lw, px) * 0.5;
    }
    col *= 1.0 - ring(r - 0.855, lw * 1.2, px) * 0.6;

    // Hub.
    if (hubIn > 0.0)
    {
        float3 m = metal * 1.02;
        float hubBeads = inside(length(float2((frac(ang / TAU * 32.0) - 0.5) * TAU * 0.232 / 32.0, r - 0.232)) - 0.011, px);
        m = lerp(m, metal * 0.7, step(0.212, r));
        m = lerp(m, metal * 1.12, hubBeads * step(0.212, r));
        float pa = (frac(ang / TAU * 16.0) - 0.5) * 2.0;
        float apa = abs(pa);
        float petalR = 0.198 - 0.1 * (apa > 0.0 ? pow(apa, 1.35) : 0.0);
        float inPetal = inside(r - petalR, px) * step(0.07, r);
        m = lerp(m, metal * 0.66, step(r, 0.212) * (1.0 - inPetal) * step(0.07, r));
        m = lerp(m, metal * (1.02 + 0.14 * (1.0 - abs(pa))), inPetal);
        m *= 1.0 - ring(r - petalR, lw, px) * 0.55 * step(0.07, r) * step(r, 0.212);
        m *= 1.0 - ring(pa * r * 0.2, lw * 0.7, px) * 0.25 * inPetal * step(0.09, r);
        m = lerp(m, metal * 1.14, inside(r - 0.07, px));
        m *= 1.0 - ring(r - 0.07, lw, px) * 0.5;
        m = lerp(m, metal * 0.5, inside(r - 0.026, px));
        col = lerp(col, m, hubIn);
        col *= 1.0 - ring(r - 0.25, lw, px) * 0.6;
    }

    // The hand: shadow's line, the Sun at its tip.
    float hAng = (hourNow - 12.0) / 24.0 * TAU;
    float2 hu = float2(sin(hAng), cos(hAng));
    float hAlong = dot(p, hu);
    float hAcross = dot(p, float2(hu.y, -hu.x));
    float halfW = lerp(0.02, 0.006, smoothstep(0.08, 0.86, hAlong));
    float span = step(-0.06, hAlong) * step(hAlong, 0.86);
    float casing = (1.0 - smoothstep(halfW + px * 1.5, halfW + px * 3.0, abs(hAcross))) * span;
    float hand = (1.0 - smoothstep(halfW, halfW + px, abs(hAcross))) * span;
    col = lerp(col, float3(0.06, 0.025, 0.015), casing * 0.75);
    col = lerp(col, lerp(lightColor.rgb, float3(1.0, 0.97, 0.9), 0.3), hand);
    alpha = max(alpha, casing);

    float2 sp = p - hu * 0.9275;
    float sr = length(sp);
    float sa = (sp.x == 0.0 && sp.y == 0.0) ? 0.0 : atan2(sp.x, sp.y);
    float sc = abs(cos(sa * 4.0));
    float sc2 = sc * sc;
    float sc4 = sc2 * sc2;
    float sc8 = sc4 * sc4;
    float rays = inside(sr - (0.034 + 0.018 * sc8), px);
    col = lerp(col, float3(0.08, 0.03, 0.01), inside(sr - 0.058, px) * 0.35);
    col = lerp(col, lightColor.rgb * 1.1, rays);
    col = lerp(col, float3(1.0, 0.96, 0.84), inside(sr - 0.022, px));
    col = lerp(col, metal * 1.2, inside(r - 0.036, px));
    col = lerp(col, metal * 0.45, inside(r - 0.013, px));

    alpha *= 1.0 - opening * 0.22;
    float halo = glow * exp(-max(0.0, r - 1.0) * 9.0) * step(1.0, r) * 0.28;
    col = lerp(col, lightColor.rgb, halo * (1.0 - alpha));
    alpha = max(alpha, halo);

    return float4(col * alpha, alpha) * opacity;
}
