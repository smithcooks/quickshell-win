// SPDX-License-Identifier: GPL-3.0-or-later
// Moonlit ink-wash backdrop for the "Sealed Cave Abode" lock theme.
//
// The wallpaper is softened and remapped from its luminance onto an ink
// palette (dark hollows stay ink, light areas become pale mist), then drifting
// fbm mist, rice-paper grain and slowly rising golden qi motes are layered on
// top. Everything that moves is a function of `time`, which only advances
// while the lock screen is awake.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 inkColor;   // opaque
    float4 mistColor;  // opaque
    float4 goldColor;  // opaque
    float itemWidth;
    float itemHeight;
    float time;
    float motes;       // 0..1 qi mote intensity
    float opacity;
    float _pad0;
    float _pad1;
    float _pad2;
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

    // Soft 9-tap sample of the wallpaper.
    float2 px = 5.0 / res;
    float3 w = float3(0.0, 0.0, 0.0);
    for (int x = -1; x <= 1; x++)
    {
        for (int y = -1; y <= 1; y++)
        {
            w += wallTex.Sample(linearSampler, uv + float2((float)x, (float)y) * px).rgb;
        }
    }
    w /= 9.0;
    float l = dot(w, float3(0.299, 0.587, 0.114));

    // Ink remap: hollows stay ink, highlights turn to moonlit mist.
    float tone = pow(max(smoothstep(0.04, 0.95, l), 0.0), 1.25);
    float3 col = lerp(inkColor.rgb, mistColor.rgb, tone * 0.6);

    // Drifting mist banks, thicker towards the valleys at the bottom.
    float t = time;
    float m = fbm(uv * float2(2.4, 5.2) + float2(t * 0.018, t * 0.004));
    float m2 = fbm(uv * float2(4.8, 9.0) - float2(t * 0.011, 0.0));
    float bank = smoothstep(0.45, 0.85, m * 0.7 + m2 * 0.3);
    float depth = 0.1 + 0.5 * smoothstep(0.3, 1.0, uv.y);
    col = lerp(col, mistColor.rgb * 1.05, bank * depth);

    // Rice-paper grain.
    col += (hash(floor(uv * res)) - 0.5) * 0.028;

    // Golden qi motes rising in two parallax layers.
    float aspect = res.x / res.y;
    for (int k = 0; k < 2; k++)
    {
        float fk = (float)k;
        float2 grid = float2(14.0, 8.0) * (1.0 + fk * 0.7);
        float2 p = float2(uv.x * aspect, uv.y) * grid.y + float2(0.0, t * (0.35 + fk * 0.25));
        float2 cell = floor(p);
        float h = hash(cell + fk * 31.0);
        if (h > 0.62)
        {
            float2 f = frac(p) - 0.5 - (float2(hash(cell + 7.0), hash(cell + 13.0)) - 0.5) * 0.6;
            f.x += 0.12 * sin(t * 0.8 + h * 20.0);
            float d = length(f);
            float twinkle = 0.55 + 0.45 * sin(t * 2.2 + h * 40.0);
            float glow = smoothstep(0.09 - fk * 0.03, 0.0, d) * twinkle;
            col += goldColor.rgb * glow * motes * (0.55 - fk * 0.2);
        }
    }

    // Vignette.
    float2 c = uv - 0.5;
    c.x *= aspect;
    col *= lerp(1.0, 0.45, smoothstep(0.35, 1.15, length(c)));

    return float4(col, 1.0) * opacity;
}
