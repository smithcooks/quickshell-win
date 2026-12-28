// SPDX-License-Identifier: GPL-3.0-or-later
// Inside the bathysphere (the "Bathysphere" lock): painted steel lit only by
// what comes through the porthole, plate seams across it, and the porthole
// itself: a heavy steel ring on a rubber gasket, held by sixteen bolts.
// The glass (r < radius) is left clear for abyss_view under it.

cbuffer Uniforms : register(b0)
{
    float4 steelColor;
    float4 glowColor;
    float2 centre;     // the porthole, px
    float itemWidth;
    float itemHeight;
    float radius;      // its glass, px
    float unit;        // the lock's scale
    float opacity;
    float _pad0;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

static const float TAU = 6.28318531;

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

// A hexagon of circumradius `r`.
float hexagon(float2 p, float r)
{
    static const float3 k = float3(-0.866025404, 0.5, 0.577350269);
    p = abs(p);
    p -= 2.0 * min(dot(k.xy, p), 0.0) * k.xy;
    p -= float2(clamp(p.x, -k.z * r, k.z * r), r);
    return length(p) * sign(p.y);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 px = input.texCoord * res;
    float2 d = px - centre;
    float unitSafe = max(unit, 0.05);
    float2 pp = px / unitSafe;
    float r = length(d);
    float R = radius;
    float outer = R * 1.22;
    float2 n = d / max(r, 1.0);
    float2 lightDir = normalize(float2(-0.55, -0.83));

    // The hull.
    float grain = noise(pp / 190.0) * 0.5 + noise(pp / 45.0) * 0.3 + noise(pp / 7.0) * 0.2;
    float3 steel = steelColor.rgb * (0.7 + 0.35 * grain);
    float fall = exp(-max(r - outer, 0.0) / (R * 1.5));
    float3 hull = steel * (0.4 + 0.9 * fall) + glowColor.rgb * fall * 0.035;
    float seamY = abs(frac(pp.y / 300.0 + 0.3) - 0.5) * 300.0 * unitSafe;
    float seamX = abs(frac(pp.x / 460.0 + 0.1) - 0.5) * 460.0 * unitSafe;
    float seam = max(smoothstep(2.5, 0.5, seamY), smoothstep(2.5, 0.5, seamX) * step(0.5, frac(pp.y / 600.0 + 0.45)));
    float lip = max(smoothstep(4.0, 2.5, seamY) * step(2.5, seamY), 0.0);
    hull *= 1.0 - seam * 0.45;
    hull *= 1.0 + lip * 0.25;
    float2 c = input.texCoord - 0.5;
    hull *= 1.0 - smoothstep(0.35, 0.95, length(c * float2(res.x / res.y, 1.0))) * 0.6;

    float3 col = hull;
    float alpha = 1.0;

    // The ring.
    if (r < outer + 2.0)
    {
        float t = clamp((r - R) / (outer - R), 0.0, 1.0);
        float slope = cos(t * 3.14159265);
        float lit = dot(n, lightDir) * slope;
        float ang = (d.x == 0.0 && d.y == 0.0) ? 0.0 : atan2(d.y, d.x);
        float3 ring = steelColor.rgb * 2.2 * (0.62 + 0.55 * lit) * (0.9 + 0.2 * noise(float2(ang * 40.0, t * 3.0)));
        ring *= 1.0 - smoothstep(0.03, 0.0, abs(t - 0.5)) * 0.45;
        ring = lerp(ring, float3(0.03, 0.035, 0.04), smoothstep(0.1, 0.06, t));

        // The bolts.
        float k = floor(ang / (TAU / 16.0) + 0.5);
        float ba = k * TAU / 16.0;
        float2 bc = centre + float2(cos(ba), sin(ba)) * R * 1.11;
        float2 bp = px - bc;
        float br = R * 0.034;
        float bolt = 1.0 - smoothstep(-1.0, 1.0, hexagon(float2(bp.x * cos(ba) + bp.y * sin(ba), -bp.x * sin(ba) + bp.y * cos(ba)), br));
        float boltLit = 0.65 + 0.5 * dot(normalize(bp + float2(1e-3, 1e-3)), lightDir);
        ring = lerp(ring, steelColor.rgb * 2.6 * boltLit, bolt);
        float edge = smoothstep(outer + 1.5, outer - 0.5, r) * smoothstep(R - 1.0, R + 1.0, r);
        col = lerp(col, ring, edge);
        col *= 1.0 - smoothstep(outer + 22.0, outer, r) * step(outer, r) * 0.35;
        alpha = smoothstep(R - 1.0, R + 1.0, r);
    }

    return float4(col * alpha, alpha) * opacity;
}
