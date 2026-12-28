// SPDX-License-Identifier: GPL-3.0-or-later
// A picture in the wallpaper picker (modules/wallpaper/CardPicture): a
// texture cropped to fill the item the way PreserveAspectCrop does,
// with rounded corners, and a band of light that can sweep across it.

cbuffer Uniforms : register(b0)
{
    // The part of the texture shown: x, y, width, height, in 0..1.
    float4 crop;
    // The item's size on screen and its corner radius, in pixels.
    float2 pixels;
    float radiusPx;
    // Where the band of light is, 0..1 across the picture (none outside
    // about -0.3..1.3).
    float shine;
    float opacity;
    float3 _pad0;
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
    float4 c = source.Sample(linearSampler, crop.xy + input.texCoord * crop.zw);

    // Rounded corners: the distance to the rounded rectangle's edge, in
    // pixels, gives a one-pixel soft edge at any size.
    float2 halfSize = 0.5 * pixels;
    float r = min(radiusPx, min(halfSize.x, halfSize.y));
    float2 q = abs((input.texCoord - 0.5) * pixels) - (halfSize - r);
    float d = length(max(q, float2(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - r;
    float inside = clamp(0.5 - d, 0.0, 1.0);

    // The light: a slanted band, a bright core in a wider glow, sweeping
    // left to right as `shine` goes from 0 to 1.
    float2 p = input.texCoord * pixels;
    float t = (p.x + 0.45 * p.y) / (pixels.x + 0.45 * pixels.y) - shine;
    // (pow() is undefined for a negative base: square by hand.)
    float core = t * 11.0;
    float halo = t * 3.5;
    float band = 0.34 * exp(-core * core) + 0.08 * exp(-halo * halo);
    c.rgb += c.a * band;

    return c * inside * opacity;
}
