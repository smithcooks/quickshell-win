// SPDX-License-Identifier: GPL-3.0-or-later
// A leaf of the customizer's book turning over (modules/customizer/PageTurn).
// The leaf bends round the spine as a strip of constant curvature, so it stays
// the same length: `spineAngle` is how far it has turned at the binding,
// `edgeAngle` at its free edge (ahead of the binding while it's lifted,
// trailing as it falls). Seen from in front, what lifts towards you is drawn
// a little larger.
//
// The mesh's x runs from the binding (0) to the free edge (1), whichever way
// the leaf turns: `dir` is +1 for a right-hand page going over to the left,
// -1 for a left-hand page going back to the right.
//
// The two sides of a turning leaf: the page it was in front, the page it
// becomes behind, mirrored as a real leaf is, and the light across its curl.
// Ink stays the paper's own colour: the light is multiplied in, so dark pages
// darken and light ones grey.

cbuffer Uniforms : register(b0)
{
    float4x4 mvp;     // column-major matrix, multiplied as mul(mvp, pos)
    float opacity;
    float pageW;
    float pageH;
    float spineX;
    float dir;
    float spineAngle;
    float edgeAngle;
    float eye;
};

Texture2D frontTex : register(t0);
Texture2D backTex : register(t1);
SamplerState linearSampler : register(s0);

struct VSInput
{
    float4 position : POSITION;
    float2 texCoord : TEXCOORD0;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
    float facing    : TEXCOORD1;
    float light     : TEXCOORD2;
};

PSInput VSMain(VSInput input)
{
    PSInput output;
    float u = input.texCoord.x;
    float v = input.texCoord.y;
    float s = u * pageW;
    float th = spineAngle;
    float k = (edgeAngle - spineAngle) / pageW;
    float X;
    float Z;
    if (abs(k) < 1e-5)
    {
        X = s * cos(th);
        Z = s * sin(th);
    }
    else
    {
        X = (sin(th + k * s) - sin(th)) / k;
        Z = (cos(th) - cos(th + k * s)) / k;
    }
    float phi = th + k * s;
    float p = eye / max(1.0, eye - Z);
    float x = spineX + dir * X * p;
    float y = pageH * 0.5 + (v - 0.5) * pageH * p;

    output.texCoord = float2(u, v);
    output.facing = cos(phi);
    // Lit from in front and a little above: brightest facing you, dimmer
    // edge on, with a gleam where the curl turns towards the light.
    float gleamBase = max(0.0, sin(2.0 * phi));
    float gleam2 = gleamBase * gleamBase;
    float gleam6 = gleam2 * gleam2 * gleam2;
    output.light = 0.66 + 0.34 * abs(cos(phi)) + 0.1 * gleam6;
    output.position = mul(mvp, float4(x, y, 0.0, 1.0));
    return output;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float u = input.texCoord.x;
    float v = input.texCoord.y;
    bool facing = input.facing >= 0.0;
    // A right-hand page has its binding on its left; a left-hand page on
    // its right. The leaf's front is the page it was, its back the next.
    float fu = dir > 0.0 ? u : 1.0 - u;
    float4 frontCol = frontTex.Sample(linearSampler, float2(fu, v));
    float4 backCol = backTex.Sample(linearSampler, float2(1.0 - fu, v));
    float4 c = facing ? frontCol : backCol;
    // The back of a leaf is a shade darker until it lies down.
    float light = input.light * (facing ? 1.0 : 0.94 + 0.06 * abs(input.facing));
    return float4(c.rgb * light, c.a) * opacity;
}
