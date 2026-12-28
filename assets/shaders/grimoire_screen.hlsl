// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the Grimoire desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time.

cbuffer Uniforms : register(b0)
{
    float4 accent;     // fire
    float4 accent2;    // bone
    float strength;
    float strong_flag;
    float scanlines;
    float _pad0;
};

Texture2D tex : register(t0);
SamplerState linearSampler : register(s0);

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

float grain(float2 p)
{
    return frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715))));
}

float3 hsv(float3 c)
{
    float4 K = float4(0.0, -1.0 / 3.0, 2.0 / 3.0, -1.0);
    float4 p = lerp(float4(c.bg, K.wz), float4(c.gb, K.xy), step(c.b, c.g));
    float4 q = lerp(float4(p.xyw, c.r), float4(c.r, p.yzx), step(p.x, c.r));
    float d = q.x - min(q.w, q.y);
    return float3(abs(q.z + (q.w - q.y) / (6.0 * d + 1e-10)), d / (q.x + 1e-10), q.x);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float4 c = tex.Sample(linearSampler, input.texCoord);
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));
    float3 fire = accent.rgb;
    float3 bone = accent2.rgb;

    // Candlelight in a crypt: colour drains towards bone and ink, but for
    // the witchfire's own, which keeps burning; the shadows deepen and go
    // to ink, the light to old bone, and the dark presses in from the
    // corners.
    float3 h = hsv(c.rgb);
    float fh = hsv(fire).x;
    float dh = abs(h.x - fh);
    dh = min(dh, 1.0 - dh);
    float keep = (1.0 - smoothstep(0.04, 0.14, dh)) * smoothstep(0.15, 0.4, h.y);
    c.rgb = lerp(c.rgb, float3(lum, lum, lum), 0.32 * strength * (1.0 - keep));
    float shade = 1.0 - smoothstep(0.0, 0.42, lum);
    c.rgb = lerp(c.rgb, c.rgb * float3(0.88, 0.84, 0.9), shade * 0.4 * strength);
    float high = smoothstep(0.5, 1.0, lum);
    c.rgb = lerp(c.rgb, c.rgb * lerp(float3(1.0, 1.0, 1.0), bone / max(max(bone.r, bone.g), max(bone.b, 1e-3)), 0.6), high * 0.3 * strength);
    float2 d = input.texCoord - 0.5;
    float vig = smoothstep(0.34, 0.85, length(d * float2(1.3, 1.0)));
    c.rgb *= 1.0 - vig * 0.3 * strength * (1.0 - strong_flag);

    // Strong: witch-sight. The world drained to ink and bone as through a
    // black scrying glass, nothing left burning in it but the witchfire's
    // colour, the glass's rim dark.
    float l2 = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));
    float3 ink = float3(0.035, 0.025, 0.035);
    float3 duo = lerp(ink, bone * 0.5, smoothstep(0.03, 0.5, l2));
    duo = lerp(duo, bone, smoothstep(0.45, 0.95, l2));
    // The witchfire's own colour stays, and burns brighter.
    duo = lerp(duo, lerp(c.rgb, fire, 0.35) * 1.15, keep * 0.85);
    c.rgb = lerp(c.rgb, duo, 0.85 * strong_flag);
    float glass = smoothstep(0.32, 0.78, length(d * float2(1.35, 1.0)));
    c.rgb *= 1.0 - glass * 0.6 * strong_flag;
    c.rgb += (grain(input.position.xy) - 0.5) * 0.03 * strong_flag;

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
