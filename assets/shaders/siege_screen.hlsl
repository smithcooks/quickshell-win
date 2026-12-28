// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Siege desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time (the stitches are a fixed pattern).

cbuffer Uniforms : register(b0)
{
    float4 accent;     // tincture
    float4 accent2;    // steel
    float strength;
    float strong_flag;
    float scanlines;
    float _pad0;
};

Texture2D tex : register(t0);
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

float grain(float2 p)
{
    return frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715))));
}

float3 hsv(float3 c)
{
    float4 K = float4(0.0, -1.0 / 3.0, 2.0 / 3.0, -1.0);
    float4 p = lerp(float4(c.bg, K.wz), float4(c.gb, K.xy), step(c.b, c.g));
    float4 q = lerp(float4(p.xyw, c.r), float4(c.r, p.yzx), step(p.x, c.r));
    float d = q.x - min(q.w, q.y);
    return float3(abs(q.z + (q.w - q.y) / (6.0 * d + 1e-10)), d / (q.x + 1e-10), q.x);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float4 c = tex.Sample(linearSampler, input.texCoord);
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));
    float3 tincture = accent.rgb;
    float3 steel = accent2.rgb;

    // Smoke over the field: colour dulls towards steel and ash, except
    // what's near the tincture's hue, which keeps its colour like a banner
    // through the smoke. Firelight in the highlights, the shadows smoky.
    float3 h = hsv(c.rgb);
    float th = hsv(tincture).x;
    float dh = abs(h.x - th);
    dh = min(dh, 1.0 - dh);
    float keep = (1.0 - smoothstep(0.05, 0.13, dh)) * smoothstep(0.12, 0.35, h.y);
    float3 ash = float3(lum, lum, lum) * lerp(float3(1.0, 1.0, 1.0), steel / max(max(steel.r, max(steel.g, steel.b)), 0.2), 0.35);
    c.rgb = lerp(c.rgb, ash, 0.24 * strength * (1.0 - keep));
    float high = smoothstep(0.55, 1.0, lum);
    c.rgb = lerp(c.rgb, c.rgb * float3(1.07, 0.97, 0.84), high * 0.2 * strength);
    float shade = 1.0 - smoothstep(0.0, 0.4, lum);
    c.rgb = lerp(c.rgb, c.rgb * float3(0.9, 0.89, 0.93), shade * 0.3 * strength);

    // Strong: the Bayeux Tapestry. The picture worked in wool on linen:
    // colour pulled most of the way to the embroiderers' few dyes (weighted
    // by nearness, so neighbouring colours never part along a hard edge),
    // the pale ground left as bare linen, edges outlined in stem stitch and
    // the laid-and-couched wool running across everything else.
    static const float3 pal[8] = {
        float3(0.86, 0.8, 0.65), float3(0.64, 0.27, 0.19), float3(0.8, 0.62, 0.3), float3(0.28, 0.44, 0.39),
        float3(0.52, 0.58, 0.41), float3(0.23, 0.29, 0.45), float3(0.17, 0.15, 0.13), float3(0.56, 0.62, 0.66)
    };
    float3 settled = float3(0.0, 0.0, 0.0);
    float weight = 0.0;
    for (int i = 0; i < 8; i++)
    {
        float3 d = c.rgb - pal[i];
        float w = exp(-dot(d, d) * 14.0);
        settled += pal[i] * w;
        weight += w;
    }
    settled /= max(weight, 1e-5);
    c.rgb = lerp(c.rgb, settled, 0.6 * strong_flag);
    // Worked in flat fields of wool, not shaded: the tones step.
    float l0 = max(dot(c.rgb, float3(0.2126, 0.7152, 0.0722)), 0.01);
    float stepped = floor(l0 * 5.0 + 0.5) / 5.0;
    c.rgb *= lerp(1.0, clamp(stepped / l0, 0.6, 1.5), 0.35 * strong_flag);
    // The whole cloth aged to a warm linen.
    c.rgb = lerp(c.rgb, c.rgb * float3(1.05, 0.98, 0.84), 0.35 * strong_flag);
    float2 fc = floor(input.position.xy);
    float linen = smoothstep(0.62, 0.8, dot(c.rgb, float3(0.2126, 0.7152, 0.0722)));
    // Linen: a plain weave. Wool: laid threads, turned in patches, tied
    // down by a couching stitch every few rows.
    float weave = step(1.5, glsl_mod(fc.x, 3.0)) * 0.5 + step(1.5, glsl_mod(fc.y, 3.0)) * 0.5;
    float patch_ = glsl_mod(floor(fc.x / 18.0) + floor(fc.y / 18.0), 2.0);
    float laid = patch_ < 0.5 ? step(1.5, glsl_mod(fc.y, 3.0)) : step(1.5, glsl_mod(fc.x + fc.y, 3.0));
    float couch = step(glsl_mod(fc.y, 9.0), 0.5) * step(glsl_mod(fc.x + floor(fc.y / 9.0) * 4.0, 7.0), 1.5);
    float thread = lerp(laid - couch * 0.8, weave, linen);
    c.rgb *= 1.0 - (thread - 0.5) * 0.13 * strong_flag;
    if (strong_flag > 0.5)
    {
        // Stem stitch where the picture changes sharply.
        uint texW = 1, texH = 1;
        tex.GetDimensions(texW, texH);
        float2 px = 1.5 / max(float2((float)texW, (float)texH), float2(1.0, 1.0));
        float l1 = dot(tex.SampleLevel(linearSampler, input.texCoord + float2(px.x, 0.0), 0.0).rgb, float3(0.2126, 0.7152, 0.0722));
        float l2 = dot(tex.SampleLevel(linearSampler, input.texCoord + float2(0.0, px.y), 0.0).rgb, float3(0.2126, 0.7152, 0.0722));
        float edge = smoothstep(0.08, 0.22, abs(l1 - lum) + abs(l2 - lum));
        c.rgb = lerp(c.rgb, float3(0.16, 0.14, 0.12), edge * 0.45 * (0.6 + 0.4 * step(1.5, glsl_mod(fc.x + fc.y, 4.0))));
    }

    // A dark vignette, heavier when strong, and a little grain.
    float2 d = input.texCoord - 0.5;
    float r = length(d * float2(1.0, 1.15));
    c.rgb *= 1.0 - smoothstep(0.42, 0.95, r) * (0.18 * strength + 0.08 * strong_flag);
    c.rgb += (grain(fc) - 0.5) * (0.01 + 0.016 * strong_flag);

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
