// SPDX-License-Identifier: GPL-3.0-or-later
// Art Deco over the wallpaper, like a 1920s poster: a sunburst fanning up
// from behind a skyline of setback towers along the bottom edge, gold light
// on every ledge and a few windows still lit, and a lacquer vignette.
// Premultiplied and translucent. Static apart from `rise` (0..1).

cbuffer Uniforms : register(b0)
{
    float4 goldColor;   // opaque
    float4 jewelColor;  // opaque
    float4 nightColor;  // opaque, the lacquer
    float itemWidth;
    float itemHeight;
    float rise;         // 0..1
    float lineScale;    // >1 thickens hairlines in small previews
    float opacity;
    float3 _pad0;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

static const float PI = 3.14159265;

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
}

float hash(float n)
{
    return frac(sin(n * 127.1) * 43758.5453);
}

float hash2(float2 p)
{
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float4 over(float4 dst, float3 rgb, float a)
{
    return float4(rgb * a + dst.rgb * (1.0 - a), a + dst.a * (1.0 - a));
}

// Height of a setback tower at `xl` (0..1 across its cell) for a tower `h` px tall.
float setback(float xl, float h, float steps)
{
    float d = abs(xl - 0.5);
    if (d > 0.44)
        return 0.0;
    if (steps > 1.5 && d <= 0.16)
        return h;
    if (d <= 0.3)
        return h * (steps > 1.5 ? 0.86 : 1.0);
    return h * 0.7;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 px = input.texCoord * res;
    float H = res.y;
    float up = H - px.y;                 // px above the bottom edge
    float lw = lineScale;
    float riseVal = rise;
    float3 gold = goldColor.rgb;
    float3 night = nightColor.rgb;
    float4 col = float4(0.0, 0.0, 0.0, 0.0);

    // Central tower, whose crown the sun rises behind.
    float cx = res.x * 0.5;
    float tw = abs(px.x - cx);
    float tower = 0.0;
    if (tw < 70.0) tower = H * 0.15;
    if (tw < 50.0) tower = H * 0.195;
    if (tw < 32.0) tower = H * 0.225;
    if (tw < 18.0) tower = H * 0.225 + (H * 0.045) * (1.0 - tw / 18.0);
    tower *= riseVal;

    // Sunburst.
    float2 sun = float2(cx, H - H * 0.235 * riseVal);
    float2 d = px - sun;
    float dist = length(d);
    float ang = (d.x == 0.0 && d.y == 0.0) ? 0.0 : atan2(d.x, -d.y); // 0 straight up, +-PI/2 level
    float n = 38.0;
    float slot = (ang + PI * 0.5) / (PI / n);
    float slotFrac = frac(slot);
    float reach = 1.0 - smoothstep(0.0, H * 1.25 * riseVal, dist);
    float above = step(abs(ang), PI * 0.5);
    float alt = glsl_mod(floor(slot), 2.0);
    col = over(col, gold, above * alt * 0.05 * reach);
    float edge = min(slotFrac, 1.0 - slotFrac) * (PI / n) * dist;
    col = over(col, gold, above * smoothstep(0.9 * lw, 0.0, edge) * 0.2 * reach * smoothstep(20.0, 90.0, dist));
    float glow = exp(-dist / (H * 0.16)) * riseVal;
    col = over(col, lerp(jewelColor.rgb, gold, 0.55), glow * 0.18);

    // Skyline.
    float wb = 76.0;
    float ib = floor(px.x / wb);
    float hb = H * (0.05 + 0.075 * hash(ib + 3.0)) * riseVal;
    float sb = hash(ib + 11.0) > 0.45 ? 2.0 : 1.0;
    float xb = frac(px.x / wb);
    float back = setback(xb, hb, sb);

    float wf = 112.0;
    float xf0 = px.x + 37.0;
    float iff = floor(xf0 / wf);
    float hf = H * (0.025 + 0.045 * hash(iff + 29.0)) * riseVal;
    float sf = hash(iff + 5.0) > 0.6 ? 2.0 : 1.0;
    float xf = frac(xf0 / wf);
    float front = setback(xf, hf, sf);

    float aa = 0.8;
    float inBack = smoothstep(back + aa, back - aa, up) * step(0.5, back);
    float inFront = smoothstep(front + aa, front - aa, up) * step(0.5, front);
    float inTower = smoothstep(tower + aa, tower - aa, up) * step(0.5, tower);

    // Gold on the ledges.
    float ledgeB = smoothstep(lw * 1.1, 0.0, abs(up - back)) * step(0.5, back);
    float ledgeF = smoothstep(lw * 1.1, 0.0, abs(up - front)) * step(0.5, front);
    float ledgeT = smoothstep(lw * 1.3, 0.0, abs(up - tower)) * step(0.5, tower);

    col = over(col, night, inBack * 0.42);
    col = over(col, gold, ledgeB * 0.34 * (1.0 - inFront) * (1.0 - inTower));
    float2 win = float2(floor(px.x / 6.0), floor(up / 9.0));
    float pane = step(0.5, frac(px.x / 6.0)) * step(0.5, frac(up / 9.0));
    float lit = step(0.93, hash2(win + 7.0)) * pane;
    col = over(col, gold, lit * inBack * (1.0 - inFront) * (1.0 - inTower) * 0.32);
    col = over(col, night, inFront * 0.62);
    col = over(col, gold, ledgeF * 0.45 * (1.0 - inTower));
    float litF = step(0.92, hash2(win + 31.0)) * pane;
    col = over(col, gold, litF * inFront * (1.0 - inTower) * 0.45);
    col = over(col, night, inTower * 0.82);
    col = over(col, gold, ledgeT * 0.6);
    float flute = smoothstep(lw * 0.9, 0.0, (0.5 - abs(frac(tw / 12.0) - 0.5)) * 12.0);
    col = over(col, gold, inTower * flute * 0.08 * step(tw, 70.0));

    // Lacquer vignette.
    float2 c = input.texCoord - 0.5;
    c.x *= res.x / res.y;
    col = over(col, night, smoothstep(0.45, 1.15, length(c)) * 0.42);

    return col * opacity;
}
