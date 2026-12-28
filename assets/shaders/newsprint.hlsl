// SPDX-License-Identifier: GPL-3.0-or-later
// Broadsheet: a sheet of newsprint (under-print pass 0 and over-print pass 1).
// Pass 0: grey-cream stock, formation, loose fibres, shives & specks, mirrored
// back page showing through, aged edges, snipped/torn perimeter, and shadow.
// Pass 1: ink starvation, pinholes, creases, sheet lighting, curl, and tape.

cbuffer Uniforms : register(b0)
{
    float4 paper;
    float4 shade;      // what age turns it towards
    float4 ink;        // the back page's
    float4 torn;       // left, top, right, bottom: 0 cut .. 1 torn
    float itemWidth;
    float itemHeight;
    float bleed;
    float renderPass;  // 0 under the print, 1 over it
    float seed;
    float age;         // 0..1
    float show;        // the back page showing through, 0..1
    float foldX;       // crease down the sheet, fraction across (< 0: none)
    float foldY;       // crease across the sheet, fraction down
    float lift;        // how far a corner curls up, 0..1
    float liftCorner;  // 0 TL, 1 TR, 2 BR, 3 BL
    float wobble;      // how far a snip strays, px
    float skew;        // how far a cut's ends stray from square, px
    float shadow;      // 0..1
    float tape;        // 0 none, 1 top edge, 2 both top corners, 3 TL, 4 TR
    float opacity;
};

struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

static const float PI = 3.14159265;

// Hashes without sine (Dave Hoskins).
float h1(float n)
{
    float p = frac((n + seed * 13.7) * 0.1031);
    p *= p + 33.33;
    p *= p + p;
    return frac(p);
}

float h2(float2 q)
{
    float3 p3 = frac((q.xyx + seed * float3(37.1, 17.3, 37.1)) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

float n1(float x)
{
    float i = floor(x);
    float f = frac(x);
    return lerp(h1(i), h1(i + 1.0), f * f * (3.0 - 2.0 * f));
}

float noise(float2 p)
{
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(h2(i), h2(i + float2(1.0, 0.0)), u.x),
                lerp(h2(i + float2(0.0, 1.0)), h2(i + float2(1.0, 1.0)), u.x), u.y);
}

float fbm(float2 p)
{
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 4; i++)
    {
        v += a * noise(p);
        p = p * 2.03 + float2(13.1, 7.7);
        a *= 0.5;
    }
    return v / 0.9375;
}

float edgeAt(float e, float t, float len, float tr)
{
    float s = e * 37.3 + 11.0;
    float a = h1(s + 0.1) - 0.5;
    float b = h1(s + 0.2) - 0.5;
    float o = lerp(a, b, clamp(t / max(len, 1.0), 0.0, 1.0)) * 2.0 * skew;
    float k = t / 70.0 + h1(s + 0.3) * 7.0;
    float i = floor(k);
    o += lerp(h1(s + i * 1.7) - 0.5, h1(s + i * 1.7 + 1.7) - 0.5, frac(k)) * 2.0 * wobble;
    if (tr > 0.0)
    {
        float u = t + s * 13.0;
        o += tr * ((n1(u / 43.0) - 0.5) * 7.0 + (n1(u / 8.5 + 3.0) - 0.5) * 3.2
                 + (n1(u / 2.1 + 7.0) - 0.5) * 1.5 - 2.6);
    }
    return o;
}

float sheetDist(float2 p, float2 S)
{
    float dl = -edgeAt(0.0, p.y, S.y, torn.x) - p.x;
    float dt = -edgeAt(1.0, p.x, S.x, torn.y) - p.y;
    float dr = p.x - S.x - edgeAt(2.0, p.y, S.y, torn.z);
    float db = p.y - S.y - edgeAt(3.0, p.x, S.x, torn.w);
    float2 q = float2(max(dl, dr), max(dt, db));
    return length(max(q, float2(0.0, 0.0))) + min(max(q.x, q.y), 0.0);
}

float tornNear(float2 p, float2 S)
{
    float w = 0.0;
    if (torn.x > 0.0)
        w = max(w, torn.x * exp(-max(p.x + edgeAt(0.0, p.y, S.y, torn.x), 0.0) / 1.6));
    if (torn.y > 0.0)
        w = max(w, torn.y * exp(-max(p.y + edgeAt(1.0, p.x, S.x, torn.y), 0.0) / 1.6));
    if (torn.z > 0.0)
        w = max(w, torn.z * exp(-max(S.x + edgeAt(2.0, p.y, S.y, torn.z) - p.x, 0.0) / 1.6));
    if (torn.w > 0.0)
        w = max(w, torn.w * exp(-max(S.y + edgeAt(3.0, p.x, S.x, torn.w) - p.y, 0.0) / 1.6));
    return w;
}

float liftAt(float2 p, float2 S)
{
    if (lift <= 0.0)
        return 0.0;
    int c = (int)(liftCorner + 0.5);
    float2 corner = float2(c == 1 || c == 2 ? S.x : 0.0, c >= 2 ? S.y : 0.0);
    float r = clamp(min(S.x, S.y) * 0.8, 46.0, 200.0);
    float k = clamp(1.0 - length(p - corner) / r, 0.0, 1.0);
    return lift * k * k;
}

float fibres(float2 p)
{
    float f = 0.0;
    float2 cell = floor(p / 16.0);
    for (int j = -1; j <= 1; j++)
    {
        for (int i = -1; i <= 1; i++)
        {
            float2 c = cell + float2((float)i, (float)j);
            float h = h2(c + 0.37);
            if (h < 0.5)
                continue;
            float2 o = (c + float2(h2(c + 4.1), h2(c + 5.3))) * 16.0;
            float ang = h2(c + 8.3) * PI;
            float2 dir = float2(cos(ang), sin(ang));
            float len = lerp(1.5, 6.0, h2(c + 2.2));
            float2 q = p - o;
            float t = clamp(dot(q, dir), -len, len);
            float w = smoothstep(0.9, 0.2, length(q - dir * t));
            f += w * (h > 0.92 ? -0.6 : 1.0) * lerp(0.02, 0.055, h2(c + 6.6));
        }
    }
    return f;
}

float4 specks(float2 p)
{
    float4 r = float4(0.0, 0.0, 0.0, 0.0);
    float2 cell = floor(p / 58.0);
    for (int j = -1; j <= 1; j++)
    {
        for (int i = -1; i <= 1; i++)
        {
            float2 c = cell + float2((float)i, (float)j);
            float h = h2(c + 12.7);
            float2 o = (c + float2(h2(c + 1.9), h2(c + 3.7))) * 58.0;
            float2 q = p - o;
            if (h > 0.92)
            {
                float ang = h2(c + 9.1) * PI;
                float2 dir = float2(cos(ang), sin(ang));
                float len = lerp(1.0, 3.0, h2(c + 7.3));
                float t = clamp(dot(q, dir), -len, len);
                float w = smoothstep(1.0, 0.3, length(q - dir * t));
                r = max(r, float4(0.45, 0.36, 0.25, w * 0.32));
            }
            else if (h < 0.3)
            {
                float rad = lerp(0.45, 1.0, h2(c + 2.8));
                float w = smoothstep(rad + 0.5, rad - 0.3, length(q));
                r = max(r, float4(0.16, 0.15, 0.14, w * lerp(0.25, 0.6, h2(c + 4.4))));
            }
        }
    }
    return r;
}

float backPage(float2 p, float2 S)
{
    float2 q = float2(S.x - p.x, p.y) + float2(h1(41.0) * 300.0, h1(42.0) * 600.0);
    float colW = 166.0;
    float gut = 13.0;
    float colIdx = floor(q.x / (colW + gut));
    float x = q.x - colIdx * (colW + gut);
    float edge = smoothstep(-2.0, 2.5, x) * smoothstep(colW + 2.0, colW - 2.5, x);
    if (edge <= 0.0)
        return 0.0;
    float story = frac(q.y / 610.0 + h1(colIdx + 50.0));
    if (h1(colIdx + 60.0) > 0.62 && story > 0.1 && story < 0.42)
    {
        float m = fbm(q / 28.0 + colIdx) * 0.8 + 0.2;
        float fr = smoothstep(0.1, 0.115, story) * smoothstep(0.42, 0.405, story);
        return m * fr * edge * 0.75;
    }
    bool head = story < 0.07;
    float lead = head ? 24.0 : 12.6;
    float lineIdx = floor(q.y / lead);
    float y = q.y - lineIdx * lead;
    float band = head ? smoothstep(2.0, 8.5, y) * smoothstep(22.0, 15.5, y)
                      : smoothstep(1.0, 5.5, y) * smoothstep(11.5, 7.0, y);
    float cw = head ? 58.0 : 30.0;
    float wx = x + h2(float2(colIdx, lineIdx)) * 40.0;
    float wi = floor(wx / cw);
    float wf = frac(wx / cw);
    float fill = lerp(0.7, 0.94, h2(float2(wi, lineIdx + colIdx * 97.0)));
    float word = smoothstep(0.0, 0.16, wf) * smoothstep(fill, fill - 0.16, wf);
    word *= 0.55 + 0.45 * noise(float2(wx / (head ? 3.2 : 2.4), lineIdx * 3.7));
    float last = h2(float2(lineIdx * 3.1, colIdx + 2.0));
    float stop = last > 0.86 ? lerp(0.25, 0.85, h2(float2(lineIdx, colIdx + 5.0))) * colW : colW + 3.0;
    word *= smoothstep(stop + 2.0, stop - 2.0, x);
    word *= (story > 0.085 || head) ? 1.0 : 0.0;
    return band * word * edge * (head ? 1.0 : 0.7);
}

float3 paperAt(float2 p, float2 S, float d)
{
    float3 c = paper.rgb;
    float f = (fbm(p / 22.0) - 0.5) * 0.08 + (fbm(p / 90.0 + 17.0) - 0.5) * 0.06;
    f += (h2(floor(p)) - 0.5) * 0.03;
    c *= 1.0 + f;
    c *= 1.0 - fibres(p);

    c = lerp(c, ink.rgb, backPage(p, S) * (0.03 + 0.04 * fbm(p / 75.0 + 30.0)) * show);

    float4 sp = specks(p);
    c = lerp(c, sp.rgb, sp.a);

    float inside = max(-d, 0.0);
    float ag = exp(-inside / 4.0) * 0.55 + exp(-inside / 30.0) * 0.2 + exp(-inside / 160.0) * 0.12;
    ag += smoothstep(0.62, 0.86, fbm(p / 130.0 + 40.0)) * 0.22;
    c = lerp(c, shade.rgb, clamp(ag * age, 0.0, 1.0));

    float tw = tornNear(p, S);
    c = lerp(c, float3(0.965, 0.955, 0.93), tw * (0.55 + 0.45 * noise(p / 1.7)));
    return c;
}

float creaseLight(float u)
{
    float s = -sign(u) * (0.04 * exp(-abs(u) / 34.0) + 0.018 * exp(-abs(u) / 200.0));
    s -= 0.13 * exp(-abs(u + 0.3) / 0.8);
    s += 0.09 * exp(-abs(u - 1.5) / 1.0);
    return s;
}

float4 tapeAt(float2 p, float2 S)
{
    int n = (int)(tape + 0.5);
    if (n == 0)
        return float4(0.0, 0.0, 0.0, 0.0);
    float4 acc = float4(0.0, 0.0, 0.0, 0.0);
    for (int i = 0; i < 2; i++)
    {
        float fi = (float)i;
        float2 c;
        float ang;
        float2 size;
        if (n == 1)
        {
            if (i > 0)
                break;
            c = float2(S.x * (0.5 + (h1(71.0) - 0.5) * 0.36), 1.5);
            ang = (h1(72.0) - 0.5) * 0.14;
            size = float2(min(84.0, S.x * 0.4), 22.0);
        }
        else
        {
            bool right = n == 4 || (n == 2 && i == 1);
            if (n != 2 && i > 0)
                break;
            c = float2(right ? S.x - 8.0 : 8.0, 7.0);
            ang = (right ? 0.76 : -0.76) + (h1(73.0 + fi) - 0.5) * 0.22;
            size = float2(58.0, 19.0);
        }
        float2 q = p - c;
        q = float2(cos(ang) * q.x + sin(ang) * q.y, -sin(ang) * q.x + cos(ang) * q.y);
        float teeth = abs(frac(q.y / 2.6 + h1(74.0 + fi)) - 0.5) * 1.8;
        float ex = size.x * 0.5 - teeth - abs(q.x);
        float ey = size.y * 0.5 - abs(q.y);
        float cover = clamp(min(ex, ey) + 0.5, 0.0, 1.0);
        if (cover <= 0.0)
            continue;
        float al = 0.34 + (noise(q / 7.0 + fi * 9.0) - 0.5) * 0.1;
        float rim = exp(-max(ey, 0.0) / 1.0) * 0.26 + exp(-max(ex, 0.0) / 0.9) * 0.14;
        float sheenArg = (q.y + size.y * 0.2) / 2.6;
        float sheen = exp(-(sheenArg * sheenArg)) * (0.5 + 0.5 * noise(float2(q.x / 9.0, fi)));
        float3 col = lerp(float3(0.83, 0.72, 0.47), float3(0.6, 0.5, 0.33), rim / max(al + rim, 0.001));
        col = lerp(col, float3(1.0, 0.98, 0.92), sheen * 0.85);
        al = clamp(al + rim + sheen * 0.2, 0.0, 0.75) * cover;
        float4 t = float4(col * al, al);
        acc = t + acc * (1.0 - t.a);
    }
    return acc;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 full = float2(itemWidth, itemHeight);
    float2 S = full - 2.0 * bleed;
    float2 p = input.texCoord * full - bleed;
    float d = sheetDist(p, S);
    float L = liftAt(p, S);
    float cover = clamp(0.5 - d, 0.0, 1.0);

    if (renderPass < 0.5)
    {
        float sa = 0.0;
        if (cover < 1.0 && shadow > 0.0)
        {
            float2 off = lerp(float2(0.7, 1.4), float2(3.2, 4.8), L);
            float blur = lerp(2.4, 8.5, L);
            float ds = sheetDist(p - off, S);
            sa = (1.0 - smoothstep(-blur * 0.5, blur, ds)) * lerp(0.36, 0.26, L);
            sa = max(sa, exp(-max(d, 0.0) / 0.8) * 0.3 * (1.0 - L));
            sa *= shadow;
        }
        if (cover <= 0.0)
        {
            return float4(0.0, 0.0, 0.0, sa) * opacity;
        }
        float3 c = paperAt(p, S, d);
        return float4(c * cover, cover + sa * (1.0 - cover)) * opacity;
    }

    float4 o = float4(0.0, 0.0, 0.0, 0.0);
    if (cover > 0.0)
    {
        float v = smoothstep(0.5, 0.9, fbm(p / 14.0 + 9.0)) * 0.11;
        v += step(0.988, h2(floor(p) + 5.5)) * 0.42;
        v += step(0.9975, h2(floor(p / 2.0) + 2.5)) * 0.32;
        v += h2(floor(p) + 8.8) * 0.05;

        float s = 0.028 * (0.5 - (p.x / S.x * 0.4 + p.y / S.y * 0.6));
        s += (fbm(p / 170.0 + 21.0) - 0.5) * 0.06;

        if (foldY >= 0.0)
        {
            float u = p.y - foldY * S.y - (p.x - S.x * 0.5) * (h1(81.0) - 0.5) * 0.02;
            s += creaseLight(u);
            v += exp(-abs(u) / 0.7) * 0.5 * smoothstep(0.35, 0.6, n1(p.x / 3.5 + 3.0));
        }
        if (foldX >= 0.0)
        {
            float u = p.x - foldX * S.x - (p.y - S.y * 0.5) * (h1(82.0) - 0.5) * 0.02;
            s += creaseLight(u);
            v += exp(-abs(u) / 0.7) * 0.5 * smoothstep(0.35, 0.6, n1(p.y / 3.5 + 9.0));
        }

        s -= 0.085 * (L > 0.0 ? pow(abs(L), 1.4) : 0.0);
        float sheenArg = (L / max(lift, 0.001) - 0.22) / 0.09;
        s += 0.03 * exp(-(sheenArg * sheenArg)) * step(0.001, L);

        v = clamp(v, 0.0, 0.8);
        float k = clamp(abs(s), 0.0, 0.5);
        float3 lc = s > 0.0 ? float3(1.0, 1.0, 1.0) : float3(0.0, 0.0, 0.0);
        o = float4(lc * k + paper.rgb * v * (1.0 - k), 1.0 - (1.0 - v) * (1.0 - k)) * cover;
    }
    float4 t = tapeAt(p, S);
    return (t + o * (1.0 - t.a)) * opacity;
}
