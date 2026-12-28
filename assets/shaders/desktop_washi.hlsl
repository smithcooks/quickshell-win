// SPDX-License-Identifier: GPL-3.0-or-later
// Wabi-sabi over the wallpaper: a veil of washi paper with its long fibres,
// edges aged to a warm brown along an uneven line, and two cracks mended with
// gold (kintsugi) running in from the rim. Premultiplied and translucent; static.

cbuffer Uniforms : register(b0)
{
    float4 paperColor; // opaque
    float4 ageColor;   // opaque
    float4 goldColor;  // opaque
    float4 goldHi;     // opaque
    float itemWidth;
    float itemHeight;
    float paper;       // 0..1 paper veil
    float age;         // 0..1 browned edges
    float seam;        // 0..1 kintsugi
    float lineScale;   // >1 thickens hairlines in small previews
    float opacity;
    float _pad0;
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

float fbm(float2 p)
{
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 4; i++)
    {
        v += a * noise(p);
        p = p * 2.03 + float2(17.3, 9.1);
        a *= 0.5;
    }
    return v;
}

float4 over(float4 dst, float3 rgb, float a)
{
    return float4(rgb * a + dst.rgb * (1.0 - a), a + dst.a * (1.0 - a));
}

// Long paper fibres: thin, wandering lines of noise stretched along `dir`.
float fibres(float2 px, float2 dir, float seed)
{
    float2 n = float2(-dir.y, dir.x);
    float2 q = float2(dot(px, dir), dot(px, n));
    float v = noise(float2(q.x * 0.004, q.y * 0.06) + seed);
    return smoothstep(0.035, 0.0, abs(v - 0.5)) * noise(q * float2(0.01, 0.02) + seed * 3.0);
}

float crackOff(float along, float seed)
{
    return ((noise(float2(along * 0.018, seed)) - 0.5) * 34.0
          + (noise(float2(along * 0.11, seed + 5.0)) - 0.5) * 7.0) * smoothstep(0.0, 40.0, along);
}

float2 crackPoint(float2 origin, float2 dir, float along, float seed)
{
    return origin + dir * along + float2(-dir.y, dir.x) * crackOff(along, seed);
}

float2 crack(float2 px, float2 origin, float2 dir, float len, float seed)
{
    float2 n = float2(-dir.y, dir.x);
    float2 d = px - origin;
    float along = dot(d, dir);
    if (along < -4.0 || along > len + 4.0)
        return float2(0.0, 0.0);
    float t = clamp(along / len, 0.0, 1.0);
    float w = lerp(2.1, 0.5, t) * lineScale;
    float dist = abs(dot(d, n) - crackOff(along, seed));
    float ends = smoothstep(-4.0, 0.0, along) * (1.0 - smoothstep(len - 20.0, len + 4.0, along));
    return float2(smoothstep(w + 0.8, w * 0.4, dist), smoothstep(w * 0.6, 0.0, dist)) * ends;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 uv = input.texCoord;
    float2 px = uv * res;
    float aspect = res.x / res.y;

    // The paper: a warm veil, uneven like handmade sheets, with fibres.
    float cloud = fbm(uv * float2(aspect, 1.0) * 5.0);
    float4 col = float4(0.0, 0.0, 0.0, 0.0);
    col = over(col, paperColor.rgb, paper * (0.05 + 0.06 * cloud));
    float f = fibres(px, normalize(float2(1.0, 0.35)), 1.7)
            + fibres(px, normalize(float2(0.4, 1.0)), 8.3) * 0.7
            + fibres(px, normalize(float2(1.0, -0.6)), 4.1) * 0.8;
    col = over(col, lerp(paperColor.rgb, float3(1.0, 1.0, 1.0), 0.4), clamp(f, 0.0, 1.0) * 0.055 * paper);

    // Aged edges along an uneven line.
    float2 c = uv - 0.5;
    c.x *= aspect;
    float edge = smoothstep(0.55, 1.2, length(c) + (fbm(uv * 4.0 + 2.0) - 0.5) * 0.3);
    col = over(col, ageColor.rgb, edge * 0.42 * age);

    // Kintsugi.
    if (seam > 0.0)
    {
        float2 aFrom = float2(res.x * 0.43, res.y);
        float2 aDir = normalize(float2(0.35, -1.0));
        float aLen = res.y * 0.2;
        float2 a = crack(px, aFrom, aDir, aLen, 3.0);
        float2 b = crack(px, crackPoint(aFrom, aDir, aLen * 0.4, 3.0), normalize(float2(-0.8, -0.6)), res.y * 0.08, 9.0);
        float2 d = crack(px, float2(res.x * 0.64, 0.0), normalize(float2(-0.25, 1.0)), res.y * 0.11, 14.0);
        float2 k = max(max(a, b), d);
        float3 gold = lerp(goldColor.rgb, goldHi.rgb, k.y);
        col = over(col, gold, k.x * seam);
    }

    return col * opacity;
}
