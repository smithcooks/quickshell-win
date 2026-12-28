// SPDX-License-Identifier: GPL-3.0-or-later
// The blast shutter of the "Blast Door" lock (Wasteland): corrugated steel,
// ribs lit from above, rust running down from the grooves and blooming in
// patches, grime gathered at the foot, and your wallpaper spray-painted
// across it as a mural in a few flat tones, flaking off where the paint has
// given up. A heavy bottom rail carries worn hazard stripes. Opaque, static:
// it moves as an item.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 steelColor;  // opaque
    float4 rustColor;   // opaque
    float4 hazardColor; // opaque
    float4 grimeColor;  // opaque
    float4 paintColor;  // opaque, the theme's weathered paint
    float itemWidth;
    float itemHeight;
    float uiScale;      // layout scale
    float mural;        // 0..1 how much of the painting is left
    float rail;         // bottom rail height, px
    float opacity;
    float _pad0;
    float _pad1;
};

Texture2D wallTex : register(t0);
SamplerState linearSampler : register(s0);

struct PSInput
{
    float4 pos : SV_POSITION;
    float2 uv : TEXCOORD0;
};

float hash(float2 p)
{
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float vnoise(float2 p)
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
        v += a * vnoise(p);
        p = p * 2.03 + float2(17.3, 9.1);
        a *= 0.5;
    }
    return v;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(max(itemWidth, 1.0), max(itemHeight, 1.0));
    float2 uv = input.uv;
    float2 px = uv * res;
    float s = uiScale;
    float railTop = res.y - rail;

    // Corrugation: ribs lit on their upper faces
    float pitch = max(34.0 * s, 1e-4);
    float ph = frac(px.y / pitch);
    float shade = 0.72 + 0.36 * cos(ph * 6.2831853 - 0.6);
    float3 steel = steelColor.rgb * (0.82 + 0.22 * vnoise(float2(px.x / 70.0, px.y / 2.0)));
    steel *= 0.9 + 0.2 * fbm(px / 90.0);

    // The mural: the wallpaper in flat spray-paint tones
    float2 wob = float2(vnoise(px / 40.0), vnoise(px / 40.0 + 7.0)) - 0.5;
    float3 w = wallTex.Sample(linearSampler, clamp(uv + wob * 0.004, 0.0, 1.0)).rgb;
    float l = dot(w, float3(0.299, 0.587, 0.114));
    float level = floor(clamp(l, 0.0, 0.999) * 4.0);
    float3 bone = float3(0.9, 0.85, 0.74);
    float3 dark = grimeColor.rgb * 1.4;
    float3 tone = (level < 1.0) ? dark : ((level < 2.0) ? paintColor.rgb * 0.7 : ((level < 3.0) ? lerp(paintColor.rgb, bone, 0.35) : bone));
    // A trace of the picture's own colour, sun-bleached.
    tone = lerp(tone, lerp(float3(l, l, l), w, 0.8) * 0.9 + 0.08, 0.3);
    // Flaking: paint gone in patches, more of it towards the foot.
    float flake = fbm(px / 16.0 + 3.0) + (uv.y - 0.5) * 0.18;
    float painted = smoothstep(0.29, 0.35, flake) * mural;
    // Soft overspray at the mural's edges.
    float2 e = min(uv, 1.0 - uv) * float2(res.x / res.y, 1.0);
    painted *= smoothstep(0.0, 0.05, min(e.x, e.y) + (vnoise(px / 30.0) - 0.5) * 0.04);
    float3 col = lerp(steel, tone, painted * 0.88) * shade;

    // Rust: streaks from the grooves, and patches
    float streak = smoothstep(0.55, 0.85, fbm(float2(px.x / 22.0, px.y / 380.0) + 11.0)) * (0.5 + 0.5 * smoothstep(0.7, 0.95, ph));
    float blotch = smoothstep(0.58, 0.72, fbm(px / 70.0 + 5.0));
    float rust = clamp(streak * 0.55 + blotch * 0.7 + smoothstep(0.55, 1.0, uv.y) * 0.25 * fbm(px / 25.0), 0.0, 1.0);
    float3 rustC = rustColor.rgb * (0.6 + 0.7 * vnoise(px / 3.0)) * shade;
    col = lerp(col, rustC, rust * (1.0 - painted * 0.6) * 0.85);

    // Grime at the foot and along the ribs.
    col = lerp(col, grimeColor.rgb, smoothstep(0.6, 1.0, uv.y) * 0.35 + smoothstep(0.85, 1.0, ph) * 0.15);

    // A shadow under the housing at the top.
    col *= 0.55 + 0.45 * smoothstep(0.0, 40.0 * s, px.y);

    // The bottom rail, hazard-striped
    if (px.y > railTop)
    {
        float ry = (px.y - railTop) / max(rail, 1e-4);
        float3 metal = steelColor.rgb * (1.15 - ry * 0.4) * (0.85 + 0.2 * vnoise(float2(px.x / 60.0, px.y / 2.0)));
        float stripe = step(0.5, frac((px.x + px.y) / max(46.0 * s, 1e-4)));
        float3 hz = lerp(hazardColor.rgb, float3(0.06, 0.055, 0.05), stripe);
        float band = step(0.18, ry) * step(ry, 0.82);
        float wear = smoothstep(0.55, 0.68, fbm(px / 12.0 + 9.0));
        col = lerp(metal, hz * (0.85 + 0.2 * vnoise(px / 4.0)), band * (1.0 - wear * 0.85));
        col = lerp(col, rustC, smoothstep(0.62, 0.8, fbm(px / 30.0)) * 0.6);
        // Lit top edge and a shadow line above the rail.
        col *= 1.0 + smoothstep(3.0 * s, 0.0, px.y - railTop) * 0.5;
    }
    col *= 1.0 - smoothstep(8.0 * s, 0.0, railTop - px.y) * step(px.y, railTop) * 0.5;

    return float4(col, 1.0) * opacity;
}
