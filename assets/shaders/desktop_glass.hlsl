// SPDX-License-Identifier: GPL-3.0-or-later
// Cathedral over the wallpaper: shafts of coloured light falling from a
// high window of four lancets up to the left, dust hanging in the light,
// candlelight warming the foot of the screen, and stone shadow gathering in
// the vault above. Premultiplied and translucent; static apart from `light`.

cbuffer Uniforms : register(b0)
{
    float4 glassA;      // opaque: the panes
    float4 glassB;
    float4 glassC;
    float4 glassD;
    float4 stoneColor;  // opaque, shadow
    float4 candleColor; // opaque
    float itemWidth;
    float itemHeight;
    float light;        // 0..1
    float lineScale;    // >1 enlarges dust in small previews
    float opacity;
    float3 _pad0;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
}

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

float4 over(float4 dst, float3 rgb, float a)
{
    return float4(rgb * a + dst.rgb * (1.0 - a), a + dst.a * (1.0 - a));
}

float3 pane(float i)
{
    float k = glsl_mod(i, 4.0);
    return k < 1.0 ? glassA.rgb : (k < 2.0 ? glassC.rgb : (k < 3.0 ? glassB.rgb : glassD.rgb));
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 uv = input.texCoord;
    float2 px = uv * res;
    float W = res.x;
    float H = res.y;
    float4 col = float4(0.0, 0.0, 0.0, 0.0);

    // Shafts.
    float2 dir = normalize(float2(0.5, 1.0));
    float x0 = px.x - px.y * dir.x / dir.y;
    float t = px.y / dir.y;
    float spread = 1.0 + t / (H * 3.0);
    float wx = (x0 - W * 0.02) / (W * 0.5 * spread);
    float lancetIdx = floor(wx * 4.0);
    float inL = frac(wx * 4.0);
    float soft = 0.1 + 0.12 * smoothstep(0.0, H, t);
    float open = step(0.0, wx) * step(wx, 1.0) * smoothstep(0.0, soft, inL) * smoothstep(1.0, 1.0 - soft, inL);
    float q = inL * 3.0 - 0.5;
    float k = floor(q);
    float m = smoothstep(0.3, 0.7, frac(q));
    float3 glass = lerp(pane(lancetIdx * 3.0 + k + floor(lancetIdx / 2.0)),
                        pane(lancetIdx * 3.0 + k + 1.0 + floor(lancetIdx / 2.0)), m);
    float haze = 0.7 + 0.3 * noise(float2(x0 / 34.0, t / 240.0));
    float reach = H * 1.1 * light;
    float fall = smoothstep(0.0, 90.0, t) * (1.0 - smoothstep(reach * 0.25, reach, t));
    float shaft = open * fall * haze;
    col.rgb += lerp(glass, float3(1.0, 1.0, 1.0), 0.2) * shaft * 0.16;

    // Dust in the light.
    float s = lineScale;
    float2 cell = floor(px / (9.0 * s));
    float2 f = frac(px / (9.0 * s)) - 0.5;
    float mote = step(0.972, hash(cell)) * smoothstep(0.26, 0.06, length(f + (float2(hash(cell + 3.1), hash(cell + 7.7)) - 0.5) * 0.4));
    col.rgb += lerp(glass, float3(1.0, 1.0, 1.0), 0.6) * mote * shaft * 0.8;

    // Candlelight at the foot.
    float2 a = (px - float2(W * 0.08, H * 1.02)) / H;
    float2 b = (px - float2(W * 0.92, H * 1.02)) / H;
    float candle = exp(-dot(a, a) * 9.0) + exp(-dot(b, b) * 9.0);
    col.rgb += candleColor.rgb * candle * 0.12 * light;

    // Stone shadow: the vault above, the aisles to the sides.
    float2 c = uv - 0.5;
    c.x *= W / H;
    float shade = smoothstep(0.42, 1.1, length(c * float2(1.0, 1.25))) * 0.5 + smoothstep(0.35, 0.0, uv.y) * 0.18;
    col = over(col, stoneColor.rgb, clamp(shade, 0.0, 0.6));

    return col * opacity;
}
