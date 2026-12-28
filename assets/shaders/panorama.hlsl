// SPDX-License-Identifier: MIT
//
// Derived from Panaroma Workspace Switcher's src/panorama.frag
//   https://github.com/hawike22405/Panaroma-Workspace-Switcher
// Copyright (c) 2026 hawike22405
// Modifications copyright (C) 2026 dhrruvsharma: the backdrop is the
// wallpaper, where it lies on screen, cards without a picture show the wallpaper, a card can be lit
// for the overview, each card shows once (no repeats around the ring), soft
// contact shadows.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).
//
// Permission is hereby granted, free of charge, to any person obtaining a
// copy of this software and associated documentation files (the
// "Software"), to deal in the Software without restriction, including
// without limitation the rights to use, copy, modify, merge, publish,
// distribute, sublicense, and/or sell copies of the Software, and to permit
// persons to whom the Software is furnished to do so, subject to the
// following conditions: The above copyright notice and this permission
// notice shall be included in all copies or substantial portions of the
// Software. THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
// EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
// MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN
// NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
// DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
// OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE
// USE OR OTHER DEALINGS IN THE SOFTWARE.
//
// The camera sits inside a ring of workspace cards. Every pixel casts a ray,
// hits the (bendable) strip analytically and samples the card under it.
// kappa = 0 is a flat, pixel-exact picture of one card, so the effect starts
// and ends seamlessly over the real desktop. modules/panorama/Projection.js
// does the same sums forwards (labels, hit tests); keep the two in step.

cbuffer Uniforms : register(b0)
{
    float4 accent;     // a lit card's outline
    float4 bgRect;     // wallpaper cover-fit: uv' = bgRect.xy + uv * bgRect.zw
    float2 resolution;
    float scroll;      // camera position along the strip, in px
    float kappa;       // strip curvature (1 / radius); 0 = flat
    float dist;        // distance to the strip's front point
    float zoom;        // 1 = card is 1:1, <1 pulls the camera back
    float cardW;
    float cardH;
    float pitch;       // card spacing along the strip
    float count;       // number of cards in the ring
    float radius;      // card corner radius
    float depthFade;
    float blankMask;   // bit i set: card i has no picture, it shows the wallpaper
    float lit;         // ring index of the lit card (overview), -1 for none
    float glow;        // 0..1, how strongly it's lit
    float veil;        // 0..1, how much the backdrop is darkened
    float opacity;
    float3 _pad0;
};

Texture2D src0 : register(t0);
Texture2D src1 : register(t1);
Texture2D src2 : register(t2);
Texture2D src3 : register(t3);
Texture2D src4 : register(t4);
Texture2D src5 : register(t5);
Texture2D src6 : register(t6);
Texture2D src7 : register(t7);
Texture2D src8 : register(t8);
Texture2D src9 : register(t9);
Texture2D wall : register(t10);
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

float4 pick(int i, float2 uv, float2 duvdx, float2 duvdy)
{
    float4 result;
    if (i == 0) result = src0.SampleGrad(linearSampler, uv, duvdx, duvdy);
    else if (i == 1) result = src1.SampleGrad(linearSampler, uv, duvdx, duvdy);
    else if (i == 2) result = src2.SampleGrad(linearSampler, uv, duvdx, duvdy);
    else if (i == 3) result = src3.SampleGrad(linearSampler, uv, duvdx, duvdy);
    else if (i == 4) result = src4.SampleGrad(linearSampler, uv, duvdx, duvdy);
    else if (i == 5) result = src5.SampleGrad(linearSampler, uv, duvdx, duvdy);
    else if (i == 6) result = src6.SampleGrad(linearSampler, uv, duvdx, duvdy);
    else if (i == 7) result = src7.SampleGrad(linearSampler, uv, duvdx, duvdy);
    else if (i == 8) result = src8.SampleGrad(linearSampler, uv, duvdx, duvdy);
    else result = src9.SampleGrad(linearSampler, uv, duvdx, duvdy);
    return result;
}

float bitOf(float mask, float i)
{
    return glsl_mod(floor(mask / exp2(i) + 0.001), 2.0);
}

float3 wallAt(float2 uv)
{
    return wall.Sample(linearSampler, bgRect.xy + clamp(uv, 0.0, 1.0) * bgRect.zw).rgb;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 px = input.texCoord * resolution - 0.5 * resolution;
    float D = max(dist, 0.001);
    float f = max(D * zoom, 0.001);
    float dx = px.x / f;
    float dy = px.y / f;
    float k = kappa;

    // Ray (dx, 1) from the camera vs. the concave circle of radius 1/k whose
    // nearest point is at depth D. Numerically stable down to k = 0.
    float a = k * (1.0 + dx * dx);
    float b = 2.0 * (1.0 - k * D);
    float c = -D * (2.0 - k * D);
    float disc = max(b * b - 4.0 * a * c, 0.0);
    float t = -2.0 * c / max(b + sqrt(disc), 0.000001);

    float Px = t * dx;
    float Py = t * dy;

    float ang = 0.0;
    float s = Px;
    if (k > 0.00001)
    {
        ang = atan2(k * Px, 1.0 + k * (t - D));
        s = ang / k;
    }

    float pitchSafe = max(pitch, 1.0);
    float n = clamp(count, 1.0, 10.0);
    float us = s + scroll;
    float idx = floor(us / pitchSafe + 0.5);
    float lx = us - idx * pitchSafe;

    // Each card once: only the n nearest the camera's heading are drawn,
    // the outermost faded in and out (with few cards the ring stays open,
    // and a card leaving one side comes back on the other).
    float rel = idx - scroll / pitchSafe;
    float shown = clamp((n * 0.5 - abs(rel)) * 2.5 + 0.5, 0.0, 1.0);

    float2 hs = float2(cardW, cardH) * 0.5 + float2(1.0, 1.0);
    float r = min(radius, min(hs.x, hs.y));
    float2 qd = abs(float2(lx, Py)) - hs + float2(r, r);
    float d = length(max(qd, float2(0.0, 0.0))) + min(max(qd.x, qd.y), 0.0) - r;
    float aa = max(t / f, 0.5);       // strip px per screen px here
    float cover = (1.0 - smoothstep(-aa, aa, d)) * shown;

    float2 uv = clamp(float2(lx / cardW + 0.5, Py / cardH + 0.5), 0.0, 1.0);
    float2 duvdx = ddx(uv);
    float2 duvdy = ddy(uv);
    float3 cardWall = wallAt(uv);

    float slotF = glsl_mod(idx, n);
    int slot = (int)floor(slotF + 0.5);
    float3 col;
    if (bitOf(blankMask, slotF) > 0.5)
    {
        col = cardWall;
    }
    else
    {
        float4 tex = pick(slot, uv, duvdx, duvdy);
        col = lerp(cardWall, tex.rgb, tex.a);
    }

    // The backdrop: the wallpaper itself, where it lies on screen.
    float3 back = wallAt(input.texCoord);

    // Cards resting on it cast a soft shadow.
    float sh = shown * exp(-max(d, 0.0) / (34.0 * aa)) * (1.0 - cover);
    back *= 1.0 - 0.45 * sh * veil;

    float fadeBase = clamp((1.0 - cos(ang)) * 0.5, 0.0, 1.0);
    float fade = depthFade * (fadeBase > 0.0 ? pow(fadeBase, 1.25) : 0.0);
    col = lerp(col, back, fade);

    float3 outc = lerp(back, col, cover);

    // The lit card: an outline just outside its edge and a little glow.
    float isLit = (1.0 - step(0.5, abs(idx - lit))) * shown * glow;
    if (isLit > 0.0)
    {
        float w = 2.5 * aa;
        float lineMask = 1.0 - smoothstep(w - aa, w + aa, abs(d - w));
        float halo = exp(-max(d, 0.0) / (22.0 * aa)) * step(0.0, d) * 0.45;
        outc = lerp(outc, accent.rgb, clamp(lineMask + halo * (1.0 - lineMask), 0.0, 1.0) * isLit);
    }

    return float4(outc, 1.0) * opacity;
}
