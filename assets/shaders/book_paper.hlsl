// SPDX-License-Identifier: GPL-3.0-or-later
// A page of the customizer's book (modules/customizer): the paper, its
// grain and fibres, a shadow running into the gutter where the page bends
// down into the binding, the outer edges aged a little, and a few foxing
// spots on old stock. Some themes print a faint pattern on the page too:
// a dot grid (1), scanlines (2), stars (3), rain (4) or sonar rings (5).
// Static: it draws once for each size or colour.

cbuffer Uniforms : register(b0)
{
    float4 paper;
    float4 shade;      // the gutter's and aged edges' tone
    float4 ink;        // the pattern's colour
    float itemWidth;
    float itemHeight;
    float spineSide;   // 0: binding on the right (left page), 1: on the left
    float grain;       // fine grain, 0..1
    float fibres;      // long fibres, 0..1
    float age;         // darkened edges and foxing, 0..1
    float gutter;      // the gutter's shadow, 0..1
    float seed;
    float pattern;     // 0 none .. 5, see above
    float opacity;
    float2 _pad0;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
}

float2 glsl_mod2(float2 x, float y)
{
    return x - y * floor(x / y);
}

float hash(float2 p)
{
    return frac(sin(dot(p, float2(127.1, 311.7)) + seed * 17.13) * 43758.5453);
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
        p = p * 2.03 + float2(13.1, 7.7);
        a *= 0.5;
    }
    return v;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 px = input.texCoord * res;
    float3 c = paper.rgb;
    float lum = dot(c, float3(0.2126, 0.7152, 0.0722));
    // Light paper darkens towards its shade; dark paper lifts a touch less.
    float tex = 0.0;

    // Fine grain, pixel-sized, and a cloudier formation under it.
    tex += (hash(floor(px)) - 0.5) * 0.035 * grain;
    tex += (fbm(px / 38.0) - 0.5) * 0.06 * grain;

    // Fibres: short streaks laid along the sheet.
    float f = noise(float2(px.x / 26.0, px.y / 1.6));
    tex -= smoothstep(0.78, 0.95, f) * 0.05 * fibres;
    float f2 = noise(float2(px.x / 9.0 + 40.0, px.y / 0.9));
    tex += smoothstep(0.86, 0.98, f2) * 0.03 * fibres;

    c += tex * (lum > 0.45 ? 1.0 : 0.7);

    // The gutter: where the page curves down into the binding.
    float d = spineSide > 0.5 ? px.x : res.x - px.x;
    float g = exp(-d / 22.0) * 0.55 + exp(-d / 110.0) * 0.18;
    // And a soft lift of light just before it, where the page rises.
    float riseArg = (d - 70.0) / 60.0;
    float rise = exp(-(riseArg * riseArg)) * 0.04;
    c = lerp(c, shade.rgb, clamp(g * gutter, 0.0, 1.0));
    c += rise * gutter * (lum > 0.45 ? 0.6 : 0.3);

    // Aged outer edges, and foxing on old stock.
    float outer = spineSide > 0.5 ? res.x - px.x : px.x;
    float edge = min(outer, min(px.y, res.y - px.y));
    float a = exp(-edge / 14.0) * 0.45 + exp(-edge / 90.0) * 0.12;
    float blot = fbm(px / 140.0 + 3.0);
    a += smoothstep(0.62, 0.8, blot) * 0.18 * smoothstep(260.0, 0.0, edge);
    c = lerp(c, shade.rgb, clamp(a * age, 0.0, 1.0));

    // The theme's pattern, faint, kept off the margins' edge.
    int pat = (int)(pattern + 0.5);
    float pa = 0.0;
    if (pat == 1)
    {
        float2 q = glsl_mod2(px, 22.0) - 11.0;
        pa = smoothstep(1.6, 0.6, length(q)) * 0.22;
    }
    else if (pat == 2)
    {
        pa = step(2.0, glsl_mod(px.y, 4.0)) * 0.06;
    }
    else if (pat == 3)
    {
        float2 cell = floor(px / 36.0);
        float2 q = frac(px / 36.0) - 0.5;
        float h = hash(cell + 7.0);
        float2 o = float2(hash(cell + 1.3), hash(cell + 2.9)) - 0.5;
        float r = length(q - o * 0.7);
        pa = step(0.82, h) * smoothstep(0.05, 0.0, r) * (0.4 + 0.6 * hash(cell + 5.1));
    }
    else if (pat == 4)
    {
        float lane = floor((px.x + px.y * 0.18) / 7.0);
        float h = hash(float2(lane, 3.0));
        float run = frac(px.y / (180.0 + 220.0 * h) + h * 9.0);
        pa = step(0.93, h) * smoothstep(0.0, 0.3, run) * smoothstep(0.55, 0.3, run) * 0.16;
    }
    else if (pat == 5)
    {
        float2 o = float2(spineSide > 0.5 ? res.x : 0.0, res.y);
        float r = length(px - o);
        pa = smoothstep(1.2, 0.0, abs(glsl_mod(r, 64.0) - 32.0) - 31.0) * 0.12 * smoothstep(res.y * 1.1, res.y * 0.2, r);
    }
    c = lerp(c, ink.rgb, pa);

    return float4(c, 1.0) * opacity;
}
