// SPDX-License-Identifier: GPL-3.0-or-later
// One blade of the wallpaper picker's fan (modules/wallpaper/FanWedge):
// a wedge between two rays from the hub on the screen's edge, the
// wallpaper seen through it at full-screen size (cut to cover the screen,
// as the desktop would show it), so the blades are slits onto whole
// wallpapers. A hairline of light runs along the upper edge (both edges
// for the blade in front), and the blade darkens a little towards its
// edges for depth.
//
// Angles are measured from the leftward direction, positive downwards
// (screen y), in radians. A point at angle psi and distance r from the hub
// is r * sin(a - psi) pixels from the ray at angle a (signed), which gives
// one-pixel smooth edges at any size.

cbuffer Uniforms : register(b0)
{
    // The part of the texture shown on the whole screen: x, y, w, h (0..1).
    float4 crop;
    float4 fill;
    // The light colour along the edges.
    float4 lineColor;
    // The item's size, its place on the screen and the screen's size (px).
    float2 pixels;
    float2 offset;
    float2 screen;
    // The hub, in the item's pixels.
    float2 hub;
    // The blade's upper and lower rays.
    float a0;
    float a1;
    // The picture's share (0 shows `fill` alone, while it loads), and how
    // solid the blade is (the one in front, at rest, gives way to the
    // preview under it, which is the same picture, sharper or moving).
    float picture;
    float solid;
    // Darkening of the blade (0..1) and of its edges.
    float dim;
    float shade;
    // The light along the upper edge, along the lower edge (0..1 each),
    // and its width in pixels.
    float edge0;
    float edge1;
    float lineWidth;
    float opacity;
    float2 _pad0;
};

Texture2D source : register(t0);
SamplerState linearSampler : register(s0);

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 p = input.texCoord * pixels;
    float2 v = p - hub;
    float r = length(v);

    // Signed distances to the two rays (inside: s0 < 0 < s1).
    float s0 = -cos(a0) * v.y - sin(a0) * v.x;
    float s1 = -cos(a1) * v.y - sin(a1) * v.x;
    // The side of the hub the blade opens to (not its mirror image).
    float am = 0.5 * (a0 + a1);
    float ahead = step(0.0, -cos(am) * v.x + sin(am) * v.y);

    float inside = clamp(0.5 - s0, 0.0, 1.0) * clamp(0.5 + s1, 0.0, 1.0) * ahead;

    float2 uv = crop.xy + ((offset + p) / screen) * crop.zw;
    float3 c = lerp(fill.rgb, source.Sample(linearSampler, uv).rgb, picture);

    // Depth: darker towards the edges, more so the narrower the blade.
    float toEdge = min(-s0, s1);
    c *= 1.0 - shade * (1.0 - smoothstep(0.0, 46.0, toEdge));
    c *= 1.0 - dim;

    // Light along the edges (from just off the hub outwards).
    float w = max(0.5, lineWidth);
    float l0 = edge0 * clamp(1.0 - abs(s0) / w, 0.0, 1.0);
    float l1 = edge1 * clamp(1.0 - abs(s1) / w, 0.0, 1.0);
    float lineMask = max(l0, l1) * ahead * smoothstep(8.0, 40.0, r) * lineColor.a;

    float body = inside * solid;
    float4 col = float4(c * body, body);
    col = col * (1.0 - lineMask) + float4(lineColor.rgb * lineMask, lineMask);
    return col * opacity;
}
