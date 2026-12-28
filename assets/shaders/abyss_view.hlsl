// SPDX-License-Identifier: GPL-3.0-or-later
// The view from the bathysphere's porthole: the wallpaper drowned in deep
// water, swimming a little, light fingering down from far above, marine snow,
// up to sixteen bioluminescent creatures, sonar ping, ballast rise, and leak.

cbuffer Uniforms : register(b0)
{
    float4 wallRect;   // the wallpaper behind the porthole: uv offset, size
    float4 glowColor;
    float4 lumeColor;
    float4 waterColor;
    float time;
    float lit;         // creatures awake, 0..16
    float ping;        // 0..1 the last ping spreading
    float rise;        // 0..1 blowing the ballast
    float leak;        // 0..1 a leak at the rim
    float shade;       // 0 shallows .. 1 the trenches
    float opacity;
    float _pad0;
};

Texture2D wall : register(t0);
SamplerState linearSampler : register(s0);

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
}

float hash(float2 p)
{
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float2 hash2(float2 p)
{
    return frac(sin(float2(dot(p, float2(127.1, 311.7)), dot(p, float2(269.5, 183.3)))) * 43758.5453);
}

float noise(float2 p)
{
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(hash(i), hash(i + float2(1.0, 0.0)), u.x),
                lerp(hash(i + float2(0.0, 1.0)), hash(i + float2(1.0, 1.0)), u.x), u.y);
}

float bubbles(float2 g, float sparse)
{
    float2 cell = floor(g);
    float2 o = hash2(cell + 5.0) * 0.5 - 0.25;
    float rr = 0.08 + 0.16 * hash(cell + 3.0);
    float d = abs(length(frac(g) - 0.5 - o) - rr);
    return step(sparse, hash(cell)) * smoothstep(0.05, 0.0, d);
}

float snow(float2 q, float scale, float speed, float seed)
{
    float2 g = (q + float2(sin(time * 0.1 + seed) * 0.05, -time * speed)) * scale;
    float2 cell = floor(g);
    float on = step(0.86, hash(cell + seed));
    return on * smoothstep(0.16, 0.0, length(frac(g) - hash2(cell + seed * 3.0) * 0.8 - 0.1));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 uv = input.texCoord;
    float2 duvdx = ddx(uv);
    float2 duvdy = ddy(uv);
    float2 q = (uv - 0.5) * 2.0;        // the glass is |q| < 1
    float r = length(q);
    float t = time;
    float glass = smoothstep(1.0, 0.985, r);
    if (glass <= 0.0)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    // The wallpaper out there, swimming.
    float2 swim = float2(sin(q.y * 5.0 + t * 0.8), cos(q.x * 4.0 + t * 0.6)) * 0.004;
    float2 wuv = wallRect.xy + clamp(uv + swim, 0.0, 1.0) * wallRect.zw;
    float3 w = wall.SampleGrad(linearSampler, wuv, duvdx * wallRect.zw, duvdy * wallRect.zw).rgb;
    float path = lerp(0.9, 3.0, shade) + q.y * 0.35;
    float3 through = exp(-float3(0.6, 0.17, 0.09) * path * 1.3);
    float3 col = w * through * lerp(0.75, 0.3, shade) + waterColor.rgb * (1.0 - exp(-0.9 * path)) * lerp(0.85, 0.35, shade);

    // Light fingering down from far above, swaying.
    float2 src = float2(-0.3, -2.2);
    float2 dSrc = q - src;
    float ang = (dSrc.x == 0.0 && dSrc.y == 0.0) ? 0.0 : atan2(dSrc.x, dSrc.y);
    float rn1 = noise(float2(ang * 11.0 + t * 0.05, 0.3));
    float rn2 = noise(float2(ang * 23.0 - t * 0.04, 4.1));
    float rays = (rn1 * rn1 * rn1) + (rn2 * rn2 * rn2 * rn2) * 0.6;
    col += float3(0.75, 0.95, 0.95) * rays * smoothstep(1.0, -0.8, q.y) * lerp(0.16, 0.04, shade);

    // Marine snow at three depths.
    float fl = snow(q, 11.0, 0.012, 1.0) * 0.5 + snow(q, 19.0, 0.02, 7.0) * 0.35 + snow(q, 32.0, 0.03, 13.0) * 0.25;
    col += lerp(float3(0.8, 0.8, 0.8), lumeColor.rgb, 0.4) * fl * lerp(0.5, 0.25, shade);

    // The lights of the deep.
    for (int i = 0; i < 16; i++)
    {
        float fi = (float)i;
        float l = clamp(lit - fi, 0.0, 1.0);
        if (l <= 0.0)
            continue;
        float2 h = hash2(float2(fi, 7.3));
        float a = h.x * 6.2831853;
        float rad = 0.2 + 0.62 * sqrt(h.y);
        float2 pos = float2(cos(a), sin(a)) * rad + float2(sin(t * 0.21 + fi), cos(t * 0.17 + fi * 1.3)) * 0.025;
        float pulse = 0.72 + 0.28 * sin(t * (1.1 + h.y * 1.4) + fi * 2.1);
        float3 tint = glsl_mod(fi, 3.0) < 1.5 ? glowColor.rgb : lumeColor.rgb;
        float dd = length(q - pos);
        float glow = exp(-dd * 42.0) * 1.5 + exp(-dd * 9.0) * 0.4;
        float2 dir = normalize(float2(cos(a + 1.9), sin(a + 1.9)));
        for (int j = 1; j < 4; j++)
        {
            float2 tp = pos + dir * 0.035 * (float)j + float2(0.0, sin(t * 0.8 + fi + (float)j) * 0.006);
            glow += exp(-length(q - tp) * 90.0) * 0.7;
        }
        col += tint * glow * l * pulse;
    }

    // The ping, spreading.
    float pr = ping * 1.35;
    float ringMask = exp(-abs(r - pr) * 38.0) * (1.0 - ping) * step(0.001, ping);
    col += lumeColor.rgb * ringMask * 0.55;

    // Blowing the ballast: light pours down and bubbles rush up.
    float bub = bubbles(float2(q.x * 9.0, q.y * 9.0 + t * 4.0), 0.7);
    col += float3(0.85, 1.0, 1.0) * bub * rise * 0.6;
    col += float3(0.7, 0.95, 0.95) * rise * smoothstep(0.9, -1.2, q.y) * 0.45;

    // A leak: bubbles streaming up from the upper right of the rim.
    float lb = bubbles(float2((q.x - 0.62 + sin(q.y * 7.0 + t * 3.0) * 0.02) * 22.0, q.y * 14.0 + t * 6.0), 0.55);
    col += float3(0.85, 1.0, 1.0) * lb * leak * smoothstep(0.35, 0.0, abs(q.x - 0.62)) * 0.8;

    // The glass: a sheen at the top left, darker towards the rim.
    col += float3(1.0, 1.0, 1.0) * smoothstep(0.55, 0.0, length(q - float2(-0.42, -0.5))) * 0.035;
    col += float3(1.0, 1.0, 1.0) * smoothstep(0.02, 0.0, abs(r - 0.9)) * smoothstep(0.2, -0.8, q.x + q.y) * 0.05;
    col *= 1.0 - smoothstep(0.7, 1.0, r) * 0.4;

    return float4(col * glass, glass) * opacity;
}
