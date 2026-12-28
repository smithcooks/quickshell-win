// SPDX-License-Identifier: GPL-3.0-or-later
// Lock-in for the "Rose Window" theme (Cathedral).
//
// As progress runs 0 -> 1 the captured desktop turns to leaded glass: lead
// grows along the edges of irregular panes, each pane settles into a single
// colour (its own, a little richer), then the panes darken and fall away
// one by one into the nave behind. Run back from 1 to 0 it goes the other
// way. At progress 0 the capture passes through untouched.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 leadColor;  // opaque
    float itemWidth;
    float itemHeight;
    float progress;
    float cell;        // pane size, px
    float opacity;
    float _pad0;
    float _pad1;
    float _pad2;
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

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 uv = input.uv;
    float4 own = sourceTex.Sample(linearSampler, uv);
    float p = progress;
    if (p <= 0.0)
    {
        return own * opacity;
    }

    float2 res = float2(max(itemWidth, 1.0), max(itemHeight, 1.0));
    float cellPx = max(cell, 1.0);
    float2 g = uv * res / cellPx;
    float2 cellId = floor(g);
    float2 f = frac(g);
    float d1 = 8.0;
    float d2 = 8.0;
    float2 best = float2(0.0, 0.0);
    float2 bestPt = float2(0.0, 0.0);
    for (int j = -1; j <= 1; j++)
    {
        for (int i = -1; i <= 1; i++)
        {
            float2 o = float2((float)i, (float)j);
            float2 pt = o + float2(hash(cellId + o), hash(cellId + o + 17.0)) * 0.85 + 0.075;
            float d = length(pt - f);
            if (d < d1)
            {
                d2 = d1;
                d1 = d;
                best = cellId + o;
                bestPt = pt;
            }
            else if (d < d2)
            {
                d2 = d;
            }
        }
    }

    // The pane's one colour, taken at its heart and made a little richer.
    float2 heart = (cellId + bestPt) * cellPx / res;
    float3 pane = sourceTex.SampleLevel(linearSampler, clamp(heart, 0.0, 1.0), 0.0).rgb;
    float l = dot(pane, float3(0.299, 0.587, 0.114));
    pane = clamp(lerp(float3(l, l, l), pane, 1.35) * 1.08, 0.0, 1.0);
    float glassy = smoothstep(0.0, 0.35, p);
    float3 col = lerp(own.rgb, pane, glassy * 0.9);

    // Lead along the pane edges, thickening as the glass sets.
    float edge = (d2 - d1) * cellPx * 0.5;
    float w = lerp(0.0, 2.6, smoothstep(0.02, 0.3, p));
    col = lerp(col, leadColor.rgb, smoothstep(w, w - 1.2, edge) * step(0.01, w));

    // Each pane darkens, then falls away, in its own time.
    float t = 0.4 + 0.45 * hash(best * 1.7 + 5.0);
    col *= lerp(1.0, 0.35, smoothstep(t - 0.28, t, p));
    float keep = 1.0 - smoothstep(t - 0.02, t + 0.06, p);

    return float4(col, 1.0) * keep * opacity;
}
