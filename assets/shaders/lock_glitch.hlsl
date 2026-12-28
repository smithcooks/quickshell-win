// SPDX-License-Identifier: GPL-3.0-or-later
// Glitch transition for the "Black ICE" lock theme.
//
// As progress runs 0 -> 1 the captured desktop breaks up like a bad signal:
// bands tear sideways, the channels split into red and blue, blocks flash
// neon and then drop out, until nothing is left. Run back from 1 to 0 the
// desktop reassembles. At progress 0 the capture passes through untouched.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 neonA;      // opaque
    float4 neonB;      // opaque
    float itemWidth;
    float itemHeight;
    float progress;
    float opacity;
};

Texture2D sourceTex : register(t0);
SamplerState linearSampler : register(s0);

struct PSInput
{
    float4 pos : SV_POSITION;
    float2 uv : TEXCOORD0;
};

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
}

float hash(float2 p)
{
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 uv = input.uv;
    float2 duvdx = ddx(uv);
    float2 duvdy = ddy(uv);
    float p = progress;
    if (p <= 0.0)
    {
        return sourceTex.SampleGrad(linearSampler, uv, duvdx, duvdy) * opacity;
    }

    // Bands of uneven height tear sideways; more of them as it goes.
    float row = floor(uv.y * 36.0);
    float band = floor(uv.y * (8.0 + 20.0 * hash(float2(row, 1.0))));
    float torn = step(1.0 - p * 1.3, hash(float2(band, 3.0)));
    float shift = (hash(float2(band, 5.0)) - 0.5) * 0.22 * p * p * torn;

    // Blocks drop out at random moments; the ones about to go flash neon.
    float2 grid = float2(20.0, 12.0) * (1.0 + floor(hash(float2(row, 9.0)) * 2.0));
    float2 block = floor(float2(uv.x + shift, uv.y) * grid);
    float at = hash(block + 13.0) * 0.85 + 0.1;
    if (p * 1.05 > at)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }
    float flash = smoothstep(0.1, 0.0, at - p * 1.05) * step(0.6, hash(block + 21.0));

    float split = 0.018 * p;
    float2 suv = float2(uv.x + shift, uv.y);
    float4 col = sourceTex.SampleGrad(linearSampler, suv, duvdx, duvdy);
    col.r = sourceTex.SampleGrad(linearSampler, suv + float2(split, 0.0), duvdx, duvdy).r;
    col.b = sourceTex.SampleGrad(linearSampler, suv - float2(split, 0.0), duvdx, duvdy).b;

    float3 neon = lerp(neonA.rgb, neonB.rgb, step(0.5, hash(block + 31.0)));
    col.rgb = lerp(col.rgb, neon * col.a, flash * 0.85);

    // Interlace darkening as the signal fails, then a fade at the very end.
    col.rgb *= 1.0 - 0.3 * p * step(1.0, glsl_mod(input.pos.y, 2.0));
    col *= 1.0 - smoothstep(0.85, 1.0, p);

    return min(col, float4(col.a, col.a, col.a, col.a)) * opacity;
}
