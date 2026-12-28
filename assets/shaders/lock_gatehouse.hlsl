// SPDX-License-Identifier: GPL-3.0-or-later
// The gatehouse of the "Portcullis" lock screen
// (modules/lock/themes/siege/SiegeSurface.qml), over the desktop at night:
// ashlar jambs and a lintel framing the gate, iron sconces for the torches,
// and in the opening the portcullis, a lattice of oak beams with iron
// plates bolted over the crossings and iron-shod spikes along its foot,
// running in grooves cut in the jambs. The torches and the moon light it.
// `frame` brings the stonework in from the edges, `drop` lets the
// portcullis down (0: up out of sight; 1: down), `lift` winches it back up
// by so many pixels. Clear between the beams; premultiplied. All sizes are
// design pixels times `uiScale`.
// Ported to HLSL Shader Model 5.0 for Direct3D 11 (quickshell-win).

cbuffer Uniforms : register(b0)
{
    float4 stoneColor;
    float4 oakColor;
    float4 ironColor;
    float4 fireColor;
    float4 moonColor;
    float2 torchA;     // px, the top of each sconce
    float2 torchB;
    float itemWidth;
    float itemHeight;
    float uiScale;
    float frame;
    float drop;
    float lift;        // px
    float light;
    float reach;       // px
    float opacity;
    float _pad0;
    float _pad1;
    float _pad2;
};

struct PSInput
{
    float4 pos : SV_POSITION;
    float2 uv : TEXCOORD0;
};

float glsl_mod(float x, float y)
{
    return x - y * floor(x / y);
}

float hash(float2 p)
{
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float vnoise(float2 p)
{
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(hash(i), hash(i + float2(1.0, 0.0)), u.x),
                lerp(hash(i + float2(0.0, 1.0)), hash(i + float2(1.0, 1.0)), u.x), u.y);
}

// Coverage of the interval |d| < h, antialiased.
float cover(float d, float h)
{
    return 1.0 - smoothstep(h - 0.75, h + 0.75, abs(d));
}

// Warm light from the torches at `px`.
float torchlight(float2 px)
{
    float safeReach = max(reach, 1e-4);
    float da = length(px - torchA) / safeReach;
    float db = length(px - torchB) / safeReach;
    return exp(-(da * da)) + exp(-(db * db));
}

// Ashlar: courses of dressed blocks of uneven length with mortar between,
// weathered and sooted; `sp` in the stone's own frame.
float3 ashlar(float2 sp, float s)
{
    float rowH = 58.0 * s;
    float row = floor(sp.y / rowH);
    float bw = 168.0 * s;
    float bx = sp.x / bw + (glsl_mod(row, 2.0) * 0.5 + hash(float2(row, 3.0)) * 0.3);
    float2 cell = float2(floor(bx), row);
    float fx = frac(bx);
    // Some blocks are cut in two, off-centre.
    float cut = 0.35 + 0.3 * hash(cell + 9.1);
    bool split = hash(cell + 4.2) > 0.55;
    float2 id = cell * 2.0 + (split && fx > cut ? float2(1.0, 0.0) : float2(0.0, 0.0));
    float left = split && fx > cut ? cut : 0.0;
    float right = split && fx <= cut ? cut : 1.0;
    float2 f = float2((fx - left) * bw, frac(sp.y / rowH) * rowH);
    float wBlock = (right - left) * bw;
    float edge = min(min(f.x, wBlock - f.x), min(f.y, rowH - f.y));
    float3 col = stoneColor.rgb * (0.62 + 0.32 * hash(id));
    // Weathering: blotches, grit, and the odd chipped arris.
    col *= 0.8 + 0.3 * vnoise(sp / (22.0 * s) + id) + 0.1 * vnoise(sp / (3.0 * s));
    col *= 1.0 - 0.14 * smoothstep(0.62, 0.8, vnoise(sp / (9.0 * s) + id * 3.0));
    // Each face catches light along its top, and falls into shadow below.
    col *= 1.0 + 0.12 * (1.0 - smoothstep(0.0, 6.0 * s, f.y)) - 0.22 * (1.0 - smoothstep(0.0, 7.0 * s, rowH - f.y));
    float mortar = 1.0 - smoothstep(1.2 * s, 3.4 * s, edge + (vnoise(sp / (4.0 * s)) - 0.5) * 2.0 * s);
    return lerp(col, col * 0.22, mortar);
}

float4 PSMain(PSInput input) : SV_TARGET
{
    float2 res = float2(itemWidth, itemHeight);
    float2 px = input.uv * res;
    float s = uiScale;
    float W = res.x;
    float H = res.y;

    float J = 112.0 * s;
    float L = 104.0 * s;
    float slideX = (1.0 - frame) * (J + 30.0 * s);
    float slideY = (1.0 - frame) * (L + 30.0 * s);
    float warm = torchlight(px) * light;
    float3 fire = fireColor.rgb;
    float3 moon = moonColor.rgb;

    float3 col = float3(0.0, 0.0, 0.0);
    float a = 0.0;

    // The portcullis
    float P = 136.0 * s;
    float VW = 30.0 * s;
    float HH = 24.0 * s;
    float SPIKE = 48.0 * s;
    // The foot beam's centre line.
    float yb = lerp(-SPIKE - HH - 20.0 * s, H - 14.0 * s, clamp(drop, 0.0, 1.2)) - lift;
    float gx = px.x - W * 0.5;
    float cx = gx - P * floor(gx / P + 0.5);
    float colId = floor(gx / P + 0.5);
    float ry = yb - px.y;
    float cy = ry - P * floor(ry / P + 0.5);
    float rowId = floor(ry / P + 0.5);
    // It runs in the grooves, a little way into each jamb.
    float inside = step(J - 16.0 * s, px.x) * step(px.x, W - J + 16.0 * s);
    float below = px.y - (yb + HH * 0.5);
    float spikeT = clamp(below / SPIKE, 0.0, 1.0);
    float halfV = VW * 0.5 * (below > 0.0 ? 1.0 - spikeT : 1.0);
    float vbeam = cover(cx, halfV) * step(px.y, yb + HH * 0.5 + SPIKE) * inside;
    float hbeam = cover(cy, HH * 0.5) * step(-HH * 0.5 - 1.0, ry) * inside;
    float grille = max(vbeam, hbeam);
    if (grille > 0.0)
    {
        // Oak: grain along each beam, rounded across it.
        float3 oak = oakColor.rgb;
        float3 v = oak * (0.8 + 0.3 * vnoise(float2(cx / (5.0 * s), px.y / (60.0 * s)) + colId * 7.1))
                       * (0.72 + 0.34 * cos(cx / max(halfV, 1.0) * 1.2));
        float3 h = oak * (0.78 + 0.3 * vnoise(float2(px.x / (60.0 * s), cy / (4.0 * s)) + rowId * 3.3))
                       * (0.72 + 0.3 * cos(cy / (HH * 0.5) * 1.2));
        // The uprights stand in front: the rails behind them fall into
        // their shadow near them, and catch the moon along their tops.
        h *= 0.5 + 0.5 * smoothstep(VW * 0.5, VW * 0.5 + 12.0 * s, abs(cx));
        h += moon * 0.12 * (1.0 - smoothstep(0.0, 4.0 * s, HH * 0.5 - cy));
        float3 wood = lerp(h, v, vbeam);
        // Iron-shod spikes.
        float shod = step(0.0, below) * vbeam;
        float3 iron = ironColor.rgb * (0.8 + 0.5 * cos(cx / max(halfV, 1.0) * 1.3));
        wood = lerp(wood, iron, shod);
        // An iron plate bolted over each crossing.
        float2 q = float2(cx, cy);
        float plate = cover(q.x, 21.0 * s) * cover(q.y, 19.0 * s) * step(-HH * 0.5, ry);
        float3 plateCol = ironColor.rgb * (0.85 + 0.25 * vnoise(px / (6.0 * s)));
        plateCol *= 1.0 + 0.25 * (1.0 - smoothstep(0.0, 3.0 * s, 19.0 * s + q.y));
        float2 bq = abs(q) - float2(13.0 * s, 11.0 * s);
        float bolt = 1.0 - smoothstep(2.6 * s, 3.6 * s, length(bq));
        plateCol = lerp(plateCol, ironColor.rgb * 2.2, bolt * 0.7);
        wood = lerp(wood, plateCol, plate * inside);
        // Light: dim moonlight, the torches warm up what's near them.
        wood *= 0.55;
        wood += wood * fire * warm * 1.6;
        col = wood;
        a = grille;
    }

    // The stonework
    float leftJ = 1.0 - smoothstep(J - slideX - 0.75, J - slideX + 0.75, px.x);
    float rightJ = smoothstep(W - J + slideX - 0.75, W - J + slideX + 0.75, px.x);
    float lintel = 1.0 - smoothstep(L - slideY - 0.75, L - slideY + 0.75, px.y);
    float stone = max(max(leftJ, rightJ), lintel);
    if (stone > 0.0)
    {
        float2 sp = lintel >= max(leftJ, rightJ) ? float2(px.x, px.y + slideY) : float2(px.x + (px.x < W * 0.5 ? slideX : -slideX), px.y);
        float3 st = ashlar(sp, s);
        // The inner faces fall into shadow; the grooves are dark slots.
        float toOpenX = px.x < W * 0.5 ? (J - slideX) - px.x : px.x - (W - J + slideX);
        float toOpenY = (L - slideY) - px.y;
        float inner = lintel >= max(leftJ, rightJ) ? toOpenY : toOpenX;
        st *= 0.55 + 0.45 * smoothstep(0.0, 22.0 * s, inner);
        float groove = (1.0 - lintel) * cover(toOpenX - 9.0 * s, 5.0 * s);
        st = lerp(st, float3(0.02, 0.02, 0.02), groove * 0.85);
        // Moonlit and sooted, darker towards the top; the torches warm what
        // is near them.
        st *= lerp(float3(0.34, 0.34, 0.34), moon * 0.4, 0.5) * (0.85 + 0.15 * smoothstep(0.0, H * 0.6, px.y));
        st += st * fire * warm * 2.2;
        col = lerp(col, st, stone);
        a = max(a, stone);
    }

    // The sconces
    for (int i = 0; i < 2; i++)
    {
        float2 t = (i == 0) ? torchA : torchB;
        float2 q = px - t;
        // A cup of iron, a band round it, and the bracket down to the wall.
        float cupHalf = lerp(15.0, 8.0, clamp(q.y / (26.0 * s), 0.0, 1.0)) * s;
        float cup = cover(q.x, cupHalf) * step(0.0, q.y) * step(q.y, 26.0 * s);
        float stem = cover(q.x, 3.5 * s) * step(26.0 * s, q.y) * step(q.y, 64.0 * s);
        float foot = cover(q.x, 10.0 * s) * cover(q.y - 66.0 * s, 4.0 * s);
        float ironMask = max(max(cup, stem), foot) * stone;
        float3 ic = ironColor.rgb * (0.55 + 0.5 * (1.0 - smoothstep(0.0, cupHalf, abs(q.x + 3.0 * s))));
        ic += ic * fire * 0.9 * light;
        col = lerp(col, ic, ironMask);
    }

    return float4(col * a, a) * opacity;
}
