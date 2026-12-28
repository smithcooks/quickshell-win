// SPDX-License-Identifier: GPL-3.0-or-later
// Wallpaper change, one look per desktop theme (`mode`):
//   0 grow   - a soft circle grows from the centre (the plain rice)
//   1 tiles  - square tiles flip in along a diagonal wave (HUD)
//   2 scan   - a bright scanline wipes down the screen (Mainframe)
//   3 warp   - an iris opens with a glowing rim while the new image settles
//              from a slight zoom (Astral)
//   4 fade   - a slow crossfade (Still)
//   5 ink    - the new image bleeds in along fbm ink edges (Cave Abode)
//   6 glitch - blocks of the new image cut in at random moments, torn
//              sideways and split into red and blue as they switch (Neon Noir)
//   7 fusuma - the old image slides away left like a painted sliding door,
//              wooden stile and round pull included (Wabi-sabi)
//   8 fan    - the new image fans open ray by ray from the middle of the
//              bottom edge, gold along the rays' edges (Art Deco)
//   9 glass  - leaded panes turn over one at a time, each flashing with
//              coloured light, the lead showing while it happens (Cathedral)
//  10 press  - six columns set top to bottom one after another, each
//              front a band of growing halftone dots, rules between them
//              (Broadsheet)
//  11 dust   - a dust storm blows through from the left: the old picture
//              is lost in it, the new one clears behind (Wasteland)
//  12 rule   - an astrolabe's rule sweeps round from noon, the new picture
//              behind its edge, a graduated limb showing as it turns
//              (Observatory)
//  13 tide   - the tide comes in: the new picture rises from the bottom
//              under a rippling waterline, swimming as it settles, bubbles
//              on the way (Abyss)
//  14 lotus  - a lotus opens from the middle: the new picture inside two
//              rings of pointed petals that grow and turn a little as they
//              unfold, gold along their edges (Devaloka)
//  15 fire   - the old picture burns away from the bottom up: a ragged
//              front of glowing embers eats into it, scorching it brown
//              ahead of the flames, sparks going up (Siege)
//  16 slash  - a katana cuts the old picture from the top right to the
//              bottom left in one white-hot stroke; the two halves slide
//              apart along the cut and fall away, a spray of blood off the
//              blade, and the new picture is behind them (Sekiro)
//  17 smoke  - black smoke curls in over the old picture and swallows it,
//              and the new one comes out of it as it thins, the witchfire
//              burning along the edge where it clears (Grimoire)
// Only drawn while a transition runs; the wallpaper is a plain Image otherwise.
// Either side may be transparent (see the end).

cbuffer Uniforms : register(b0)
{
    float4 edgeColor;  // opaque accent for rims and scan lines
    // Visible part of each texture (offset.xy, size.zw in texture UV): the
    // images are loaded to cover the screen and cropped, so sampling the
    // whole texture would squash the picture during the transition.
    float4 fromRect;
    float4 toRect;
    float progress;    // 0..1
    float mode;
    float aspect;      // width / height
    float opacity;
};

Texture2D fromTex : register(t0);
Texture2D toTex : register(t1);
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

float fbm(float2 p)
{
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 5; i++)
    {
        v += a * noise(p);
        p = p * 2.03 + float2(17.3, 9.1);
        a *= 0.5;
    }
    return v;
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 uv = input.texCoord;
    float2 duvdx = ddx(uv);
    float2 duvdy = ddy(uv);

    float p = clamp(progress, 0.0, 1.0);
    int modeInt = (int)(mode + 0.5);
    float2 c = (uv - 0.5) * float2(aspect, 1.0);
    float maxR = 0.5 * sqrt(aspect * aspect + 1.0);

    float2 toUv = uv;
    if (modeInt == 3)
    {
        toUv = (uv - 0.5) * (1.0 - 0.12 * (1.0 - p)) + 0.5;
    }

    float4 a = fromTex.SampleGrad(linearSampler, fromRect.xy + uv * fromRect.zw, duvdx * fromRect.zw, duvdy * fromRect.zw);
    float4 b = toTex.SampleGrad(linearSampler, toRect.xy + toUv * toRect.zw, duvdx * toRect.zw, duvdy * toRect.zw);
    float3 edge = float3(0.0, 0.0, 0.0);
    // A veil laid over the result (rgb, amount): Wasteland's dust.
    float4 veil = float4(0.0, 0.0, 0.0, 0.0);
    float m;

    if (modeInt == 1)
    {
        float2 grid = float2(18.0 * aspect / 1.6, 18.0);
        float2 cell = floor(uv * grid);
        float delay = (cell.x / grid.x + cell.y / grid.y) * 0.5;
        float t = clamp((p * 1.6 - delay * 0.6 - hash(cell) * 0.1) / 0.45, 0.0, 1.0);
        float2 f = abs(frac(uv * grid) - 0.5);
        float inside = step(max(f.x, f.y), t * 0.5);
        m = inside;
        float rim = inside * (1.0 - step(max(f.x, f.y), t * 0.5 - 0.06)) * step(t, 0.999);
        edge = edgeColor.rgb * rim * 0.8;
    }
    else if (modeInt == 2)
    {
        float linePos = p * 1.08 - 0.04;
        m = step(uv.y, linePos);
        float glow = exp(-abs(uv.y - linePos) * 90.0) * step(p, 0.999);
        edge = edgeColor.rgb * glow * 0.9;
        m *= 0.9 + 0.1 * step(1.0, glsl_mod(input.position.y, 2.0) + p * 2.0);
    }
    else if (modeInt == 3)
    {
        float r = p * maxR * 1.05;
        float d = length(c);
        m = smoothstep(r, r - 0.03, d);
        edge = edgeColor.rgb * exp(-abs(d - r) * 40.0) * step(p, 0.999) * 0.9;
    }
    else if (modeInt == 4)
    {
        m = smoothstep(0.0, 1.0, p);
    }
    else if (modeInt == 5)
    {
        float n = fbm(uv * float2(3.0 * aspect, 3.0));
        float front = p * 1.3 - 0.15;
        m = smoothstep(n - 0.06, n + 0.02, front);
        float band = smoothstep(n - 0.14, n - 0.04, front) * (1.0 - m);
        a.rgb *= 1.0 - band * 0.85;
    }
    else if (modeInt == 6)
    {
        float2 block = float2(floor(uv.x * 7.0), floor(uv.y * 28.0));
        float at = 0.06 + 0.78 * hash(block * float2(0.37, 1.0));
        float spike = exp(-abs(p - at) * 22.0) * step(p, 0.999);
        float tear = (hash(float2(block.y, 7.0)) - 0.5) * 0.14 * spike;
        float2 suv = float2(frac(uv.x + tear), uv.y);
        float split = 0.014 * spike;
        a = fromTex.SampleGrad(linearSampler, fromRect.xy + suv * fromRect.zw, duvdx * fromRect.zw, duvdy * fromRect.zw);
        b = toTex.SampleGrad(linearSampler, toRect.xy + suv * toRect.zw, duvdx * toRect.zw, duvdy * toRect.zw);
        b.r = toTex.SampleGrad(linearSampler, toRect.xy + float2(frac(suv.x + split), suv.y) * toRect.zw, duvdx * toRect.zw, duvdy * toRect.zw).r;
        b.b = toTex.SampleGrad(linearSampler, toRect.xy + float2(frac(suv.x - split), suv.y) * toRect.zw, duvdx * toRect.zw, duvdy * toRect.zw).b;
        m = step(at, p);
        edge = edgeColor.rgb * spike * 0.3 * step(0.55, hash(block + 3.0));
    }
    else if (modeInt == 7)
    {
        // The door's right edge, from just off the right of the screen to
        // just off the left.
        float door = 1.012 - p * 1.06;
        float px = 1.0 / 1080.0;
        m = step(door, uv.x);
        float2 suv = float2(uv.x + (1.012 - door), uv.y);
        a = fromTex.SampleGrad(linearSampler, fromRect.xy + clamp(suv, 0.0, 1.0) * fromRect.zw, duvdx * fromRect.zw, duvdy * fromRect.zw);
        // The door's shadow on what it uncovers.
        b.rgb *= 1.0 - (1.0 - smoothstep(0.0, 0.05, uv.x - door)) * m * 0.4;
        // Lacquered wooden stile along its edge, with a highlight.
        float x = (door - uv.x) * aspect;
        float stile = step(0.0, x) * step(x, 12.0 * px);
        float3 wood = lerp(float3(0.16, 0.1, 0.07), float3(0.34, 0.22, 0.14), smoothstep(12.0 * px, 3.0 * px, x));
        a.rgb = lerp(a.rgb, wood, stile);
        // Round recessed pull (hikite) near the edge, halfway down, with a gilt rim.
        float d = length(float2(x - 34.0 * px, (uv.y - 0.5)));
        a.rgb = lerp(a.rgb, float3(0.08, 0.06, 0.05), smoothstep(13.0 * px, 11.0 * px, d));
        a.rgb = lerp(a.rgb, float3(0.78, 0.62, 0.32), smoothstep(2.0 * px, 0.0, abs(d - 13.0 * px)));
    }
    else if (modeInt == 8)
    {
        // Rays from just below the middle of the bottom edge; every other
        // ray a beat behind, the outer ones last, each opening from its
        // centre line.
        float2 d = (uv - float2(0.5, 1.02)) * float2(aspect, 1.0);
        float ang = (d.x == 0.0 && d.y == 0.0) ? 0.0 : atan2(d.x, -d.y);
        float n = 18.0;
        float slot = (ang / 3.14159265 + 0.5) * n;
        float ray = floor(slot);
        float f = abs(frac(slot) - 0.5) * 2.0;
        float delay = glsl_mod(ray, 2.0) * 0.16 + abs(ray + 0.5 - n * 0.5) / n * 0.3;
        float t = clamp((p * 1.55 - delay) / 0.95, 0.0, 1.0);
        float open = step(f, t);
        m = max(open, step(0.999, p));
        float rimW = 0.02 + 0.5 / max(1.0, length(d) * 900.0 / n);
        float rim = open * (1.0 - step(f, t - rimW)) * step(t, 0.999) * step(0.001, t);
        edge = edgeColor.rgb * rim * 0.95;
    }
    else if (modeInt == 9)
    {
        // Voronoi panes, each turning over at its own moment.
        float2 g = uv * float2(aspect, 1.0) * 7.0;
        float2 cell = floor(g);
        float2 f = frac(g);
        float d1 = 8.0;
        float d2 = 8.0;
        float2 best = float2(0.0, 0.0);
        for (int j = -1; j <= 1; j++)
        {
            for (int i = -1; i <= 1; i++)
            {
                float2 o = float2((float)i, (float)j);
                float2 pt = o + float2(hash(cell + o), hash(cell + o + 17.0)) * 0.9 + 0.05;
                float dd = length(pt - f);
                if (dd < d1)
                {
                    d2 = d1;
                    d1 = dd;
                    best = cell + o;
                }
                else if (dd < d2)
                {
                    d2 = dd;
                }
            }
        }
        float at = 0.08 + 0.78 * hash(best * 1.37 + 3.0);
        m = smoothstep(at - 0.035, at + 0.035, p);
        float flash = exp(-abs(p - at) * 13.0) * step(p, 0.999);
        float3 tint = lerp(edgeColor.rgb, float3(1.0, 0.78, 0.36), step(0.5, hash(best + 9.0)));
        edge = tint * flash * 0.4;
        float lead = smoothstep(0.07, 0.025, d2 - d1) * sin(p * 3.14159265);
        a.rgb *= 1.0 - lead * 0.85;
        b.rgb *= 1.0 - lead * 0.85;
        edge *= 1.0 - lead;
    }
    else if (modeInt == 10)
    {
        // Six columns, set one after another from the left.
        float cols = 6.0;
        float col = floor(uv.x * cols);
        float t = clamp((p - col / cols * 0.6) / 0.4, 0.0, 1.0);
        float front = t * 1.12;
        float band = 0.09;
        // Behind the front the page is printed; in the band the dots grow.
        float2 q = input.position.xy / 7.0;
        float dotR = length(frac(q) - 0.5);
        float grown = clamp((front - uv.y) / band, 0.0, 1.0);
        m = uv.y < front - band ? 1.0 : (uv.y > front ? 0.0 : step(dotR, grown * 0.72));
        m = max(m, step(0.999, p));
        // Column rules while the page is being set.
        float gutter = abs(frac(uv.x * cols + 0.5) - 0.5) / cols * aspect;
        float ruleMask = smoothstep(0.0012, 0.0, gutter) * sin(p * 3.14159265);
        a.rgb *= 1.0 - ruleMask * 0.7;
        b.rgb *= 1.0 - ruleMask * 0.7;
    }
    else if (modeInt == 11)
    {
        // The storm front, ragged and churning.
        float n = fbm(uv * float2(3.0 * aspect, 3.0) + float2(-p * 1.6, p * 0.3));
        float front = p * 1.7 - 0.35;
        float x = uv.x + (n - 0.5) * 0.4;
        m = smoothstep(front + 0.04, front - 0.16, x);
        float dustArg = (x - front) / 0.2;
        float dust = exp(-(dustArg * dustArg)) * step(p, 0.999);
        veil = float4(float3(0.76, 0.6, 0.42) * (0.75 + 0.4 * n), dust * 0.9);
    }
    else if (modeInt == 12)
    {
        // Clockwise from twelve o'clock, round the middle of the screen.
        const float TAU = 6.2831853;
        float rawAng = (c.x == 0.0 && c.y == 0.0) ? 0.0 : atan2(c.x, -c.y);
        float aAng = glsl_mod(rawAng, TAU);
        float front = p * TAU * 1.04;
        float d = length(c);
        m = max(1.0 - smoothstep(front - 0.008, front + 0.008, aAng), step(0.999, p));
        // The rule's edge, bright; the limb's degrees while it turns.
        float running = step(0.001, p) * step(p, 0.999);
        float ruleLine = exp(-abs(aAng - front) * max(d, 0.02) * 420.0) * running;
        float limb = exp(-abs(d - 0.45) * 700.0) + exp(-abs(d - 0.47) * 900.0) * 0.6;
        float ticks = step(0.82, frac(aAng / TAU * 72.0)) * step(abs(d - 0.435), 0.012);
        float bold = step(0.9, frac(aAng / TAU * 12.0 + 0.05)) * step(abs(d - 0.43), 0.02);
        float scale = (limb * 0.5 + max(ticks * 0.4, bold * 0.6)) * sin(p * 3.14159265);
        edge = edgeColor.rgb * (ruleLine * 1.1 + scale);
    }
    else if (modeInt == 13)
    {
        float level = 1.08 - p * 1.16;
        float surf = level + 0.014 * sin(uv.x * 19.0 + p * 14.0) + 0.007 * sin(uv.x * 47.0 - p * 23.0);
        m = max(smoothstep(surf - 0.002, surf + 0.002, uv.y), step(0.999, p));
        // Under the surface the new picture swims as it settles.
        float2 ruv = uv + float2(sin(uv.y * 40.0 + p * 20.0), cos(uv.x * 30.0 + p * 15.0)) * 0.004 * (1.0 - p);
        b = toTex.SampleGrad(linearSampler, toRect.xy + clamp(ruv, 0.0, 1.0) * toRect.zw, duvdx * toRect.zw, duvdy * toRect.zw);
        float below = step(surf, uv.y);
        b.rgb *= 1.0 - 0.28 * exp(-(uv.y - surf) * 16.0) * below * (1.0 - p);
        float lineMask = exp(-abs(uv.y - surf) * 260.0) * step(p, 0.999);
        // Bubbles just under the waterline.
        float2 g = float2(uv.x * aspect, uv.y) * 38.0 + float2(0.0, p * 10.0);
        float bub = step(0.9, hash(floor(g))) * smoothstep(0.3, 0.18, length(frac(g) - 0.5)) * smoothstep(0.16, 0.0, uv.y - surf) * below;
        edge = lerp(edgeColor.rgb, float3(0.9, 1.0, 1.0), 0.5) * (lineMask * 0.85 + bub * 0.3);
    }
    else if (modeInt == 14)
    {
        // Two rings of eight petals, each a pointed arch standing on the
        // circle where its neighbours meet, the back ring turned half a
        // petal and a little taller: their outline is how far the flower
        // has opened at this angle.
        const float TAU = 6.2831853;
        float d = length(c);
        float aAng = ((c.x == 0.0 && c.y == 0.0) ? 0.0 : atan2(c.x, -c.y)) + p * 0.5;
        float R = p * maxR * 1.25;
        float r0 = R * 0.52;
        float slot = TAU / 8.0;
        float w = 3.14159265 * r0 / 8.0;
        float h = R - r0;
        float xf = abs(frac(aAng / slot + 0.5) - 0.5) * slot * r0;
        float xb = abs(frac(aAng / slot) - 0.5) * slot * r0;
        float rcf = (w * w + h * h) / max(2.0 * w, 1e-5);
        float hb = h * 1.12;
        float rcb = (w * w + hb * hb) / max(2.0 * w, 1e-5);
        float dxF = xf + rcf - w;
        float dxB = xb + rcb - w;
        float front = r0 + sqrt(max(0.0, rcf * rcf - dxF * dxF));
        float back = r0 + sqrt(max(0.0, rcb * rcb - dxB * dxB));
        float edgeR = max(front, back);
        m = max(smoothstep(edgeR + 0.004, edgeR - 0.004, d), step(0.999, p));
        float running = step(0.001, p) * step(p, 0.999);
        float rim = exp(-abs(d - edgeR) * 300.0) * running;
        // The front petals' edges where they lie over the back ones.
        float over = exp(-abs(d - front) * 380.0) * step(d, back) * running * 0.6;
        edge = edgeColor.rgb * (rim * 1.05 + over);
        // A warm light at the heart of the flower as it opens.
        edge += edgeColor.rgb * exp(-d * 7.0) * sin(p * 3.14159265) * 0.25;
    }
    else if (modeInt == 15)
    {
        // How soon each point burns: the bottom first, the front ragged
        // with licks of flame that run on ahead.
        float2 q = float2(uv.x * aspect, uv.y);
        float lick = fbm(q * 3.0 + float2(0.0, 1.7)) * 0.55 + fbm(q * 9.0) * 0.18;
        float key = (1.0 - uv.y) * 0.78 + lick;
        float t = p * 1.24 + 0.12;
        float dd = key - t;
        m = max(smoothstep(0.004, -0.004, dd), step(0.999, p));
        float running = step(0.001, p) * step(p, 0.999);
        // Scorched brown ahead of the flames, black just before them.
        float scorch = smoothstep(0.1, 0.0, dd) * step(0.0, dd) * running;
        a.rgb = lerp(a.rgb, a.rgb * float3(0.45, 0.3, 0.18), scorch * 0.7);
        a.rgb *= 1.0 - smoothstep(0.03, 0.0, dd) * step(0.0, dd) * 0.85 * running;
        // The burning edge, and sparks rising off it.
        float glow = exp(-abs(dd) * 90.0) * running;
        float3 flame = lerp(float3(1.0, 0.36, 0.06), float3(1.0, 0.82, 0.42), exp(-abs(dd) * 260.0));
        edge = flame * glow * 1.3;
        float2 g = float2(uv.x * aspect, uv.y) * 42.0 + float2(0.0, p * 18.0);
        float spark = step(0.93, hash(floor(g))) * smoothstep(0.24, 0.08, length(frac(g) - 0.5));
        edge += float3(1.0, 0.6, 0.2) * spark * smoothstep(0.16, 0.02, dd) * step(0.0, dd) * running;
    }
    else if (modeInt == 16)
    {
        // The cut runs from the top right to the bottom left.
        float2 dir = normalize(float2(-aspect, 0.72));
        float2 nrm = float2(dir.y, -dir.x);
        float half_len = 0.5 * sqrt(aspect * aspect + 0.52);
        float sd = dot(c, nrm);
        float along = dot(c, dir);
        float running = step(0.001, p) * step(p, 0.999);
        // The stroke: drawn along the cut in the first moment.
        float sweep = smoothstep(0.0, 0.17, p);
        float reached = smoothstep(0.01, -0.01, along - (-half_len + sweep * 2.0 * half_len));
        float fadeLine = 1.0 - smoothstep(0.2, 0.42, p);
        float streak = (exp(-abs(sd) * 1400.0) + exp(-abs(sd) * 140.0) * 0.4) * reached * fadeLine * running;
        // Then the halves part: each slides away along the cut, one each
        // way, and drifts off it; they fade as they go.
        float open = smoothstep(0.14, 1.0, p);
        open = open * open * (3.0 - 2.0 * open);
        float shift = open * 0.62;
        float gap = open * 0.16;
        float side = sd >= 0.0 ? 1.0 : -1.0;
        float2 src = c - side * (dir * shift + nrm * gap * 0.5);
        float onSide = step(0.0, side * dot(src, nrm));
        float2 srcUv = src / float2(aspect, 1.0) + 0.5;
        float inside = step(0.0, srcUv.x) * step(srcUv.x, 1.0) * step(0.0, srcUv.y) * step(srcUv.y, 1.0);
        float piece = onSide * inside * (1.0 - smoothstep(0.7, 1.0, p));
        a = fromTex.SampleGrad(linearSampler, fromRect.xy + clamp(srcUv, 0.0, 1.0) * fromRect.zw, duvdx * fromRect.zw, duvdy * fromRect.zw);
        a.rgb *= 1.0 - 0.3 * open;
        m = 1.0 - piece;
        // The cut faces of the halves catch the light.
        float face = exp(-abs(dot(src, nrm)) * 500.0) * piece * running;
        edge = float3(1.0, 0.96, 0.9) * streak * 1.6 + edgeColor.rgb * exp(-abs(sd) * 60.0) * streak * 0.5
             + lerp(float3(1.0, 1.0, 1.0), edgeColor.rgb, 0.5) * face * 0.7;
        // Blood off the blade: drops flung out from the cut, falling.
        float spray = smoothstep(0.08, 0.5, p);
        float2 g = float2(along * 64.0, (sd - side * spray * 0.05) * 64.0 + p * 6.0);
        float2 id = floor(g);
        float keep = step(hash(id + 3.1), 0.16) * reached;
        float band = 0.015 + 0.13 * spray;
        float near = 1.0 - smoothstep(band * 0.4, band, abs(sd));
        float dropMask = smoothstep(0.32, 0.12, length(frac(g) - 0.5 - (float2(hash(id + 1.7), hash(id + 6.3)) - 0.5) * 0.4));
        float blood = dropMask * keep * near * (1.0 - smoothstep(0.55, 0.9, p)) * running;
        veil = float4(edgeColor.rgb * 0.62, blood * 0.9);
    }
    else if (modeInt == 17)
    {
        // The smoke: domain-warped fbm, curling as it comes; it thickens
        // over the old picture ahead of the front and clears behind it.
        float2 q = float2(uv.x * aspect, uv.y) * 2.4;
        float2 warp = float2(fbm(q + float2(0.0, p * 1.5)), fbm(q + float2(5.2, 1.3) - float2(p * 1.2, 0.0)));
        float n = fbm(q + warp * 1.6);
        // From the edges in, so the middle clears last.
        n = n * 0.75 + (1.0 - smoothstep(0.0, maxR, length(c))) * 0.3;
        float running = step(0.001, p) * step(p, 0.999);
        float front = p * 1.45 - 0.25;
        float thick = smoothstep(front + 0.3, front + 0.02, n) * running;
        m = smoothstep(front - 0.02, front - 0.1, n);
        a.rgb = lerp(a.rgb, float3(0.03, 0.025, 0.03), thick * 0.92);
        b.rgb = lerp(b.rgb, float3(0.03, 0.025, 0.03), smoothstep(front - 0.22, front - 0.05, n) * 0.85 * running);
        float rim = exp(-abs(n - (front - 0.06)) * 55.0) * running;
        float rim2 = rim * rim;
        float rim6 = rim2 * rim2 * rim2;
        edge = edgeColor.rgb * rim * 1.3 + float3(1.0, 0.9, 0.75) * rim6 * 0.6;
    }
    else
    {
        float r = p * maxR * 1.05;
        m = smoothstep(r, r - 0.04, length(c));
    }

    // Premultiplied: a see-through side stays see-through, its rims and veils
    // glowing over it; two pictures are opaque as ever.
    float alpha = lerp(a.a, b.a, m);
    float3 col = lerp(a.rgb, b.rgb, m) + edge;
    col = lerp(col, veil.rgb, veil.a);
    alpha = lerp(alpha, 1.0, veil.a);
    return float4(col, alpha) * opacity;
}
