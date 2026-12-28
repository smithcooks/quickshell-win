// SPDX-License-Identifier: GPL-3.0-or-later
// A Gothic rose window: outer stone ring, twelve pointed leaded lancets,
// twelve roundels, six-lobed eye, dark tracery, wallpaper-tinted glass,
// illumination and cracked panes.

cbuffer Uniforms : register(b0)
{
    float4 cracks;     // lancet indices, -1 for none
    float4 glassA;     // opaque
    float4 glassB;
    float4 glassC;
    float4 glassD;
    float4 leadColor;
    float4 stoneColor;
    float itemWidth;
    float itemHeight;
    float lit;         // 0..12
    float litInner;    // 0..12
    float glow;        // 0..1
    float bloom;       // 0..1
    float wallMix;     // 0..1
    float opacity;
};

Texture2D wall : register(t0);
SamplerState linearSampler : register(s0);

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

static const float PI = 3.14159265;
static const float TAU = 6.28318531;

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

float3 palette(float i)
{
    float k = glsl_mod(i, 4.0);
    return k < 1.0 ? glassA.rgb : (k < 2.0 ? glassC.rgb : (k < 3.0 ? glassB.rgb : glassD.rgb));
}

float3 paneColour(float2 c, float i)
{
    float3 w = wall.SampleLevel(linearSampler, clamp(c * 0.5 + 0.5, 0.0, 1.0), 0.0).rgb;
    float l = dot(w, float3(0.299, 0.587, 0.114));
    w = clamp(lerp(float3(l, l, l), w, 1.9), 0.0, 1.0);
    w = w / max(max(w.r, max(w.g, w.b)), 0.25) * 0.85;
    return lerp(palette(i), w, wallMix);
}

bool cracked(float k)
{
    return k == cracks.x || k == cracks.y || k == cracks.z || k == cracks.w;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float R = 0.5 * min(res.x, res.y);
    float2 p = (input.texCoord * res - res * 0.5) / R;
    float px = 1.0 / R;
    float r = length(p);
    float rawTh = (p.x == 0.0 && p.y == 0.0) ? 0.0 : atan2(p.x, -p.y);
    float th = glsl_mod(rawTh, TAU);
    float lead = max(0.011, 1.3 * px);

    float3 col = float3(0.0, 0.0, 0.0);
    float alpha = 0.0;
    float glassMask = 0.0;
    float3 glass = float3(0.0, 0.0, 0.0);
    float lightOn = 0.0;
    float leadLine = 0.0;

    // Lancets: r 0.48 .. 0.92.
    float sector = TAU / 12.0;
    float k = floor(th / sector);
    float a = (th / sector - k - 0.5) * sector;
    float across = a * r;
    float hw = 0.1;
    float spring = 0.92 - hw * 1.732;
    float y = r - spring;
    float half_ = y < 0.0 ? hw : sqrt(max(0.0, 4.0 * hw * hw - y * y)) - hw;
    float inLancet = step(0.48, r) * step(r, 0.92) * step(abs(across), half_);
    float edgeL = min(min(half_ - abs(across), r - 0.48), 0.92 - r);
    if (inLancet > 0.0)
    {
        float along = (r - 0.48) / 0.44;
        float j = along < 0.34 ? 0.0 : (along < 0.66 ? 1.0 : 2.0);
        float mid = (j + 0.5) / 3.0 * 0.44 + 0.48;
        float2 cp = float2(sin((k + 0.5) * sector), -cos((k + 0.5) * sector)) * mid;
        glass = paneColour(cp, k * 3.0 + j + k);
        float bar = min(abs(along - 0.34), abs(along - 0.66)) * 0.44;
        leadLine = max(smoothstep(lead, lead - px, edgeL), smoothstep(lead * 0.8, lead * 0.8 - px, bar));
        lightOn = clamp(lit - k, 0.0, 1.0);
        if (cracked(k))
        {
            float c = abs(across - (noise(float2(r * 30.0, k)) - 0.5) * 0.07 - (along - 0.5) * 0.12 * (hash(float2(k, 2.0)) - 0.5));
            leadLine = max(leadLine, smoothstep(lead * 0.7, lead * 0.7 - px, c));
            lightOn *= 0.45;
        }
        glassMask = 1.0;
    }

    // Roundels: twelve circles round r = 0.36.
    if (glassMask == 0.0)
    {
        float kk = floor((th / sector) - 0.5 + 12.0);
        float kr = glsl_mod(kk, 12.0);
        float ang = (kr + 1.0) * sector;
        float2 c = float2(sin(ang), -cos(ang)) * 0.36;
        float d = length(p - c);
        if (d < 0.075)
        {
            glass = paneColour(c, kr + 2.0);
            leadLine = smoothstep(lead, lead - px, 0.075 - d);
            lightOn = clamp(litInner - kr, 0.0, 1.0);
            glassMask = 1.0;
        }
    }

    // The eye: six lobes and a centre.
    if (glassMask == 0.0 && r < 0.23)
    {
        float lobeK = floor(glsl_mod(th + PI / 6.0, TAU) / (PI / 3.0));
        float la = lobeK * PI / 3.0;
        float2 lc = float2(sin(la), -cos(la)) * 0.12;
        float dl = length(p - lc);
        if (r < 0.065)
        {
            glass = paneColour(float2(0.0, 0.0), 1.0);
            leadLine = smoothstep(lead, lead - px, 0.065 - r);
            glassMask = 1.0;
        }
        else if (dl < 0.085)
        {
            glass = paneColour(lc, lobeK * 2.0 + 3.0);
            leadLine = smoothstep(lead, lead - px, 0.085 - dl);
            glassMask = 1.0;
        }
        lightOn = 1.0;
    }

    // Tracery and stone ring.
    float inside = smoothstep(1.0 + px, 1.0 - px, r);
    float3 stone = stoneColor.rgb * (0.22 + 0.08 * noise(p * 40.0) + 0.05 * noise(p * 7.0));
    stone *= 0.9 + 0.2 * smoothstep(0.4, -0.6, p.y);
    float ringMask = smoothstep(0.93 - px, 0.93 + px, r);
    stone *= 1.0 + ringMask * 0.45;
    float groove = 0.0;
    groove = max(groove, smoothstep(px * 1.4, 0.0, abs(r - 0.965)));
    groove = max(groove, smoothstep(px * 1.4, 0.0, abs(r - 0.455)));
    groove = max(groove, smoothstep(px * 1.4, 0.0, abs(r - 0.255)));
    stone *= 1.0 - groove * 0.55;
    float lip = max(max(smoothstep(px * 1.6, 0.0, abs(r - 0.965 - px * 2.0)),
                        smoothstep(px * 1.6, 0.0, abs(r - 0.455 - px * 2.0))),
                    smoothstep(px * 1.6, 0.0, abs(r - 0.255 - px * 2.0)));
    stone *= 1.0 + lip * 0.35;
    col = stone;
    alpha = inside;

    if (glassMask > 0.0)
    {
        float streak = 0.82 + 0.3 * noise(p * float2(26.0, 9.0)) - 0.12 * noise(p * 70.0);
        float light = lerp(0.24, 1.0, lightOn * glow);
        float3 g = glass * streak * light;
        g += glass * lightOn * glow * 0.25 * smoothstep(0.9, 0.3, r);
        col = lerp(g, leadColor.rgb, leadLine);
    }

    // Bloom.
    float3 white = float3(1.0, 0.95, 0.82);
    col = lerp(col, white, bloom * (glassMask > 0.0 ? 0.75 : 0.35));
    float halo = bloom * exp(-(r - 1.0) * 5.0) * step(1.0, r);
    col = lerp(col, white, halo * (1.0 - inside));
    alpha = max(alpha, halo * 0.8);

    return float4(col * alpha, alpha) * opacity;
}
