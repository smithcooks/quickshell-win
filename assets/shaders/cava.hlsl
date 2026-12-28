// SPDX-License-Identifier: GPL-3.0-or-later
//
// GPU cava spectrum shader.
// Copyright (C) 2026 Squirrel Modeller (zesis-shell)
//   https://github.com/zesis-shell/zesis  (widgets/cava/cavashader/cava.frag)
//
// This shader is taken from zesis-shell, unchanged but for one integer clamp
// written out (2026-12-10, for GLSL ES 100), and is used here with the
// author's permission under the GNU General Public License, version 3 or (at
// your option) any later version. Ported to HLSL Shader Model 5.0 for
// Direct3D 11 (quickshell-win). See the full license text in shaders/LICENSE.
// Distributed WITHOUT ANY WARRANTY.
// Last synced with upstream main on 2026-09-26 (adds the bezier baseline and
// the per-cell anti-aliasing fix).
//
// The CPU only uploads a 1-row, barCount-wide texture whose red channel is the
// normalized bar height (0..1); this shader does all the drawing on the GPU, so
// a full-size visualizer costs one quad instead of a per-frame CPU repaint.

cbuffer Uniforms : register(b0)
{
    float4 accentColor;
    float itemWidth;
    float itemHeight;
    float opacity;
    float gapPx;
    float lineWidthPx;
    float bezY0;       // control point at cross 0, fraction of bar extent
    float bezY1;       // control point at cross 1/3
    float bezY2;       // control point at cross 2/3
    float bezY3;       // control point at cross 1
    int barCount;
    int styleMode;     // 0 = bars, 1 = area
    int orientation;   // 0 = bottom, 1 = top, 2 = left, 3 = right
    int flip;          // 1 = reverse bar order along the cross axis
    int bezEnabled;    // 1 = displace the baseline along a cubic curve
    int bezFit;        // 1 = shrink bars into room left above the raised baseline
    int _pad0;
};

// 1 row, barCount texels wide; red channel = normalized 0..1 bar height.
Texture2D dataTex : register(t0);
SamplerState linearSampler : register(s0);

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

float sampleBar(int i)
{
    int n = barCount;
    int ci = i < 0 ? 0 : (i > n - 1 ? n - 1 : i);
    float u = ((float)ci + 0.5) / (float)n;
    return dataTex.SampleLevel(linearSampler, float2(u, 0.5), 0.0).r;
}

// Smooths peaks, no sharp nonsense.
float catmullRom(float u)
{
    int i1 = (int)floor(u);
    float t = u - (float)i1;
    float p0 = sampleBar(i1 - 1);
    float p1 = sampleBar(i1);
    float p2 = sampleBar(i1 + 1);
    float p3 = sampleBar(i1 + 2);

    float a = -0.5 * p0 + 1.5 * p1 - 1.5 * p2 + 0.5 * p3;
    float b = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
    float c = -0.5 * p0 + 0.5 * p2;
    float d = p1;
    return ((a * t + b) * t + c) * t + d;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    int n = barCount;
    if (n < 1)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    float px = input.texCoord.x * itemWidth;
    float py = input.texCoord.y * itemHeight;

    bool vertical = (orientation == 2 || orientation == 3);
    float crossExtent = vertical ? itemHeight : itemWidth;
    float barExtent = vertical ? itemWidth : itemHeight;
    float cross = vertical ? py : px;

    // Baseline displacement from the curve.
    float bezT = clamp(cross / max(crossExtent, 0.0001), 0.0, 1.0);
    float bezOff = 0.0;
    float bezEdge = 0.0;

    if (bezEnabled != 0)
    {
        float omt = 1.0 - bezT;
        bezOff = (omt * omt * omt * bezY0
                + 3.0 * omt * omt * bezT * bezY1
                + 3.0 * omt * bezT * bezT * bezY2
                + bezT * bezT * bezT * bezY3) * barExtent;
        bezEdge = lerp(bezY0, bezY3, bezT) * barExtent;
    }

    // Clamp the baseline into the box and shrink the bar to the room left above it.
    float bezBase = (bezFit != 0) ? clamp(bezOff, 0.0, barExtent) : bezOff;
    float bezEdgeC = (bezFit != 0) ? clamp(bezEdge, 0.0, barExtent) : bezEdge;
    float bezAvail = (bezFit != 0) ? (barExtent - bezBase) : barExtent;

    if (flip != 0)
    {
        cross = crossExtent - cross;
    }

    float alongFromEdge;
    if (orientation == 1)
        alongFromEdge = py; // top
    else if (orientation == 2)
        alongFromEdge = px; // left
    else if (orientation == 3)
        alongFromEdge = itemWidth - px; // right
    else
        alongFromEdge = itemHeight - py; // bottom

    float alpha;

    if (styleMode == 1)
    {
        // Area filled curve, stroked top edge, gradient.
        float barStep = n > 1 ? crossExtent / (float)(n - 1) : 0.0;
        float u = barStep > 0.0 ? clamp(cross / barStep, 0.0, (float)(n - 1)) : 0.0;
        // Catmull-Rom can overshoot on a sharp transient; clamp the result.
        float curveVal = clamp(catmullRom(u), 0.0, 1.0) * bezAvail;

        float dist = (alongFromEdge - bezBase) - curveVal;
        float aa = max(fwidth(dist), 0.0001);
        float fillMask = 1.0 - smoothstep(-aa, aa, dist);
        // Clip the fill below the (endpoint-lerped) baseline.
        fillMask *= smoothstep(-aa, aa, alongFromEdge - bezEdgeC);

        float gradT = clamp(alongFromEdge / max(barExtent, 0.0001), 0.0, 1.0);
        float gradAlpha = lerp(0.08, 0.75, gradT);

        float halfLineWidth = lineWidthPx * 0.5;
        float strokeMask = 1.0 - smoothstep(0.0, aa * 2.0, abs(dist) - halfLineWidth);

        alpha = max(fillMask * gradAlpha, strokeMask);
    }
    else
    {
        // Bars: flat rectangles with a gap between cells.
        float pitch = max(1.0, (crossExtent - gapPx * (float)(n - 1)) / (float)n);
        float cellPitch = pitch + gapPx;
        float idxF = floor(cross / cellPitch);
        int idx = (int)clamp(idxF, 0.0, (float)(n - 1));
        float posInCell = cross - idxF * cellPitch;

        float barLen = sampleBar(idx) * bezAvail;

        // AA width from `cross` (continuous), NOT `posInCell` (sawtooth) -
        // fwidth() of the per-cell reset blows up one pixel column at every
        // boundary and leaks the neighbouring bar's height into it.
        float aaCell = max(fwidth(cross), 0.0001);
        float cellMask = 1.0 - smoothstep(pitch - aaCell, pitch + aaCell, posInCell);

        // Curve translates the whole bar off the edge, so bound both ends.
        float ae = alongFromEdge - bezBase;
        float aaFill = max(fwidth(alongFromEdge), 0.0001);
        float fillMask = (1.0 - smoothstep(barLen - aaFill, barLen + aaFill, ae)) * smoothstep(-aaFill, aaFill, ae);

        alpha = cellMask * fillMask;
    }

    return float4(accentColor.rgb * alpha, alpha) * opacity;
}
