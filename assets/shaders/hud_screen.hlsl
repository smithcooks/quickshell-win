// SPDX-License-Identifier: GPL-3.0-or-later
// Screen grade for the HUD desktop theme, ported to HLSL Shader Model 5.0.
// Deliberately static: never reads time.

cbuffer Uniforms : register(b0)
{
    float4 accent;
    float4 accent2;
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

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float4 c = tex.Sample(linearSampler, input.texCoord);
    float2 d = input.texCoord - 0.5;

    // Vignette.
    float r = length(d * float2(1.0, 1.1));
    c.rgb *= 1.0 - smoothstep(0.55, 0.95, r) * 0.16 * strength;

    // Accent light creeping in from the screen edges, like a HUD frame.
    float edge = max(abs(d.x), abs(d.y));
    c.rgb += accent.rgb * smoothstep(0.455, 0.5, edge) * 0.07 * strength;

    // Lift the deepest shadows towards the accent.
    float lum = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));
    c.rgb += accent.rgb * 0.03 * strength * (1.0 - smoothstep(0.0, 0.22, lum));

    // Optional scanlines: every third pixel row slightly darker.
    c.rgb *= 1.0 - scanlines * 0.07 * step(2.0, glsl_mod(input.position.y, 3.0));

    return float4(clamp(c.rgb, 0.0, 1.0), c.a);
}
