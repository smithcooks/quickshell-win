// SPDX-License-Identifier: GPL-3.0-or-later
// The Astral power menu's way out (modules/power/CosmosPower.qml): the whole
// system pulled down a singularity at `center`, twisting into a spiral that
// shrinks to a point and burns out, as the Astral lock's warp does
// (shaders/lock_warp.hlsl); but only a disc of the sky goes, fading out
// towards its rim, so the picture's corners never show as it turns. At
// progress 0 the source passes through untouched.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 glowColor;  // opaque
    float2 center;     // normalised
    float itemWidth;
    float itemHeight;
    float progress;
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

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 uv = input.uv;
    float2 duvdx = ddx(uv);
    float2 duvdy = ddy(uv);
    float pr = progress;
    if (pr <= 0.0)
    {
        return sourceTex.SampleGrad(linearSampler, uv, duvdx, duvdy) * opacity;
    }

    float2 aspect = float2(itemWidth / max(itemHeight, 1.0), 1.0);
    float2 p = (uv - center) * aspect;
    float r = length(p);

    // Sample further out as progress grows (the picture contracts), rotated
    // more the closer a pixel is to the centre (the spiral). Both grow with
    // progress squared, so the start is a gentle pull, not a spin.
    float pull = 1.0 + pr * pr * 11.0;
    float swirl = pr * pr * 10.0 * exp(-r * 2.2);
    float c = cos(swirl);
    float s = sin(swirl);
    float2 q = float2(c * p.x - s * p.y, s * p.x + c * p.y) * pull;
    float2 suv = q / aspect + center;
    float2 dsdx = ddx(suv);
    float2 dsdy = ddy(suv);
    if (suv.x < 0.0 || suv.x > 1.0 || suv.y < 0.0 || suv.y > 1.0)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    float4 col = sourceTex.SampleGrad(linearSampler, suv, dsdx, dsdy);

    // Only a disc of it: fade the source out away from the centre (in the
    // source's own space), the disc closing in as it falls.
    float2 sp = (suv - center) * aspect;
    float disc = 1.0 - smoothstep(0.3 - 0.12 * pr, 0.44 - 0.18 * pr, length(sp));
    col *= lerp(1.0, disc, smoothstep(0.0, 0.18, pr));

    // Heat up towards the centre as it falls in, then burn out.
    float heat = exp(-r * (10.0 - pr * 6.0)) * pr;
    col.rgb = lerp(col.rgb, glowColor.rgb * col.a, clamp(heat * 1.2, 0.0, 1.0));
    col.rgb += glowColor.rgb * heat * 0.4 * col.a;
    col *= 1.0 - smoothstep(0.82, 1.0, pr);

    return min(col, float4(col.a, col.a, col.a, col.a)) * opacity;
}
