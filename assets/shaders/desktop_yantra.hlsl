// SPDX-License-Identifier: GPL-3.0-or-later
// Devaloka's seal: a yantra drawn in gold, from the bindu out: the dot at
// the centre, a downward triangle round it, the six-pointed star of two
// triangles (shatkona), an eight-petalled lotus, a sixteen-petalled lotus,
// three circles, and the bhupura enclosure with a gate at each quarter.

cbuffer Uniforms : register(b0)
{
    float4 goldColor;
    float4 pigmentColor;
    float4 groundColor;
    float4 bindColor;
    float2 centre;     // pixels
    float itemWidth;
    float itemHeight;
    float boot;        // 0..1
    float lineScale;   // screen pixels per layer pixel, inverted
    float strength;    // overall presence, 0..1
    float size;        // the bhupura's half-width, pixels
    float halo;        // the dark ground under it, 0..1
    float opacity;
    float2 _pad0;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

static const float PI = 3.14159265;
static const float TAU = 6.28318531;

float sdBox(float2 p, float2 b)
{
    float2 d = abs(p) - b;
    return length(max(d, float2(0.0, 0.0))) + min(max(d.x, d.y), 0.0);
}

// An equilateral triangle of circumradius r round its centroid, apex up (IQ).
float sdTri(float2 p, float r)
{
    const float k = 1.73205081; // sqrt(3.0)
    float s = r * k * 0.5;
    p.x = abs(p.x) - s;
    p.y = p.y + s / k;
    if (p.x + k * p.y > 0.0)
        p = float2(p.x - k * p.y, -k * p.x - p.y) / 2.0;
    p.x -= clamp(p.x, -2.0 * s, 0.0);
    return -length(p) * sign(p.y);
}

// The bhupura's outline: a square of half-width 1 with a T-shaped gate on each side.
float sdBhupura(float2 p)
{
    float2 q = abs(p);
    if (q.x > q.y)
        q = q.yx;
    float d = sdBox(q, float2(1.0, 1.0));
    d = min(d, sdBox(q - float2(0.0, 1.0), float2(0.17, 0.1)));
    d = min(d, sdBox(q - float2(0.0, 1.11), float2(0.28, 0.05)));
    return d;
}

// A ring of `n` pointed petals standing on circle r0, `h` tall.
float sdPetals(float2 p, float r0, float h, float n, float turn)
{
    float r = length(p);
    float a = ((p.x == 0.0 && p.y == 0.0) ? 0.0 : atan2(p.x, p.y)) + turn;
    float slot = TAU / n;
    float local = (frac(a / slot + 0.5) - 0.5) * slot;
    float x = abs(local) * max(r, 1e-4);
    float y = r - r0;
    float w = PI * r0 / n;
    float rc = (w * w + h * h) / (2.0 * w);
    float edge = sqrt(max(0.0, rc * rc - y * y)) - (rc - w);
    float d = x - edge;
    d = max(d, -y);
    d = max(d, y - h);
    return d;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 px = input.texCoord * float2(itemWidth, itemHeight);
    float2 p = (px - centre) / size * float2(1.0, -1.0);
    float r = length(p);
    float yantraUnit = 1.0 / size;
    float lw = 1.25 * max(1.0, lineScale) * yantraUnit;
    float aa = yantraUnit * max(1.0, lineScale);
    float fine = step(110.0, size / max(1.0, lineScale));
    float bhuStep = lerp(0.065, 0.035, fine);
    float ringStep = lerp(0.05, 0.03, fine);

    // Drawn outwards as it switches on.
    float reach = boot * 1.75;
    float shown = 1.0 - smoothstep(reach - 0.12, reach, r);
    float front = exp(-abs(r - reach + 0.04) * 22.0) * step(boot, 0.999) * step(0.001, boot);

    float bhu = sdBhupura(p);
    float lines = 0.0;
    float wash = 0.0;
    float gild = 0.0;

    // Bhupura.
    for (int i = 0; i < 3; i++)
    {
        lines = max(lines, (1.0 - smoothstep(lw * 0.5, lw * 0.5 + aa, abs(bhu + (float)i * bhuStep))) * step((float)i, 1.0 + fine));
    }
    wash = max(wash, (1.0 - smoothstep(-aa, aa, bhu)) * smoothstep(-bhuStep * (1.0 + fine) - aa, -bhuStep * (1.0 + fine) + aa, bhu) * 0.35);

    float2 q = abs(p);
    if (q.x > q.y)
        q = q.yx;
    float dotR = max(0.02, 1.6 * yantraUnit);
    gild = max(gild, 1.0 - smoothstep(dotR, dotR + aa, length(q - float2(0.0, 1.075))));

    // Three circles.
    for (int ci = 0; ci < 3; ci++)
    {
        lines = max(lines, (1.0 - smoothstep(lw * 0.5, lw * 0.5 + aa, abs(r - 0.86 + (float)ci * ringStep))) * step((float)ci, 1.0 + fine));
    }

    // Sixteen-petalled lotus.
    float p16 = sdPetals(p, 0.56, 0.21, 16.0, 0.0);
    float p16b = sdPetals(p, 0.56, 0.16, 16.0, PI / 16.0);
    lines = max(lines, 1.0 - smoothstep(lw * 0.5, lw * 0.5 + aa, abs(p16)));
    lines = max(lines, (1.0 - smoothstep(lw * 0.4, lw * 0.4 + aa, abs(p16b))) * step(0.0, p16) * 0.7 * fine);
    wash = max(wash, (1.0 - smoothstep(-aa, aa, p16)) * 0.55);
    wash = max(wash, (1.0 - smoothstep(-aa, aa, p16b)) * step(0.0, p16) * 0.3 * fine);
    lines = max(lines, 1.0 - smoothstep(lw * 0.5, lw * 0.5 + aa, abs(r - 0.56)));

    // Eight-petalled lotus.
    float p8 = sdPetals(p, 0.36, 0.19, 8.0, 0.0);
    lines = max(lines, 1.0 - smoothstep(lw * 0.5, lw * 0.5 + aa, abs(p8)));
    wash = max(wash, (1.0 - smoothstep(-aa, aa, p8)) * 0.75);
    lines = max(lines, 1.0 - smoothstep(lw * 0.5, lw * 0.5 + aa, abs(r - 0.36)));
    lines = max(lines, (1.0 - smoothstep(lw * 0.5, lw * 0.5 + aa, abs(r - 0.34))) * fine);

    // Shatkona and inner downward triangle.
    float up = sdTri(p, 0.335);
    float down = sdTri(float2(p.x, -p.y), 0.335);
    lines = max(lines, 1.0 - smoothstep(lw * 0.5, lw * 0.5 + aa, abs(up)));
    lines = max(lines, 1.0 - smoothstep(lw * 0.5, lw * 0.5 + aa, abs(down)));
    gild = max(gild, (1.0 - smoothstep(-aa, aa, max(up, down))) * 0.22);
    float inner = sdTri(float2(p.x, -p.y), 0.13);
    lines = max(lines, 1.0 - smoothstep(lw * 0.5, lw * 0.5 + aa, abs(inner)));
    gild = max(gild, (1.0 - smoothstep(-aa, aa, inner)) * 0.3);

    // Bindu.
    float binduR = max(0.024, 2.2 * yantraUnit);
    float bindu = 1.0 - smoothstep(binduR, binduR + aa, r);

    // Soft glow off the lines.
    float glowD = min(min(abs(bhu), abs(r - 0.86)), min(abs(p16), abs(p8)));
    glowD = min(glowD, min(abs(up), abs(down)));
    float glowMask = exp(-glowD / (0.012 + yantraUnit * 3.0)) * 0.35;

    float3 gold = goldColor.rgb;
    float3 pigment = pigmentColor.rgb;
    float rn = r / 1.05;
    float haloMask = (exp(-(rn * rn) * 1.6) * 0.42 + (1.0 - smoothstep(-0.02, 0.02, bhu)) * 0.12) * halo;
    float4 col = float4(groundColor.rgb, 1.0) * haloMask;
    col = lerp(col, float4(pigment * 0.9, 1.0), wash * 0.2);
    col = lerp(col, float4(gold, 1.0), gild * 0.45);
    col = lerp(col, float4(gold * 1.05, 1.0), glowMask * 0.35);
    col = lerp(col, float4(gold * 1.12, 1.0), lines * 0.85);
    col = lerp(col, float4(bindColor.rgb, 1.0), bindu);
    col *= shown;
    col = lerp(col, float4(lerp(gold, float3(1.0, 0.95, 0.8), 0.5), 1.0), front * 0.5 * (1.0 - smoothstep(1.25, 1.7, r)));

    return col * strength * opacity;
}
