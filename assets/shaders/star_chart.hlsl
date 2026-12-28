// SPDX-License-Identifier: GPL-3.0-or-later
// The sky over the wallpaper as an engraved star chart, looking at the
// meridian: stereographic projection, night sky deepening towards the zenith,
// Milky Way with the Great Rift, equatorial grid, ecliptic band, meridian
// altitude scale, and horizon azimuth scale.

cbuffer Uniforms : register(b0)
{
    float4 inkColor;   // grid lines
    float4 brassColor; // ecliptic, meridian and horizon scales
    float4 skyColor;   // the night sky
    float4 milkColor;  // the Milky Way
    float itemWidth;
    float itemHeight;
    float lst;         // local sidereal time, degrees
    float lat;         // site latitude, degrees
    float facing;      // azimuth at the middle of the view, degrees
    float night;       // 0 day .. 1 full night
    float boot;        // 0..1 switch-on: the lines are ruled in
    float lineScale;   // hairline width, > 1 when drawn scaled down
    float veil;        // how dark the night sky gets, 0..1
    float strength;    // how strongly the engraving shows, 0..1
    float opacity;
    float _pad0;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

static const float PI = 3.14159265;
static const float TAU = 6.28318531;
static const float D2R = 0.01745329;

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
}

float hash3(float3 p)
{
    p = frac(p * 0.3183099 + float3(0.71, 0.113, 0.419));
    p *= 17.0;
    return frac(p.x * p.y * p.z * (p.x + p.y + p.z));
}

float noise3(float3 x)
{
    float3 i = floor(x);
    float3 f = frac(x);
    f = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(lerp(hash3(i), hash3(i + float3(1, 0, 0)), f.x),
                     lerp(hash3(i + float3(0, 1, 0)), hash3(i + float3(1, 1, 0)), f.x), f.y),
                lerp(lerp(hash3(i + float3(0, 0, 1)), hash3(i + float3(1, 0, 1)), f.x),
                     lerp(hash3(i + float3(0, 1, 1)), hash3(i + float3(1, 1, 1)), f.x), f.y), f.z);
}

float fbm3(float3 p)
{
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 5; i++)
    {
        v += a * noise3(p);
        p = p * 2.07 + float3(3.1, 7.7, 1.3);
        a *= 0.5;
    }
    return v;
}

float rule(float v, float period, float fw, float w)
{
    float f = abs(frac(v / period + 0.5) - 0.5) * period;
    float d = f / max(fw, 1e-6);
    return 1.0 - smoothstep(0.5 * w, 0.5 * w + 1.0, d);
}

float angleWidth(float a)
{
    return min(fwidth(a), fwidth(glsl_mod(a + PI, TAU)));
}

void over(inout float3 col, inout float a, float3 src, float sa)
{
    float oa = sa + a * (1.0 - sa);
    col = oa > 1e-5 ? (src * sa + col * a * (1.0 - sa)) / oa : col;
    a = oa;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 px = input.texCoord * res;
    float lw = lineScale;

    // Inverse stereographic projection.
    float R2 = res.y;
    float2 q = float2(px.x - res.x * 0.5, res.y - px.y) / R2;
    float rho2 = dot(q, q);
    float cz = (1.0 - rho2) / (1.0 + rho2);
    float k = 2.0 / (1.0 + rho2);
    float a0 = facing * D2R;
    float3 c = float3(sin(a0), cos(a0), 0.0);
    float3 e1 = float3(sin(a0 + PI * 0.5), cos(a0 + PI * 0.5), 0.0);
    float3 s = normalize(cz * c + k * q.x * e1 + float3(0.0, 0.0, k * q.y));
    float alt = asin(clamp(s.z, -1.0, 1.0));
    float rawAz = (s.x == 0.0 && s.y == 0.0) ? 0.0 : atan2(s.x, s.y);
    float az = glsl_mod(rawAz, TAU);

    // Equatorial coordinates.
    float phi = lat * D2R;
    float3 pole = float3(0.0, cos(phi), sin(phi));
    float3 meq = float3(0.0, -sin(phi), cos(phi));
    float dec = asin(clamp(dot(s, pole), -1.0, 1.0));
    float meqDot = dot(s, meq);
    float ha = (-s.x == 0.0 && meqDot == 0.0) ? 0.0 : atan2(-s.x, meqDot);
    float ra = glsl_mod(lst * D2R - ha, TAU);
    float3 eq = float3(cos(dec) * cos(ra), cos(dec) * sin(ra), sin(dec));

    float draw = boot * strength;
    float3 col = float3(0.0, 0.0, 0.0);
    float alpha = 0.0;

    // Night sky.
    float up = clamp(1.0 - px.y / res.y, 0.0, 1.0);
    float dark = lerp(0.08, 0.5, up > 0.0 ? pow(up, 1.3) : 0.0) * lerp(0.4, 1.0, night) * veil * boot;
    col = skyColor.rgb;
    alpha = dark;

    // Milky Way.
    const float aG = 192.85948 * D2R;
    const float dG = 27.12825 * D2R;
    const float lN = 122.93192 * D2R;
    float sb = sin(dec) * sin(dG) + cos(dec) * cos(dG) * cos(ra - aG);
    float b = asin(clamp(sb, -1.0, 1.0));
    float glY = cos(dec) * sin(ra - aG);
    float glX = sin(dec) * cos(dG) - cos(dec) * sin(dG) * cos(ra - aG);
    float gl = lN - ((glY == 0.0 && glX == 0.0) ? 0.0 : atan2(glY, glX));
    gl = glsl_mod(gl + PI, TAU) - PI;
    float width = 0.13 + 0.07 * exp(-gl * gl / 0.5);
    float band = exp(-(b * b) / (width * width));
    float core = 0.45 + 0.55 * exp(-gl * gl / 0.7);
    float clumps = fbm3(eq * 7.0);
    float riftArg = (b - 0.02 - 0.03 * sin(gl * 3.0)) / 0.028;
    float rift = exp(-(riftArg * riftArg)) * smoothstep(1.7, 0.6, abs(gl - 0.55));
    float milk = band * core * (0.35 + 0.9 * clumps) * (1.0 - 0.7 * rift);
    float milkA = milk * 0.22 * lerp(0.3, 1.0, night) * draw * step(0.0, alt);
    over(col, alpha, milkColor.rgb, milkA);

    // Engraving.
    float above = smoothstep(-0.002, 0.004, alt);
    float fwDec = fwidth(dec);
    float fwRa = angleWidth(ra);
    float grid = max(rule(dec, 15.0 * D2R, fwDec, lw), rule(ra, 30.0 * D2R, fwRa, lw));
    float equator = rule(dec + 90.0 * D2R, 90.0 * D2R, fwDec, lw * 1.4) * step(abs(dec), 10.0 * D2R);
    float ink = max(grid * 0.11, equator * 0.2) * above * draw;

    // Ecliptic.
    const float eps = 23.4393 * D2R;
    float beta = asin(clamp(sin(dec) * cos(eps) - cos(dec) * sin(eps) * sin(ra), -1.0, 1.0));
    float lamY = sin(ra) * cos(eps) + tan(clamp(dec, -1.55, 1.55)) * sin(eps);
    float lamX = cos(ra);
    float lambda = glsl_mod((lamY == 0.0 && lamX == 0.0) ? 0.0 : atan2(lamY, lamX), TAU);
    float fwB = fwidth(beta);
    float fwL = angleWidth(lambda);
    float halfW = 0.5 * D2R;
    float edges = max(rule(beta - halfW, 1000.0, fwB, lw), rule(beta + halfW, 1000.0, fwB, lw));
    float inBand = 1.0 - smoothstep(halfW - fwB * 0.5, halfW + fwB * 0.5, abs(beta));
    float chequer = step(0.5, frac(lambda / (10.0 * D2R))) * inBand;
    float signs = rule(lambda, 30.0 * D2R, fwL, lw * 1.3) * (1.0 - smoothstep(2.2 * D2R, 2.2 * D2R + fwB, abs(beta)));
    float ecliptic = max(max(edges, signs), chequer * 0.55) * above * draw;

    // Meridian.
    float fromMid = abs(px.x - res.x * 0.5);
    float meridian = (1.0 - smoothstep(0.5 * lw, 0.5 * lw + 1.0, fromMid)) * 0.8;
    float fwAlt = fwidth(alt);
    float altTick = rule(alt, 10.0 * D2R, fwAlt, lw);
    float tickLen = (rule(alt, 30.0 * D2R, fwAlt, lw) > 0.5 ? 14.0 : 7.0) * lw;
    meridian = max(meridian, altTick * (1.0 - smoothstep(tickLen, tickLen + 1.0, fromMid)));
    meridian *= above * draw;

    // Horizon.
    float fromFloor = res.y - px.y;
    float fwAz = angleWidth(az);
    float len = rule(az, 45.0 * D2R, fwAz, lw) > 0.5 ? 18.0 : (rule(az, 15.0 * D2R, fwAz, lw) > 0.5 ? 11.0 : 6.0);
    float azTick = rule(az, 5.0 * D2R, fwAz, lw) * (1.0 - smoothstep(len * lw, len * lw + 1.0, fromFloor));
    float floorLine = 1.0 - smoothstep(0.5 * lw, 0.5 * lw + 1.0, fromFloor - 2.0 * lw);
    float horizon = max(azTick, floorLine * 0.7) * draw;

    over(col, alpha, inkColor.rgb, ink * inkColor.a);
    over(col, alpha, brassColor.rgb, max(max(ecliptic * 0.5, meridian * 0.45), horizon * 0.55) * brassColor.a);

    return float4(col * alpha, alpha) * opacity;
}
