// SPDX-License-Identifier: GPL-3.0-or-later
// The Siege clock's face: a round buckler as a twelve-hour dial.
// Rolled steel rim with rivets, gyronny-of-twelve face, firelit watch
// quarter, sixty punched minute marks, domed steel boss, sword hour hand,
// and spear minute hand.

cbuffer Uniforms : register(b0)
{
    float4 fieldColor;
    float4 steelColor;
    float4 goldColor;
    float4 fireColor;
    float itemWidth;
    float itemHeight;
    float hour;        // 0..24, local time
    float minute;      // 0..60
    float inset;       // item size / buckler size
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

float fill(float d, float px)
{
    return 1.0 - smoothstep(-px, px, d);
}

float box(float2 p, float2 b)
{
    float2 d = abs(p) - b;
    return length(max(d, float2(0.0, 0.0))) + min(max(d.x, d.y), 0.0);
}

float2 handSpace(float2 p, float a)
{
    float2 dir = float2(sin(a), cos(a));
    return float2(dot(p, dir), dot(p, float2(dir.y, -dir.x)));
}

float sword(float2 q, out float d)
{
    float pommel = length(q - float2(-0.15, 0.0)) - 0.042;
    float grip = box(q - float2(-0.045, 0.0), float2(0.075, 0.021));
    float guard = box(q - float2(0.045, 0.0), float2(0.018, 0.13)) - 0.006;
    float t = clamp((q.x - 0.06) / 0.56, 0.0, 1.0);
    float half_ = lerp(0.044, 0.03, t) * (1.0 - smoothstep(0.84, 1.0, t));
    float blade = max(abs(q.y) - half_, max(0.06 - q.x, q.x - 0.62));
    d = blade;
    float part = 1.0;
    if (guard < d) { d = guard; part = 2.0; }
    if (pommel < d) { d = pommel; part = 2.0; }
    if (grip < d) { d = grip; part = 3.0; }
    return part;
}

float spear(float2 q, out float d)
{
    float shaft = box(q - float2(0.24, 0.0), float2(0.45, 0.013));
    float socket = box(q - float2(0.7, 0.0), float2(0.022, 0.02));
    float t = clamp((q.x - 0.71) / 0.17, 0.0, 1.0);
    float tPow = t > 0.0 ? pow(t, 0.62) : 0.0;
    float half_ = 0.056 * sin(tPow * PI) * (1.0 - 0.2 * t);
    float head = max(abs(q.y) - half_, max(0.71 - q.x, q.x - 0.88));
    float butt = length(q - float2(-0.21, 0.0)) - 0.02;
    d = head;
    float part = 1.0;
    if (socket < d) { d = socket; part = 2.0; }
    if (butt < d) { d = butt; part = 2.0; }
    if (shaft < d) { d = shaft; part = 3.0; }
    return part;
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

    float3 steel = steelColor.rgb;
    float3 gold = goldColor.rgb;
    float3 fire = fireColor.rgb;
    float2 L = normalize(float2(-0.6, 0.8));
    float h12 = glsl_mod(hour, 12.0);

    float shadow = (1.0 - smoothstep(0.96, 1.12, length(p - float2(0.03, -0.05)))) * 0.55;

    float3 col = float3(0.0, 0.0, 0.0);
    float a = fill(r - 1.0, px);

    // Face.
    float gyron = glsl_mod(floor(ang / (TAU / 12.0)), 2.0);
    float3 field = fieldColor.rgb * lerp(1.0, 0.72, gyron);
    float quarter = floor(h12 / 3.0);
    float inQuarter = step(quarter * PI / 2.0, ang) * step(ang, (quarter + 1.0) * PI / 2.0);
    field = lerp(field, field * 1.25 + fire * 0.18, inQuarter * 0.85);
    field *= 0.9 + 0.12 * noise(p * 18.0) + 0.05 * noise(float2(r * 60.0, ang * 7.0));
    field *= 0.78 + 0.3 * (1.0 - smoothstep(0.2, 0.9, r)) + 0.1 * dot(p, L);
    col = field;

    // Sixty punched marks.
    float m = ang / (TAU / 60.0);
    float mi = floor(m + 0.5);
    float2 mp = float2(sin(mi * TAU / 60.0), cos(mi * TAU / 60.0)) * 0.83;
    float five = step(glsl_mod(mi, 5.0), 0.5);
    float punch = fill(length(p - mp) - lerp(0.012, 0.022, five), px);
    col = lerp(col, steel * 0.9, punch * 0.9);

    // Rim.
    float rim = smoothstep(0.885 - px, 0.885 + px, r);
    float roll = cos((r - 0.945) / 0.055 * PI * 0.5);
    float lit = dot(normalize(p + float2(1e-5, 1e-5)), L);
    float3 rimCol = steel * (0.62 + 0.28 * roll + 0.3 * lit * roll) * (0.92 + 0.12 * noise(float2(ang * 40.0, r * 30.0)));
    col = lerp(col, rimCol, rim);
    float jointArg = (r - 0.885) / (px * 1.2);
    col *= 1.0 - 0.5 * exp(-(jointArg * jointArg));

    // Rivets.
    float hi = floor(ang / (TAU / 12.0) + 0.5);
    float2 hp = float2(sin(hi * TAU / 12.0), cos(hi * TAU / 12.0)) * 0.943;
    float big = step(glsl_mod(hi, 3.0), 0.5);
    float rr = lerp(0.028, 0.04, big);
    float2 rq = (p - hp) / rr;
    float rivet = fill(length(p - hp) - rr, px);
    float3 rivCol = steel * (0.75 + 0.45 * clamp(dot(rq, L), -1.0, 1.0)) + steel * 0.35 * exp(-dot(rq + L * 0.4, rq + L * 0.4) * 4.0);
    col = lerp(col, rivCol, rivet);
    col *= 1.0 - 0.35 * (1.0 - smoothstep(0.0, 1.8 * px, abs(length(p - hp) - rr)));

    // Boss.
    float bossR = 0.2;
    float boss = fill(r - bossR, px);
    float2 bq = p / bossR;
    float dome = sqrt(max(0.0, 1.0 - dot(bq, bq)));
    float3 n = normalize(float3(bq, dome * 1.4));
    float3 bossL = normalize(float3(-0.6, 0.8, 0.9));
    float diff = clamp(dot(n, bossL), 0.0, 1.0);
    float specBase = clamp(dot(reflect(-bossL, n), float3(0.0, 0.0, 1.0)), 0.0, 1.0);
    float spec = specBase > 0.0 ? pow(specBase, 18.0) : 0.0;
    float3 bossCol = steel * (0.35 + 0.75 * diff) + float3(1.0, 1.0, 1.0) * spec * 0.6;
    float flange = smoothstep(bossR - px, bossR + px, r) * fill(r - 0.265, px);
    col = lerp(col, steel * (0.7 + 0.25 * lit), flange);
    float bi = floor(ang / (TAU / 8.0) + 0.5);
    float2 bp = float2(sin(bi * TAU / 8.0), cos(bi * TAU / 8.0)) * 0.235;
    col = lerp(col, steel * (0.9 + 0.4 * dot(normalize(p - bp + float2(1e-5, 1e-5)), L)), fill(length(p - bp) - 0.016, px));
    col = lerp(col, bossCol, boss);
    float bossJoint = (r - bossR) / (px * 1.2);
    col *= 1.0 - 0.4 * exp(-(bossJoint * bossJoint)) * (1.0 - boss * 0.5);

    // Hands.
    float ha = h12 / 12.0 * TAU + minute / 60.0 * TAU / 12.0;
    float ma = minute / 60.0 * TAU;
    float2 off = float2(0.022, -0.032);
    float dS, dP, dSs, dPs;
    float partS = sword(handSpace(p, ha), dS);
    float partP = spear(handSpace(p, ma), dP);
    sword(handSpace(p - off, ha), dSs);
    spear(handSpace(p - off, ma), dPs);
    float sh = max(1.0 - smoothstep(-0.005, 0.03, dSs), 1.0 - smoothstep(-0.005, 0.03, dPs));
    col *= 1.0 - 0.45 * sh * a;

    // Spear under sword.
    float spearA = fill(dP, px);
    float2 sq = handSpace(p, ma);
    float3 spearCol = partP == 1.0 ? steel * (1.05 - 0.17 * sign(sq.y))
                    : (partP == 2.0 ? steel * 0.55 : float3(0.42, 0.29, 0.17) * (0.85 + 0.2 * noise(float2(sq.x * 90.0, sq.y * 400.0))));
    float spineArg = sq.y / 0.004;
    spearCol *= partP == 1.0 ? 1.0 - 0.35 * exp(-(spineArg * spineArg)) : 1.0;
    col = lerp(col, spearCol, spearA);
    col *= 1.0 - 0.6 * (1.0 - smoothstep(0.0, 1.6 * px, abs(dP))) * spearA;

    // Sword.
    float swordA = fill(dS, px);
    float2 wq = handSpace(p, ha);
    float3 swordCol;
    if (partS == 1.0)
    {
        float fullArg = wq.y / 0.009;
        float fuller = exp(-(fullArg * fullArg)) * (1.0 - smoothstep(0.4, 0.5, wq.x));
        swordCol = steel * (1.0 + 0.18 * sign(wq.y)) * (1.0 - 0.3 * fuller);
    }
    else if (partS == 2.0)
    {
        swordCol = gold * (0.85 + 0.3 * clamp(dot(normalize(p + float2(1e-5, 1e-5)), L), -1.0, 1.0));
    }
    else
    {
        swordCol = float3(0.24, 0.14, 0.09) * (0.8 + 0.4 * step(0.5, frac(wq.x * 70.0 + wq.y * 20.0)));
    }
    col = lerp(col, swordCol, swordA);
    col *= 1.0 - 0.6 * (1.0 - smoothstep(0.0, 1.6 * px, abs(dS))) * swordA;

    // Pivot.
    float pivot = fill(r - 0.032, px);
    col = lerp(col, gold * (0.9 + 0.5 * dot(normalize(p + float2(1e-5, 1e-5)), L)), pivot);

    // Outer outline.
    col *= 1.0 - 0.6 * (1.0 - smoothstep(0.0, 2.0 * px, abs(r - 1.0)));

    float4 outc = float4(col * a, a);
    outc = outc + float4(0.0, 0.0, 0.0, shadow) * (1.0 - a);
    return outc * opacity;
}
