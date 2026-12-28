// SPDX-License-Identifier: GPL-3.0-or-later
// The Sekiro lock's world (modules/lock/themes/sekiro): the desktop as
// Ashina by night. `night` grades it towards moonlight (colour drained to
// blue-grey, the reds left smouldering), raises a great moon in the sky
// with its halo, and lays a mist along the ground. `death` takes the
// colour out of everything and darkens it towards ink with blood in the
// shadows, the way the world goes when the shinobi falls; `hurt` is the
// red at the edges of a blow taken; `flash` the white of a deathblow.
// At night 0 (and the rest 0) it is the desktop exactly.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 moonColor;
    float4 bloodColor;
    float2 moonPos;    // px
    float itemWidth;
    float itemHeight;
    float moonR;       // px
    float night;
    float death;
    float hurt;
    float flash;
    float opacity;
    float _pad0;
    float _pad1;
};

Texture2D sourceTex : register(t0);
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
    float aspect = res.x / res.y;
    float4 src = sourceTex.Sample(linearSampler, uv);
    float3 c = src.rgb;
    float n = clamp(night, 0.0, 1.0);

    // Moonlight
    float lum = dot(c, float3(0.2126, 0.7152, 0.0722));
    float hue = 0.0;
    {
        float mx = max(c.r, max(c.g, c.b));
        float mn = min(c.r, min(c.g, c.b));
        // How red it is: the reds smoulder on through the night.
        hue = smoothstep(0.08, 0.3, mx - mn) * smoothstep(0.0, 0.12, c.r - max(c.g, c.b));
    }
    float3 moonlit = float3(lum, lum, lum) * float3(0.5, 0.58, 0.76) + float3(0.012, 0.016, 0.03);
    moonlit = lerp(moonlit, c * float3(0.62, 0.22, 0.22), hue * 0.55);
    float3 g = lerp(c, moonlit, n);

    // The sky lit round the moon, the moon itself, and a mist on the ground.
    float2 dm = px - moonPos;
    float r = length(dm);
    float safeMoonR = max(moonR, 1.0);
    float halo = exp(-max(0.0, r - moonR) / (safeMoonR * 1.6)) * 0.42
               + exp(-max(0.0, r - moonR) / (safeMoonR * 0.35)) * 0.35;
    g += moonColor.rgb * halo * n * 0.5;
    float disc = smoothstep(moonR + 1.5, moonR - 1.5, r);
    float2 mq = dm / safeMoonR;
    float maria = fbm(mq * 2.2 + 4.0) * 0.8 + fbm(mq * 6.0) * 0.2;
    float3 moon = moonColor.rgb * (1.02 - smoothstep(0.45, 0.75, maria) * 0.2 - smoothstep(0.6, 1.0, length(mq)) * 0.12);
    g = lerp(g, moon, disc * n);
    float2 q = float2(uv.x * aspect, uv.y) * 2.4;
    float wisp = fbm(q + float2(fbm(q * 0.6 + 2.0) * 1.3, 0.0));
    float low = smoothstep(0.55, 1.0, uv.y + (wisp - 0.5) * 0.2);
    g = lerp(g, moonColor.rgb * 0.42, low * smoothstep(0.3, 0.75, wisp) * 0.4 * n);
    float vig = smoothstep(0.4, 0.95, length((uv - 0.5) * float2(aspect * 0.75, 1.0)));
    g *= 1.0 - vig * 0.45 * n;

    // Death: the colour goes, ink and blood are left
    float dd = clamp(death, 0.0, 1.0);
    float l2 = dot(g, float3(0.2126, 0.7152, 0.0722));
    float3 dead = lerp(float3(0.02, 0.012, 0.014), bloodColor.rgb * 0.45, smoothstep(0.05, 0.6, l2));
    float l2Bright = l2 * 0.75;
    dead = lerp(dead, float3(l2Bright, l2Bright, l2Bright), smoothstep(0.5, 1.0, l2) * 0.6);
    g = lerp(g, dead, dd * 0.92);

    // A blow taken: red at the edges
    float edge = smoothstep(0.25, 0.85, length((uv - 0.5) * float2(aspect * 0.7, 1.0)));
    g = lerp(g, bloodColor.rgb * 0.5, edge * clamp(hurt, 0.0, 1.0) * 0.75);

    // The deathblow's flash
    g = lerp(g, float3(1.0, 0.97, 0.93), clamp(flash, 0.0, 1.0));

    return float4(g, 1.0) * opacity;
}
