// SPDX-License-Identifier: GPL-3.0-or-later
// Wasteland over the wallpaper: a sky thick with dust, grit and specks, rust
// and grime creeping in from the edges, and hazard tape across the bottom-left
// corner. Premultiplied and translucent; static apart from `storm` (0..1).

cbuffer Uniforms : register(b0)
{
    float4 dustColor;   // opaque
    float4 rustColor;   // opaque
    float4 hazardColor; // opaque
    float4 grimeColor;  // opaque
    float itemWidth;
    float itemHeight;
    float storm;        // 0..1
    float lineScale;    // >1 enlarges specks in small previews
    float opacity;
    float3 _pad0;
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
    for (int i = 0; i < 5; i++)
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

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 uv = input.texCoord;
    float2 px = uv * res;
    float aspect = res.x / res.y;
    float4 col = float4(0.0, 0.0, 0.0, 0.0);

    // The storm front: everything below arrives from the left.
    float front = smoothstep(storm * 1.5 - 0.3, storm * 1.5 - 0.5, uv.x + (fbm(uv * 3.0) - 0.5) * 0.3);

    // Dust in the air.
    float2 q = uv * float2(aspect, 1.0);
    float cloud = fbm(q * 2.2 + float2(fbm(q * 1.3) * 1.4, 0.0));
    float ground = smoothstep(0.35, 1.0, uv.y);
    float sky = smoothstep(0.45, 0.0, uv.y) * 0.5;
    float haze = (0.09 + 0.12 * cloud + 0.15 * ground + 0.07 * sky) * front;
    col = over(col, dustColor.rgb, haze);
    float streak = smoothstep(0.55, 0.9, noise(float2(px.x / 260.0, px.y / 14.0))) * ground;
    col = over(col, lerp(dustColor.rgb, float3(1.0, 1.0, 1.0), 0.15), streak * 0.08 * front);

    // Grit.
    float s = lineScale;
    float2 cell = floor(px / (5.0 * s));
    float g = hash(cell);
    float speck = step(0.992, g) * smoothstep(0.5, 0.15, length(frac(px / (5.0 * s)) - 0.5));
    col = over(col, g > 0.996 ? float3(0.95, 0.88, 0.72) : grimeColor.rgb, speck * 0.55 * front);

    // Rust and grime creeping in from the edges.
    float2 e = min(uv, 1.0 - uv) * float2(aspect, 1.0);
    float edge = min(e.x, e.y);
    float rustN = fbm(q * 7.0 + 3.1);
    float rustMask = smoothstep(0.1, 0.0, edge + (rustN - 0.5) * 0.12) * smoothstep(0.35, 0.65, rustN) * lerp(0.35, 1.0, smoothstep(0.02, 0.12, uv.y));
    col = over(col, rustColor.rgb * (0.7 + 0.5 * noise(px / 3.0)), rustMask * 0.5 * front);
    float2 c = uv - 0.5;
    c.x *= aspect;
    col = over(col, grimeColor.rgb, smoothstep(0.5, 1.15, length(c) + (fbm(q * 3.0) - 0.5) * 0.25) * 0.5 * front);

    // Hazard tape across the bottom-left corner.
    float2 dir = normalize(float2(1.0, 1.0));
    float2 nrm = float2(-dir.y, dir.x);
    float2 o = float2(0.0, res.y - 250.0);
    float2 d = px - o;
    float along = dot(d, dir);
    float across = dot(d, nrm);
    float halfW = 21.0;
    float torn = (noise(float2(across * 0.25, 3.0)) - 0.5) * 16.0;
    float band = smoothstep(halfW + 0.8, halfW - 0.8, abs(across + (noise(float2(along * 0.05, 1.0)) - 0.5) * 2.0))
               * smoothstep(-20.0 + torn, -12.0 + torn, along) * smoothstep(420.0 + torn, 410.0 + torn, along);
    float stripe = step(0.5, frac((along + across) / 36.0));
    float3 tape = lerp(hazardColor.rgb, float3(0.07, 0.065, 0.06), stripe);
    float wear = smoothstep(0.62, 0.72, fbm(px / 18.0 + 5.0));
    tape = lerp(tape, dustColor.rgb, 0.18 + 0.2 * noise(px / 9.0));
    col = over(col, tape, band * (1.0 - wear * 0.8) * 0.9 * front);
    float shadow = smoothstep(halfW + 7.0, halfW, abs(across - 3.0)) * (1.0 - band)
                 * smoothstep(-12.0, 0.0, along) * smoothstep(420.0, 405.0, along);
    col = over(col, float3(0.0, 0.0, 0.0), shadow * 0.25 * front);

    return col * opacity;
}
