// SPDX-License-Identifier: GPL-3.0-or-later
// A planispheric astrolabe, stereographically projected from the south
// celestial pole onto the plane of the equator: mater (graduated limb),
// plate (tropics, equator, almucantars, azimuths), rete (ecliptic ring,
// colures, 12 star pointers), and rule.

cbuffer Uniforms : register(b0)
{
    float4 litA;        // stars 0-3
    float4 litB;        // stars 4-7
    float4 litC;        // stars 8-11
    float4 brassColor;
    float4 enamelColor;
    float4 lampColor;
    float4 cloudColor;
    float itemWidth;
    float itemHeight;
    float rete;         // degrees: the sidereal time the rete is turned to
    float rule;         // degrees clockwise from the top
    float lat;          // plate latitude, degrees
    float litSigns;     // 0..12 signs lit round the ecliptic
    float glow;         // lamplight on the lit pointers
    float bloom;        // 0..1 flood of light
    float cloud;        // 0..1 cloud over the instrument
    float drift;        // cloud drift
    float fine;         // 1: degree ticks on the limb
    float inset;        // item size / instrument size (room for the halo)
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
static const float D2R = 0.01745329;
static const float EPS = 23.4393 * 0.01745329;

// The rete's stars: RA (hours), Dec (degrees).
static const float2 STARS[12] = {
    float2(0.1398, 29.0904), float2(3.1361, 40.9556), float2(4.5987, 16.5093),
    float2(6.7525, -16.7161), float2(10.1395, 11.9672), float2(11.0621, 61.7508),
    float2(13.4199, -11.1613), float2(14.261, 19.1824), float2(17.5822, 12.56),
    float2(18.6156, 38.7837), float2(20.6905, 45.2803), float2(23.0794, 15.2053)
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

float taper(float2 p, float r1, float r2, float h)
{
    p.x = abs(p.x);
    float b = (r1 - r2) / h;
    float a = sqrt(max(0.0, 1.0 - b * b));
    float k = dot(p, float2(-b, a));
    if (k < 0.0)
        return length(p) - r1;
    if (k > a * h)
        return length(p - float2(0.0, h)) - r2;
    return dot(p, float2(a, b)) - r1;
}

float vec4At(float4 v, int c)
{
    return c == 0 ? v.x : (c == 1 ? v.y : (c == 2 ? v.z : v.w));
}

float litOf(int i)
{
    if (i < 4) return vec4At(litA, i);
    if (i < 8) return vec4At(litB, i - 4);
    return vec4At(litC, i - 8);
}

float2 project(float ra, float dec, float req, float turn)
{
    float r = req * tan((PI * 0.5 - dec) * 0.5);
    float h = turn - ra;
    return float2(sin(h), cos(h)) * r;
}

float ring(float d, float w, float px)
{
    return 1.0 - smoothstep(w * 0.5, w * 0.5 + px, abs(d));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float R = 0.5 * min(res.x, res.y) / max(1.0, inset);
    float2 p = (input.texCoord * res - res * 0.5) / R * float2(1.0, -1.0);
    float px = 1.0 / R;
    float r = length(p);
    float south = lat < 0.0 ? -1.0 : 1.0;
    p.x *= south;
    float phi = abs(lat) * D2R;
    float lw = max(1.0, R / 260.0);

    float rCap = 0.8;
    float rEq = rCap / tan((PI * 0.5 + EPS) * 0.5);
    float rCan = rEq * tan((PI * 0.5 - EPS) * 0.5);

    float light = 0.86 + 0.26 * dot(normalize(p + float2(1e-4, 1e-4)), normalize(float2(-0.6, 0.8))) * smoothstep(0.0, 0.3, r);

    float3 brass = brassColor.rgb;
    float grain = noise(float2(r * 420.0, 0.5)) * 0.06 + noise(p * 60.0) * 0.05;
    float3 metal = brass * (0.8 + grain) * light;

    float3 col = float3(0.0, 0.0, 0.0);
    float alpha = smoothstep(1.0 + px, 1.0 - px, r);

    // Mater: the limb and its rim.
    float rawAng = (p.x == 0.0 && p.y == 0.0) ? 0.0 : atan2(p.x, p.y);
    float ang = glsl_mod(rawAng, TAU);
    col = metal * 0.92;
    float rim = smoothstep(0.965 - px, 0.965 + px, r);
    col = lerp(col, metal * (1.05 + 0.25 * (light - 0.86)), rim);
    col *= 1.0 - ring(r - 0.966, px * 1.2, px) * 0.5;
    col *= 1.0 - ring(r - 0.845, px * 1.4, px) * 0.55;

    float tickBand = step(0.905, r) * step(r, 0.95);
    float hourA = abs(frac(ang / TAU * 24.0 + 0.5) - 0.5) * TAU / 24.0 * r / px;
    float quarterA = abs(frac(ang / TAU * 96.0 + 0.5) - 0.5) * TAU / 96.0 * r / px;
    float degA = abs(frac(ang / TAU * 360.0 + 0.5) - 0.5) * TAU / 360.0 * r / px;
    float ticks = 0.0;
    ticks = max(ticks, 1.0 - smoothstep(lw * 0.7, lw * 0.7 + 1.0, hourA));
    ticks = max(ticks, (1.0 - smoothstep(lw * 0.5, lw * 0.5 + 1.0, quarterA)) * step(0.924, r));
    ticks = max(ticks, (1.0 - smoothstep(lw * 0.35, lw * 0.35 + 1.0, degA)) * step(0.938, r) * fine);
    col *= 1.0 - ticks * tickBand * 0.62;
    col *= 1.0 - ring(r - 0.905, lw * px, px) * 0.6;
    col *= 1.0 - ring(r - 0.95, lw * px, px) * 0.6;

    // Plate.
    float onPlate = smoothstep(0.845, 0.845 - px, r);
    if (onPlate > 0.0)
    {
        float3 enamel = enamelColor.rgb * (0.9 + 0.12 * noise(p * 9.0) + 0.05 * noise(p * 70.0));
        enamel *= 0.9 + 0.12 * (light - 0.86);
        float lines = 0.0;
        float faint = 0.0;
        lines = max(lines, ring(r - rCan, lw * px, px) * 0.8);
        lines = max(lines, ring(r - rEq, lw * px, px) * 0.8);
        lines = max(lines, ring(r - rCap, lw * px * 1.4, px));

        float horizonR = 0.0;
        float horizonC = 0.0;
        for (int i = 0; i < 9; i++)
        {
            float h = (float)i * 10.0 * D2R;
            float top = rEq * tan((PI - h - phi) * 0.5);
            float bot = -rEq * tan((phi - h) * 0.5);
            float cy = (top + bot) * 0.5;
            float rad = (top - bot) * 0.5;
            if (i == 0)
            {
                horizonR = rad;
                horizonC = cy;
            }
            float d = length(p - float2(0.0, cy)) - rad;
            lines = max(lines, ring(d, (i == 0 ? 1.8 : 1.0) * lw * px, px) * (i == 0 ? 1.0 : 0.6));
        }
        float zy = rEq * tan((PI * 0.5 - phi) * 0.5);
        float2 zp = p - float2(0.0, zy);
        lines = max(lines, (1.0 - smoothstep(0.012, 0.012 + px, length(zp))) * 0.8);

        float above = step(length(p - float2(0.0, horizonC)), horizonR);
        float ny = -rEq * tan((PI * 0.5 + phi) * 0.5);
        float half_ = (zy - ny) * 0.5;
        float my = (zy + ny) * 0.5;
        for (int ai = 1; ai < 6; ai++)
        {
            float A = (float)ai * 30.0 * D2R;
            float cx = half_ / tan(A);
            float rad = half_ / sin(A);
            float d1 = length(p - float2(cx, my)) - rad;
            float d2 = length(p - float2(-cx, my)) - rad;
            faint = max(faint, ring(min(abs(d1), abs(d2)), lw * px, px) * above);
        }
        faint = max(faint, ring(p.x, lw * px, px) * step(-rCap, p.y));
        faint = max(faint, ring(p.y, lw * px, px) * 0.8);
        faint *= step(r, rCap);
        lines *= step(r, rCap + px * 2.0);
        float3 engraved = lerp(enamel, brass * 1.15, max(lines, faint * 0.55) * 0.75);
        float3 plateCol = lerp(engraved, metal * 0.7, smoothstep(rCap + px, rCap + px * 3.0, r));
        col = lerp(col, plateCol, onPlate);
    }

    // Rete.
    float turn = rete * D2R;
    float ca = cos(turn);
    float sa = sin(turn);
    float reteAlpha = 0.0;
    float3 reteCol = metal * 1.08;
    float lamp = 0.0;

    reteAlpha = max(reteAlpha, ring(r - (rCap - 0.018), 0.036, px));
    float2 eCentre = project(18.0 * PI / 12.0, 0.0, 1.0, turn);
    eCentre = normalize(eCentre) * (rCap - rCan) * 0.5;
    float eRad = (rCap + rCan) * 0.5;
    float eD = length(p - eCentre) - eRad;
    float band = ring(eD + 0.022, 0.05, px);
    if (band > 0.0)
    {
        float rr = length(p);
        float dec = PI * 0.5 - 2.0 * atan(rr / rEq);
        float ra = turn - ((p.x == 0.0 && p.y == 0.0) ? 0.0 : atan2(p.x, p.y));
        float lamY = sin(ra) * cos(EPS) + tan(dec) * sin(EPS);
        float lamX = cos(ra);
        float lam = glsl_mod((lamY == 0.0 && lamX == 0.0) ? 0.0 : atan2(lamY, lamX), TAU);
        float signIdx = floor(lam / (PI / 6.0));
        float divA = abs(frac(lam / (PI / 6.0) + 0.5) - 0.5) * (PI / 6.0) * rr / px;
        float tenA = abs(frac(lam / (PI / 18.0) + 0.5) - 0.5) * (PI / 18.0) * rr / px;
        float div = 1.0 - smoothstep(lw * 0.8, lw * 0.8 + 1.0, divA);
        float ten = (1.0 - smoothstep(lw * 0.5, lw * 0.5 + 1.0, tenA)) * step(abs(eD + 0.022), 0.012);
        float3 bandCol = metal * 1.08 * (1.0 - div * 0.55) * (1.0 - ten * 0.35);
        float signLit = clamp(litSigns - signIdx, 0.0, 1.0);
        bandCol = lerp(bandCol, lampColor.rgb * (1.1 - div * 0.4), signLit * 0.7 * glow);
        reteCol = lerp(reteCol, bandCol, band);
        lamp = max(lamp, signLit * band * 0.6);
        reteAlpha = max(reteAlpha, band);
    }

    float2 q = float2(p.x * ca - p.y * sa, p.x * sa + p.y * ca);
    float bars = max(ring(q.x, 0.016, px), ring(q.y, 0.016, px)) * step(r, rCap - 0.01) * step(0.05, r);
    reteAlpha = max(reteAlpha, bars * 0.95);

    for (int si = 0; si < 12; si++)
    {
        float2 st = STARS[si];
        float ra = st.x * PI / 12.0;
        float dec = st.y * D2R;
        float2 tip = project(ra, dec, rEq, turn);
        float tr = length(tip);
        float2 u = tr > 1e-4 ? tip / tr : float2(0.0, 1.0);
        float uc = dot(u, eCentre);
        float te = uc + sqrt(max(0.0, uc * uc - dot(eCentre, eCentre) + eRad * eRad)) - 0.022;
        float tb = rCap - 0.018;
        if (abs(te - tr) < abs(tb - tr))
            tb = te;
        if (abs(0.045 - tr) < abs(tb - tr))
            tb = 0.045;
        float away = tb - tr;
        float side = away >= 0.0 ? 1.0 : -1.0;
        float flame = clamp(abs(away), 0.065, 0.095);
        float2 base = u * (tr + side * flame);
        float2 dir = normalize(tip - base);
        float2 lp = p - base;
        float2 local = float2(dot(lp, float2(dir.y, -dir.x)), dot(lp, dir));
        local.x += sin(local.y / flame * PI) * 0.01;
        float d = taper(local, 0.019, 0.0035, flame);
        float fill = 1.0 - smoothstep(-px, px, d);
        float2 hold = u * tb;
        float2 ba = hold - base;
        float t = clamp(dot(p - base, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
        float strut = ring(length(p - base - ba * t), 0.009, px) * step(flame + 0.005, abs(away));
        float l = litOf(si);
        float eye = 1.0 - smoothstep(0.009, 0.009 + px, length(p - tip));
        reteAlpha = max(reteAlpha, max(fill, strut));
        reteCol = lerp(reteCol, metal * 1.06, strut * (1.0 - fill));
        reteCol = lerp(reteCol, lerp(metal * 1.14, lampColor.rgb * 1.25, l * glow), fill);
        reteCol = lerp(reteCol, lerp(enamelColor.rgb * 0.5, float3(1.0, 0.97, 0.88), l), eye * fill);
        lamp = max(lamp, l * glow * exp(-length(p - tip) / 0.05) * 0.75);
    }

    reteAlpha = max(reteAlpha, 1.0 - smoothstep(0.045, 0.045 + px, r));
    col = lerp(col, reteCol * (0.95 + 0.1 * (light - 0.86)), reteAlpha);

    // The rule.
    float rrRule = rule * D2R * south;
    float2 ru = float2(sin(rrRule), cos(rrRule));
    float along = dot(p, ru);
    float across = dot(p, float2(ru.y, -ru.x));
    float halfW = lerp(0.028, 0.006, smoothstep(0.55, 0.955, abs(along)));
    float ruleIn = (1.0 - smoothstep(halfW, halfW + px, abs(across))) * step(abs(along), 0.955);
    float3 ruleCol = metal * (1.12 + 0.12 * sign(across));
    ruleCol *= 1.0 - ring(across, lw * px, px) * 0.6 * step(abs(along), 0.95);
    col = lerp(col, ruleCol, ruleIn);
    float pin = 1.0 - smoothstep(0.03, 0.03 + px, r);
    col = lerp(col, metal * 1.2, pin);
    col = lerp(col, metal * 0.45, 1.0 - smoothstep(0.011, 0.011 + px, r));

    // Light, weather.
    col += lampColor.rgb * lamp * 0.9;
    float sky = fbm(p * 2.2 + float2(drift, drift * 0.3)) * 1.1 - 0.15;
    float cloudMask = clamp(sky, 0.0, 1.0) * cloud;
    col = lerp(col, cloudColor.rgb * (0.7 + 0.5 * sky), cloudMask * 0.85);
    col = lerp(col, lampColor.rgb * 1.2 + 0.1, bloom * 0.55);
    float halo = bloom * exp(-max(0.0, r - 1.0) * 7.0) * step(1.0, r) * 0.8;
    col = lerp(col, lampColor.rgb, halo * (1.0 - alpha));
    alpha = max(alpha, halo);

    return float4(col * alpha, alpha) * opacity;
}
