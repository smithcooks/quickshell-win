// SPDX-License-Identifier: GPL-3.0-or-later
// A world of the Astral power menu's orrery: a sphere lit from `lightDir`,
// latitude bands, craters, thin limb atmosphere, optional tilted ring, and
// pointer halo. Premultiplied.

cbuffer Uniforms : register(b0)
{
    float4 baseColor;  // opaque
    float4 bandColor;  // opaque
    float4 airColor;   // opaque
    float2 lightDir;   // screen space, towards the star
    float itemWidth;
    float itemHeight;
    float radius;      // px
    float bands;       // 0..1
    float craters;     // 0..1
    float ring;        // 0..1
    float glow;        // 0..1
    float seed;
    float opacity;
    float _pad0;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

float hash(float2 p)
{
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float noise(float2 p)
{
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(hash(i), hash(i + float2(1.0, 0.0)), u.x),
                lerp(hash(i + float2(0.0, 1.0)), hash(i + float2(1.0, 1.0)), u.x), u.y);
}

float4 over(float4 top, float4 under)
{
    return top + under * (1.0 - top.a);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 size = float2(itemWidth, itemHeight);
    float2 p = (input.texCoord - 0.5) * size;
    float R = radius;
    float r = length(p);
    float3 L = normalize(float3(lightDir.x, lightDir.y, 0.45));

    float4 ringBack = float4(0.0, 0.0, 0.0, 0.0);
    float4 ringFront = float4(0.0, 0.0, 0.0, 0.0);
    if (ring > 0.0)
    {
        float2 q = float2(p.x, p.y / 0.32) / R;
        float rho = length(q);
        float inRing = smoothstep(1.32, 1.36, rho) * (1.0 - smoothstep(2.05, 2.12, rho));
        float lanes = 0.7 + 0.3 * sin(rho * 38.0 + seed);
        float lit = 0.55 + 0.45 * max(0.0, dot(normalize(float2(p.x, p.y + 0.001)), lightDir));
        float3 rc = lerp(bandColor.rgb, float3(0.92, 0.88, 0.8), 0.45) * lanes * lit;
        float a = inRing * 0.85 * ring;
        if (p.y >= 0.0)
            ringFront = float4(rc * a, a);
        else
            ringBack = float4(rc * a, a);
    }

    float4 globe = float4(0.0, 0.0, 0.0, 0.0);
    if (r < R + 1.0)
    {
        float2 s = p / R;
        float z = sqrt(max(0.0, 1.0 - dot(s, s)));
        float3 n = float3(s, z);
        float diff = max(0.0, dot(n, L));
        float lat = s.y * 7.0 + (noise(float2(s.x * 3.0 + seed, s.y * 9.0)) - 0.5) * 1.6;
        float band = 0.5 + 0.5 * sin(lat * 3.14159 + seed * 3.0);
        float3 albedo = lerp(baseColor.rgb, bandColor.rgb, band * bands);
        float m = noise(s * 6.0 + seed * 7.0) * 0.6 + noise(s * 13.0 + seed) * 0.4;
        albedo *= 1.0 - craters * 0.35 * smoothstep(0.55, 0.8, m);
        float3 col = albedo * (0.06 + diff);
        float limbBase = max(0.0, 1.0 - z);
        float limb = limbBase > 0.0 ? pow(limbBase, 2.4) : 0.0;
        col += airColor.rgb * limb * (0.2 + 0.8 * smoothstep(-0.2, 0.6, dot(n.xy, L.xy))) * 0.7;
        float a = 1.0 - smoothstep(R - 1.0, R + 0.5, r);
        globe = float4(col * a, a);
    }

    float edge = min(size.x, size.y) * 0.5;
    float halo = glow * exp(-max(0.0, r - R) / (R * 0.7)) * 0.55 * step(R, r) * (1.0 - smoothstep(edge * 0.7, edge, r));
    float4 glowC = float4(airColor.rgb * halo, halo);

    float4 colOut = over(ringFront, over(globe, over(ringBack, glowC)));
    return colOut * opacity;
}
