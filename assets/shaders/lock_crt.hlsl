// SPDX-License-Identifier: GPL-3.0-or-later
// CRT screen for the "Mainframe" lock theme.
//
// `crt` fades in barrel curvature, chromatic fringing, scanlines, a vignette
// and flicker; `bloom` adds a phosphor glow. `squashY` / `squashX` collapse the
// picture into a bright horizontal line and then a dot, like an old set
// powering off (run them back up to power on). `glitch` tears horizontal
// bands. With crt = bloom = flash = glitch = 0 and both squashes at 1 the
// source passes through untouched.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float itemWidth;
    float itemHeight;
    float crt;
    float bloom;
    float squashX;
    float squashY;
    float flash;
    float glitch;
    float time;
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

float hash(float n)
{
    return frac(sin(n) * 43758.5453);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(max(itemWidth, 1.0), max(itemHeight, 1.0));
    float2 c = input.uv - 0.5;

    // Barrel curvature: each pixel samples slightly further out, so the
    // picture bulges and the corners round off into black.
    c *= 1.0 + 0.05 * crt * dot(c, c) * 4.0;

    // Power-off collapse, never thinner than a few pixels so the line and
    // the dot stay visible.
    float2 sq = float2(max(squashX, 3.0 / res.x), max(squashY, 2.5 / res.y));
    float2 uv = c / sq + 0.5;
    float2 duvdx = ddx(uv);
    float2 duvdy = ddy(uv);

    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    if (glitch > 0.0)
    {
        float band = floor(uv.y * 38.0);
        float t = floor(time * 24.0);
        if (hash(band * 13.17 + t * 7.31) > 0.72)
        {
            uv.x += (hash(band + t * 3.1) - 0.5) * 0.14 * glitch;
        }
    }

    float4 col;
    if (crt > 0.0)
    {
        float fringe = 0.0006 * crt * (1.0 + 3.0 * dot(c, c));
        float4 mid = sourceTex.SampleGrad(linearSampler, uv, duvdx, duvdy);
        col = float4(
            sourceTex.SampleGrad(linearSampler, uv + float2(fringe, 0.0), duvdx, duvdy).r,
            mid.g,
            sourceTex.SampleGrad(linearSampler, uv - float2(fringe, 0.0), duvdx, duvdy).b,
            mid.a
        );
    }
    else
    {
        col = sourceTex.SampleGrad(linearSampler, uv, duvdx, duvdy);
    }

    // Phosphor glow: two soft rings of taps, wide enough not to read as a
    // doubled copy of thin text strokes.
    if (bloom > 0.0)
    {
        float4 glow = float4(0.0, 0.0, 0.0, 0.0);
        for (int ring = 1; ring <= 2; ring++)
        {
            float2 r = (float)ring * 4.0 / res;
            float2 rd = r * 0.7071;
            glow += (sourceTex.SampleGrad(linearSampler, uv + float2(r.x, 0.0), duvdx, duvdy)
                   + sourceTex.SampleGrad(linearSampler, uv - float2(r.x, 0.0), duvdx, duvdy)
                   + sourceTex.SampleGrad(linearSampler, uv + float2(0.0, r.y), duvdx, duvdy)
                   + sourceTex.SampleGrad(linearSampler, uv - float2(0.0, r.y), duvdx, duvdy)
                   + sourceTex.SampleGrad(linearSampler, uv + rd, duvdx, duvdy)
                   + sourceTex.SampleGrad(linearSampler, uv - rd, duvdx, duvdy)
                   + sourceTex.SampleGrad(linearSampler, uv + float2(r.x, -r.y) * 0.7071, duvdx, duvdy)
                   + sourceTex.SampleGrad(linearSampler, uv + float2(-r.x, r.y) * 0.7071, duvdx, duvdy))
                   * (ring == 1 ? 0.045 : 0.025);
        }
        col.rgb += glow.rgb * bloom;
    }

    if (crt > 0.0)
    {
        // One darker line every other pixel row, a soft vignette, flicker.
        float scanLine = 0.5 + 0.5 * cos(uv.y * res.y * 3.14159265);
        col.rgb *= lerp(1.0, 0.84 + 0.16 * scanLine, crt);
        float vig = smoothstep(0.8, 0.22, length(c * float2(0.95, 1.15)));
        col.rgb *= lerp(1.0, 0.62 + 0.38 * vig, crt);
        col.rgb *= 1.0 - 0.03 * crt * hash(floor(time * 30.0) + 0.5);
    }

    // Energy concentrates as the picture collapses.
    float collapse = (1.0 - squashY) * 1.6 + (1.0 - squashX) * 2.5;
    float boost = 1.0 + collapse + flash * 1.4;
    float addBias = (flash * 0.16 + collapse * 0.12) * col.a;
    col.rgb = min(col.rgb * boost + float3(addBias, addBias, addBias), float3(col.a, col.a, col.a));

    return col * opacity;
}
