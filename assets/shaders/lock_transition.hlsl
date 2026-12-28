// SPDX-License-Identifier: GPL-3.0-or-later
// Lock screen tile-wave transition.
//
// The captured desktop is cut into square tiles that shrink and spin away in a
// wave spreading out from `origin` as progress runs 0 -> 1, uncovering whatever
// is drawn underneath (the lock HUD). Running progress back to 0 reassembles
// the capture. With `inward` = 1 the wave order is flipped, so on the way back
// the tiles return centre-first.
//
// `desat` greys the capture out (the "game paused" look); tiles in flight get
// a rim of `edgeColor` scaled by `edgeStrength`.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 edgeColor;  // opaque
    float2 origin;     // wave origin, normalised item coordinates
    float itemWidth;
    float itemHeight;
    float progress;    // 0 = intact capture, 1 = every tile gone
    float desat;       // 0..1
    float tileSize;    // px
    float inward;      // 1 = wave runs from the edges in towards origin
    float edgeStrength;// 0..1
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

float hash(float2 p)
{
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(max(itemWidth, 1.0), max(itemHeight, 1.0));
    float2 px = input.uv * res;
    float ts = max(tileSize, 4.0);
    float2 cell = floor(px / ts);
    float2 centre = (cell + 0.5) * ts;

    // Distance of this tile from the origin: 0 at the origin, 1 at the farthest corner.
    float2 o = origin * res;
    float reach = max(length(max(o, res - o)), 1.0);
    float d = clamp(length(centre - o) / reach, 0.0, 1.0);
    if (inward > 0.5)
    {
        d = 1.0 - d;
    }

    // Each tile animates inside its own `span` of the timeline, staggered by
    // distance plus a little per-tile noise so the wave front looks organic.
    const float span = 0.42;
    float delay = clamp(d * 0.88 + hash(cell) * 0.12, 0.0, 1.0) * (1.0 - span);
    float t = clamp((progress - delay) / span, 0.0, 1.0);
    float e = t * t * (3.0 - 2.0 * t);
    float s = 1.0 - e;

    if (s <= 0.002)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    // Inverse-transform this pixel into the tile's own (rotated, scaled) frame.
    // The spin grows with e, so a tile never pokes out of its cell while it is
    // still near full size.
    float spin = (hash(cell + 17.0) - 0.5) * 1.1 * e;
    float c = cos(spin);
    float sn = sin(spin);
    float2 rel = px - centre;
    rel = float2(c * rel.x + sn * rel.y, -sn * rel.x + c * rel.y) / s;

    float hs = ts * 0.5;
    if (abs(rel.x) > hs || abs(rel.y) > hs)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    float4 col = sourceTex.SampleLevel(linearSampler, (centre + rel) / res, 0.0);
    float lum = dot(col.rgb, float3(0.2126, 0.7152, 0.0722));
    col.rgb = lerp(col.rgb, float3(lum, lum, lum) * col.a, desat);

    // Glowing rim on tiles that are in flight, fading as they vanish.
    float edge = max(abs(rel.x), abs(rel.y)) / hs;
    float rim = smoothstep(0.74, 1.0, edge) * smoothstep(0.0, 0.12, e) * (1.0 - e);
    col.rgb = lerp(col.rgb, edgeColor.rgb * col.a, clamp(rim * edgeStrength, 0.0, 1.0));
    col.rgb *= 1.0 - 0.45 * e;

    return col * opacity;
}
