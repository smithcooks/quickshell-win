// SPDX-License-Identifier: GPL-3.0-or-later
// The churning of the ocean of milk, for the "Samudra Manthan" lock:
// dusk sky, milk ocean, Mount Mandara, serpent Vasuki coiled around it,
// splash ring, Halahala poison, and Amrita pillar of light.

cbuffer Uniforms : register(b0)
{
    float4 goldColor;
    float4 pigmentColor;
    float4 poisonColor;
    float4 amritaColor;
    float itemWidth;
    float itemHeight;
    float time;
    float churn;       // radians the rod has turned
    float pull;        // -1 left (asuras) .. 1 right (devas)
    float splash;      // 0..1 ring of foam
    float poison;      // 0..1 Halahala across the sea
    float amrita;      // 0..1 light of the amrita
    float mx;          // mountain's centre, 0..1 across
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

static const float HORIZON = 0.6;
static const float FOOT = 0.655;
static const float SUMMIT = 0.155;
static const float COIL_TOP = 0.3;
static const float COIL_BOTTOM = 0.585;
static const float TURNS = 4.0;
static const float ROPE = 0.042;
static const float LEFT_Y = 0.405;
static const float RIGHT_Y = 0.465;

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
        p = p * 2.07 + float2(13.1, 7.7);
        a *= 0.5;
    }
    return v;
}

float mountainW(float y)
{
    float t = clamp((y - 0.25) / (FOOT - 0.25), 0.0, 1.0);
    float w = 0.084 + 0.03 * t * t;
    w += 0.007 * sin(y * 31.0 + 1.0) + 0.004 * sin(y * 83.0 + 2.1) + 0.002 * sin(y * 191.0);
    return w;
}

float summit(float x)
{
    float c = SUMMIT + abs(x) * 1.7;
    float l = SUMMIT + 0.05 + abs(x + 0.052) * 1.5;
    float r = SUMMIT + 0.035 + abs(x - 0.05) * 1.9;
    float top = min(c, min(l, r));
    top += 0.006 * sin(x * 120.0) + 0.003 * sin(x * 310.0 + 1.0);
    return top;
}

float3 skin(float u, float v, float3 tint)
{
    float tube = sqrt(max(0.0, 1.0 - v * v));
    float3 back = lerp(float3(0.06, 0.2, 0.17), tint * 0.5, 0.3);
    float3 belly = float3(0.88, 0.78, 0.52);
    float bellyW = smoothstep(0.35, 0.62, v);
    float3 c = lerp(back, belly, bellyW);
    float2 g = float2(u * 52.0, v * 4.0);
    g.x += floor(g.y) * 0.5;
    float2 f = abs(frac(g) - 0.5);
    float scale = smoothstep(0.38, 0.5, f.x + f.y);
    c *= 1.0 - scale * 0.22 * (1.0 - bellyW);
    c *= 0.9 + 0.2 * noise(float2(u * 3.0, 0.5));
    c *= 1.0 - smoothstep(0.46, 0.5, abs(frac(u * 15.0) - 0.5)) * 0.15 * bellyW;
    c = lerp(c, float3(0.97, 0.74, 0.32), (1.0 - smoothstep(0.05, 0.12, abs(v + 0.3))) * 0.5);
    float light = 0.3 + 0.75 * tube * (0.75 + 0.25 * (-v));
    c *= light;
    float sheenArg = (v + 0.45) * 4.0;
    c += float3(0.9, 0.95, 0.85) * exp(-(sheenArg * sheenArg)) * 0.1;
    return c;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 uv = input.texCoord;
    float aspect = itemWidth / max(1.0, itemHeight);
    float x = (uv.x - mx) * aspect;
    float y = uv.y;
    float px = 1.0 / max(1.0, itemHeight);
    float t = time;

    float3 gold = goldColor.rgb;
    float3 pigment = pigmentColor.rgb;
    float3 duskHi = float3(0.98, 0.58, 0.26);

    // Sky.
    float3 col = lerp(float3(0.02, 0.03, 0.1), float3(0.12, 0.06, 0.2), smoothstep(0.0, 0.42, y));
    col = lerp(col, float3(0.46, 0.18, 0.16), smoothstep(0.34, HORIZON, y));
    col = lerp(col, pigment * 0.3, 0.2 * (1.0 - smoothstep(0.0, 0.5, y)));
    float glowR = length(float2(x * 0.6, (y - HORIZON) * 1.7));
    col += duskHi * exp(-glowR * 3.0) * 0.5;

    // Stars.
    float2 sg = uv * float2(aspect, 1.0) * 90.0;
    float2 sc = floor(sg);
    float sh = hash(sc);
    float star = step(0.975, sh) * smoothstep(0.2, 0.0, length(frac(sg) - 0.5 - (float2(hash(sc + 3.0), hash(sc + 7.0)) - 0.5) * 0.5));
    star *= (0.6 + 0.4 * sin(t * 1.7 + sh * 40.0)) * (1.0 - smoothstep(0.1, 0.5, y));
    col += float3(1.0, 0.95, 0.85) * star * 0.9;

    // Rays of the amrita and poison darkening.
    float rayA = (x == 0.0 && FOOT == y) ? 0.0 : atan2(x, (FOOT - y));
    float rays = (0.5 + 0.5 * sin(rayA * 22.0)) * exp(-length(float2(x, y - FOOT)) * 1.6);
    col += amritaColor.rgb * rays * amrita * 0.5 * step(y, HORIZON + 0.02);
    col = lerp(col, poisonColor.rgb * 0.45, poison * 0.45 * step(y, HORIZON));

    // Ocean of milk.
    float onSea = step(HORIZON, y);
    if (onSea > 0.0)
    {
        float depthVal = y - HORIZON;
        float z = 1.0 / (depthVal + 0.025);
        float3 milk = lerp(float3(0.8, 0.76, 0.72), float3(0.5, 0.54, 0.63), smoothstep(0.0, 0.34, depthVal));
        float fres = exp(-depthVal * 11.0);
        float3 reflect_ = lerp(float3(0.5, 0.24, 0.2), duskHi, exp(-abs(x) * 1.6) * 0.8);
        float3 sea = lerp(milk, reflect_, fres * 0.6);

        float swell = fbm(float2(x * z * 0.3, z * 5.5 + t * 0.35)) - 0.5;
        swell *= smoothstep(0.0, 0.05, depthVal);
        sea *= 1.0 + swell * 0.3;

        float2 q = float2(x, (y - FOOT) * 4.4);
        float r = length(q);
        float a = (q.x == 0.0 && q.y == 0.0) ? 0.0 : atan2(q.y, q.x);
        float arms = sin(a * 3.0 + log(r + 0.03) * 2.6 - t * 0.8 - churn * 2.0);
        float streak = smoothstep(0.9, 0.995, arms) * exp(-r * 1.1) * smoothstep(0.03, 0.12, r);
        float band = (0.5 + 0.5 * arms) * exp(-r * 1.6);
        sea = lerp(sea, sea * 0.9, band * 0.5);
        sea = lerp(sea, float3(0.95, 0.94, 0.92), streak * 0.7);

        float spin = a - t * 0.3 - churn * 0.5;
        float curls = smoothstep(0.5, 0.78, fbm(float2(cos(spin), sin(spin)) * 2.2 + float2(r * 9.0, 0.0))) * exp(-r * 3.0) * smoothstep(0.02, 0.07, r);
        sea = lerp(sea, float3(0.96, 0.95, 0.93), curls * 0.75);

        float collar = exp(-max(0.0, r - 0.09) * 22.0) * smoothstep(0.03, 0.08, r) * (0.6 + 0.4 * noise(float2(a * 9.0 - t * 1.2, 1.0)));
        sea = lerp(sea, float3(1.0, 0.99, 0.97), collar * 0.8);

        float2 gg = float2(x * z * 6.0, z * 14.0);
        float glint = step(0.96, hash(floor(gg + float2(floor(t * 1.5), 0.0)))) * smoothstep(0.3, 0.0, length((frac(gg) - 0.5) * float2(0.55, 2.2)));
        sea += float3(1.0, 0.86, 0.66) * glint * 0.3 * smoothstep(0.0, 0.03, depthVal) * (1.0 - smoothstep(0.08, 0.3, depthVal));

        sea *= 1.0 - 0.3 * exp(-x * x / 0.012) * smoothstep(0.0, 0.02, y - FOOT) * exp(-(y - FOOT) * 5.0);

        float ringR = splash * 0.6;
        float ringMask = exp(-abs(r - ringR) * 36.0) * (1.0 - splash) * step(0.001, splash);
        sea = lerp(sea, float3(1.0, 1.0, 1.0), ringMask * 0.75);

        float reach = poison * 1.35;
        float ragged = reach + (fbm(q * 3.0 + float2(t * 0.2, 0.0)) - 0.5) * 0.35;
        float venom = smoothstep(ragged, ragged - 0.12, r) * step(0.001, poison);
        float venomEdge = exp(-abs(r - ragged) * 18.0) * step(0.001, poison);
        sea = lerp(sea, poisonColor.rgb * (0.55 + 0.3 * fbm(q * 6.0 - t * 0.3)) + streak * 0.08, venom * 0.92);
        sea += float3(0.5, 0.42, 1.0) * venomEdge * 0.5 * poison;

        float goldReach = amrita * 1.6;
        float golden = smoothstep(goldReach, goldReach - 0.4, r);
        sea = lerp(sea, lerp(amritaColor.rgb, float3(1.0, 0.98, 0.9), streak * 0.6 + curls * 0.5), golden * amrita * 0.8);
        col = sea;
    }

    col = lerp(col, lerp(float3(0.82, 0.5, 0.36), duskHi, exp(-abs(x) * 1.2) * 0.5), exp(-abs(y - HORIZON) * 90.0) * 0.45);

    // Mount Mandara.
    float w = mountainW(y);
    float top = summit(x);
    float inMountain = (1.0 - smoothstep(w - px * 1.5, w + px * 1.5, abs(x)))
        * smoothstep(top - px * 1.5, top + px * 1.5, y) * step(y, FOOT);
    if (inMountain > 0.0)
    {
        float nx = clamp(x / max(w, 1e-4), -1.0, 1.0);
        float round_ = sqrt(max(0.0, 1.0 - nx * nx));
        float lit = 0.35 + 0.65 * clamp(0.55 - nx * 0.6, 0.0, 1.0);
        float rock = fbm(float2(x * 26.0, y * 30.0));
        float ledgeY = y * 22.0 + rock * 1.6 + sin(x * 40.0) * 0.2;
        float ledge = smoothstep(0.0, 0.08, frac(ledgeY)) * (1.0 - smoothstep(0.08, 0.5, frac(ledgeY)));
        float3 stone = lerp(float3(0.12, 0.11, 0.15), float3(0.3, 0.26, 0.29), rock);
        stone *= (0.5 + 0.5 * round_) * lit;
        stone += float3(0.25, 0.2, 0.18) * ledge * lit * 0.5;
        float vein = 1.0 - smoothstep(0.0, 0.02, abs(fbm(float2(x * 18.0 + 3.0, y * 24.0)) - 0.5));
        stone = lerp(stone, gold * 0.95, vein * 0.3 * lit);
        float ax = abs(nx);
        float ax2 = ax * ax;
        stone += duskHi * (ax * ax2 * ax2) * 0.35;
        stone += duskHi * exp(-(y - top) * 60.0) * 0.25;
        stone += amritaColor.rgb * amrita * 0.35 * (1.0 - abs(nx));
        stone = lerp(stone, poisonColor.rgb * 0.4, poison * 0.35);
        stone = lerp(stone, float3(0.86, 0.84, 0.8), smoothstep(FOOT - 0.014, FOOT, y) * 0.55);
        col = lerp(col, stone, inMountain);
    }

    // Vasuki.
    float3 tint = pigment;
    if (y > COIL_TOP - ROPE && y < COIL_BOTTOM + ROPE * 1.5)
    {
        float rc = mountainW(y) + ROPE * 0.3;
        float pitch = (COIL_BOTTOM - COIL_TOP) / TURNS;
        for (int k = 0; k < 2; k++)
        {
            float sgn = k == 0 ? -1.0 : 1.0;
            float turnPh = (sgn * PI * 0.5 + churn) / TAU;
            float n = floor((y - COIL_TOP) / pitch - turnPh);
            float cy = COIL_TOP + pitch * (n + 0.5 + turnPh);
            float2 cp = float2(sgn * (mountainW(cy) + ROPE * 0.3), cy);
            float2 dv = (float2(x, y) - cp) / (ROPE * 0.36);
            float cap = (1.0 - smoothstep(0.85, 1.0, length(dv))) * step(0.0, n) * step(n, TURNS - 1.0);
            if (cap > 0.0)
            {
                float3 s = skin(0.4 * n + 0.1, dv.y * 0.9, tint) * (0.6 + 0.3 * sqrt(max(0.0, 1.0 - dot(dv, dv))));
                col = lerp(col, s, cap);
            }
        }
        if (abs(x) < rc)
        {
            float phi = asin(clamp(x / rc, -1.0, 1.0));
            float along = (y - COIL_TOP) / pitch - (phi + churn) / TAU;
            float band = (frac(along) - 0.5) * pitch;
            float turn = floor(along);
            float within = step(0.0, turn) * step(turn, TURNS - 1.0);
            float half_ = ROPE * 0.5 * (0.7 + 0.3 * cos(phi));
            float v = band / half_;
            float on = (1.0 - smoothstep(0.85, 1.0, abs(v))) * within;
            float shadow = exp(-max(0.0, band - half_) / (ROPE * 0.35)) * step(half_, band) * step(0.0, turn) * step(turn, TURNS - 0.5) * inMountain;
            col *= 1.0 - shadow * 0.5;
            if (on > 0.0)
            {
                float3 s = skin(phi / TAU * 2.5 + floor(along) * 0.37, v, tint);
                s *= 0.45 + 0.55 * cos(phi);
                col = lerp(col, s, on);
            }
        }
    }

    float headX = -(mx * aspect - 0.11);
    float side = x < 0.0 ? -1.0 : 1.0;
    float y0 = side < 0.0 ? LEFT_Y : RIGHT_Y;
    float edgeX = abs(x) - mountainW(y0);
    if (edgeX > -0.02 && (side > 0.0 || x > headX))
    {
        float slide = pull * 0.08 + t * 0.005;
        float span = side < 0.0 ? abs(headX) - mountainW(y0) : 1.0;
        float yc = y0 + 0.035 * sin(clamp(edgeX / span, 0.0, 1.0) * PI) + 0.012 * sin(edgeX * 7.0 + side);
        if (side > 0.0)
        {
            float dip = max(0.1, (0.56 - mx) * aspect - mountainW(y0));
            float fr = edgeX / dip;
            yc = y0 + (HORIZON + 0.05 - y0) * fr * fr + 0.008 * sin(edgeX * 9.0);
        }
        if (side < 0.0)
            yc -= 0.1 * smoothstep(headX + 0.09, headX, x);
        float v = (y - yc) / (ROPE * 0.5);
        float on = (1.0 - smoothstep(0.85, 1.0, abs(v))) * (1.0 - inMountain * step(0.0, -edgeX + 0.004));
        on *= side > 0.0 ? 1.0 - smoothstep(HORIZON - 0.001, HORIZON + 0.002, y) : 1.0;
        if (on > 0.0)
        {
            float3 s = skin(edgeX * 2.2 - slide * side, v, tint);
            col = lerp(col, s, on);
        }
    }

    // Neck, hood, and head.
    {
        float2 h = float2(x - headX, y);
        float nv = (h.x + 0.004) / (ROPE * 0.5);
        float neck = (1.0 - smoothstep(0.85, 1.0, abs(nv))) * step(0.28, y) * step(y, LEFT_Y - 0.1 + ROPE * 0.2);
        col = lerp(col, skin(y * 2.5, nv * 0.8 - 0.1, tint), neck);

        float2 hq = (h - float2(0.0, 0.262)) / float2(0.052, 0.062);
        float hqyPos = max(hq.y, 0.0);
        float hw = lerp(0.32, 1.0, smoothstep(-1.0, -0.1, hq.y)) * sqrt(max(0.0, 1.0 - hqyPos * hqyPos));
        hw = hq.y > 1.0 ? 0.0 : hw;
        float hood = (1.0 - smoothstep(hw - 0.06, hw, abs(hq.x))) * step(-1.0, hq.y);
        if (hood > 0.0)
        {
            float rim = smoothstep(hw - 0.2, hw - 0.06, abs(hq.x));
            float3 hc = lerp(float3(0.06, 0.2, 0.17), tint * 0.5, 0.3);
            float throat = 1.0 - smoothstep(0.26, 0.34, abs(hq.x) / max(hw, 0.2));
            float plates = smoothstep(0.4, 0.5, abs(frac(hq.y * 3.5) - 0.5));
            hc = lerp(hc, float3(0.86, 0.76, 0.5) * (1.0 - plates * 0.3), throat * 0.85);
            float hqxNorm = hq.x / max(hw, 0.2);
            hc *= 0.55 + 0.45 * sqrt(max(0.0, 1.0 - hqxNorm * hqxNorm));
            hc = lerp(hc, gold, rim * 0.75);
            col = lerp(col, hc, hood);
        }

        float2 hh = (h - float2(0.0, 0.2)) / float2(0.02, 0.026);
        float head = 1.0 - smoothstep(0.9, 1.0, length(hh * float2(1.0, 1.0 + 0.25 * step(0.0, hh.y))));
        float3 headCol = lerp(float3(0.07, 0.22, 0.18), tint * 0.5, 0.3) * (0.6 + 0.4 * sqrt(max(0.0, 1.0 - dot(hh, hh))));
        col = lerp(col, headCol, head);
        float eyes = (1.0 - smoothstep(0.12, 0.22, length(hh - float2(-0.42, -0.05))))
                   + (1.0 - smoothstep(0.12, 0.22, length(hh - float2(0.42, -0.05))));
        col = lerp(col, lerp(float3(1.0, 0.78, 0.3), float3(1.0, 0.25, 0.15), poison), eyes * head);
    }

    // Amrita pillar.
    float pillar = exp(-abs(x) * 26.0) * smoothstep(FOOT + 0.02, 0.0, y) * amrita;
    col += amritaColor.rgb * pillar * 0.9;
    col = lerp(col, amritaColor.rgb * 1.1 + 0.1, amrita * amrita * 0.18);

    return float4(clamp(col, 0.0, 1.0), 1.0) * opacity;
}
