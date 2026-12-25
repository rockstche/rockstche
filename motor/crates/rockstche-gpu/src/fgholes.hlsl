// Fills the holes AMD's frame interpolation leaves in a generated picture (`fgholes.rs`).
// Light is the green channel: read four pixels at a time, and enough to tell ground from hair.

cbuffer K : register(b0)
{
    uint W, H;
    uint linear_light;  // 1: scRGB values, not display-encoded ones
};

Texture2D<float4> G : register(t0);     // the generated picture as it came
Texture2D<float4> C : register(t1);     // the title's picture after it
RWTexture2D<float4> OUT : register(u0); // the generated picture
SamplerState NEAR : register(s0);

#define THIN 3                          // how far its two sides are at most
#define RIM 4                           // pixels read around a group (THIN, even)
#define SIDE (8 + 2 * RIM)
static const int REACH = 14;            // how far something darker is on every side of it, at most
static const int2 AROUND = int2(10, 6);  // where the title's picture is searched for the same detail
static const int2 WAYS[8] = {
    int2(1, 0), int2(-1, 0), int2(0, 1), int2(0, -1), int2(1, 1), int2(-1, -1), int2(1, -1), int2(-1, 1)
};

// The light of the generated picture in the group and RIM around it.
groupshared float LIGHT[SIDE * SIDE];

float4 shown(float4 l) { return linear_light ? sqrt(max(l, 0.0)) : l; }
// The light below which a pixel is darker than one of light `l`.
float darker(float l) { return min(l * 0.66, l - 12.0 / 255.0); }
float at_g(int2 p) { return shown(G.Load(int3(p, 0)).gggg).x; }
float at_c(int2 p) { return shown(C.Load(int3(p, 0)).gggg).x; }

// Whether the title's picture has at `p` something as thin and about as light as `own`.
bool same(int2 p, float own)
{
    float l = at_c(p);
    if (l < own * 0.8) return false;
    float limit = l * 0.6;
    for (int w = 0; w < 8; w += 2)
    {
        float a = l, b = l;
        for (int k = 1; k <= THIN + 1; k++)
        {
            a = min(a, at_c(p + WAYS[w] * k));
            b = min(b, at_c(p - WAYS[w] * k));
        }
        if (max(a, b) < limit) return true;
    }
    return false;
}

[numthreads(8, 8, 1)]
void fill(uint3 id : SV_DispatchThreadID, uint3 group : SV_GroupID, uint index : SV_GroupIndex)
{
    int2 origin = int2(group.xy) * 8 - RIM;
    int2 q = int2(id.xy & 7) * 2;
    float4 f = shown(G.GatherGreen(NEAR, float2(origin + q + 1) / float2(W, H)));
    int i = q.y * SIDE + q.x;
    LIGHT[i] = f.w;
    LIGHT[i + 1] = f.z;
    LIGHT[i + SIDE] = f.x;
    LIGHT[i + SIDE + 1] = f.y;
    GroupMemoryBarrierWithGroupSync();

    int2 p = int2(id.xy);
    int2 inside = p - origin;
    int here = inside.y * SIDE + inside.x;
    float own = LIGHT[here];
    float limit = darker(own);
    if (limit <= 0 || p.x >= (int)W || p.y >= (int)H) return;
    int w, k;
    // Thin: something darker right at both sides of it, one way or another.
    bool thin = false;
    for (w = 0; w < 8; w += 2)
    {
        int step = WAYS[w].y * SIDE + WAYS[w].x;
        float a = own, b = own;
        for (k = 1; k <= THIN; k++)
        {
            a = min(a, LIGHT[here + step * k]);
            b = min(b, LIGHT[here - step * k]);
        }
        // (Its edge is sharp: a fold's soft light has neighbours like itself.)
        bool sharp = min(LIGHT[here + step], LIGHT[here - step]) < own * 0.8;
        thin = thin || (sharp && max(a, b) < limit);
    }
    if (!thin) return;
    // And no line of the scene: something darker within reach on every side.
    float darkest = own;
    [loop] for (w = 0; w < 8; w++)
    {
        float least = own;
        [loop] for (k = 1; k <= REACH && least >= limit; k++) least = min(least, at_g(p + WAYS[w] * k));
        if (least >= limit) return;
        darkest = min(darkest, least);
    }
    // A small light the title's own picture has nearby is no hole.
    [loop] for (int y = -AROUND.y; y <= AROUND.y; y++)
        [loop] for (int x = -AROUND.x; x <= AROUND.x; x++)
            if (same(p + int2(x, y), own)) return;
    // The colour around the hole: on each side the first pixel past its own rim.
    float past = lerp(darkest, own, 0.25);
    float3 sum = 0;
    float met = 0;
    [loop] for (w = 0; w < 8; w++)
        [loop] for (k = 1; k <= REACH; k++)
        {
            float3 c = G.Load(int3(p + WAYS[w] * k, 0)).rgb;
            if (shown(c.gggg).x <= past) { sum += c; met++; break; }
        }
    if (met > 0) OUT[p] = float4(sum / met, G.Load(int3(p, 0)).a);
}
