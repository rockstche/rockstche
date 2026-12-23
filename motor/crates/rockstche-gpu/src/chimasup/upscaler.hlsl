cbuffer Settings : register(b0) {
    float2 jitter;
    float2 motionScale;
    uint fullChannels;
    uint halfChannels;
    uint resetHistory;
    // The depth's greatest value is the nearest.
    uint depthInverted;
    uint2 Render;
    uint2 Display;
    // The network's grid: a cell is 2x2 render pixels and 3x3 output ones, over the output's edge at most.
    uint2 Cells;
    // Render pixels to a pixel of that grid: 1 where the output is exactly 1.5 times the render.
    float2 gridStep;
    // 0 (off) to 1.
    float sharpness;
};

Texture2D<float4> color : register(t0);
Texture2D<float> depth : register(t1);
Texture2D<float2> motion : register(t2);
RWTexture2D<float4> history : register(u0);
RWTexture2D<float4> outputImage : register(u1);
RWByteAddressBuffer inputTensor : register(u2);
RWByteAddressBuffer skipFull : register(u3);
RWByteAddressBuffer skipHalf : register(u4);
RWByteAddressBuffer shuffleHalf : register(u5);
RWByteAddressBuffer joinHalf : register(u6);
RWByteAddressBuffer shuffleFull : register(u7);
RWByteAddressBuffer joinFull : register(u8);
RWByteAddressBuffer prediction : register(u9);
// 0: this frame's exposure; 4: its ratio to the exposure the history was kept with.
RWByteAddressBuffer exposure : register(u10);
// A render pixel: the greatest nearness in its 3x3 (low half), and where the nearest of
// its 3x3 and of its 5x5 are (a nibble a side, from -2).
RWByteAddressBuffer nearest : register(u11);
// The last frame's: its nearness (low half) and the greatest in its 3x3.
RWByteAddressBuffer before : register(u12);
// An output pixel: the frames its history holds (low byte), and how still it is (next byte).
RWByteAddressBuffer past : register(u13);

float3 tone(float3 x) {
    x = max(x, 0.0) * asfloat(exposure.Load(0));
    return x / (1.0 + x);
}

// The title leaves the exposure to the upscaler, and a dark scene squeezed by
// x/(1+x) alone loses its tones. A power of two takes the scene's power mean
// (1/4) to about 0.18, as in the training; it moves only past 0.75 of a stop,
// so the history is rarely rescaled.
groupshared uint measured;

[numthreads(32, 30, 1)]
void expose(uint3 id : SV_DispatchThreadID, uint index : SV_GroupIndex) {
    float sum = 0.0;
    for (uint y = 0; y < 6; ++y)
        for (uint x = 0; x < 10; ++x) {
            float3 c = color[uint2((id.xy + uint2(x * 32, y * 30) + 0.5) * Render / float2(320, 180))].rgb;
            float light = clamp(dot(c, float3(0.2126, 0.7152, 0.0722)), 0.0, 65504.0);
            sum += isnan(light) ? 0.0 : sqrt(sqrt(light));
        }
    if (index == 0) measured = 0;
    GroupMemoryBarrierWithGroupSync();
    InterlockedAdd(measured, uint(sum * 4096.0 + 0.5));
    GroupMemoryBarrierWithGroupSync();
    if (index != 0) return;
    float mean = float(measured) / (4096.0 * 57600.0);
    float wanted = clamp(log2(0.18 / max(mean * mean * mean * mean, 1e-6)), -6.0, 12.0);
    float before = asfloat(exposure.Load(0));
    float now = exp2(round(wanted));
    if (resetHistory == 0 && before > 0.0 && abs(wanted - log2(before)) < 0.75) now = before;
    exposure.Store2(0, asuint(float2(now, resetHistory == 0 && before > 0.0 ? now / before : 1.0)));
}

// The network's grid keeps 1.5 exactly; the title rounds its render size to
// 16 pixels (2288 to 3440 is 1.5035). A pixel of the grid takes the render
// pixel whose jittered sample falls nearest, and what is left of the distance
// is given to the network as that cell's jitter.
int2 pick(int2 v) {
    int2 at = v;
    [flatten] if (any(gridStep != 1.0)) at = int2(floor((float2(v) + 0.5) * gridStep + jitter));
    return clamp(at, 0, int2(Render) - 1);
}

float2 jitterAt(uint2 v) {
    float2 at = jitter;
    [flatten] if (any(gridStep != 1.0))
        at = clamp(jitter + (float2(v) + 0.5) * gridStep - 0.5 - float2(pick(int2(v))), -0.5, 0.5);
    return at;
}

float2 gridAt(float2 p) {
    return clamp((p + 0.5) * (2.0 / 3.0) - 0.5, 0.0, float2(Cells * 2 - 1));
}

float2 renderAt(float2 p) {
    return clamp((p + 0.5) * float2(Render) / float2(Display) - 0.5, 0.0, float2(Render - 1));
}

float3 toneAt(int2 v) {
    return tone(color[pick(v)].rgb);
}

float3 currentAt(float2 p) {
    float2 at = gridAt(p);
    int2 lo = int2(at);
    int2 hi = min(lo + 1, int2(Cells * 2 - 1));
    float2 w = frac(at);
    return lerp(lerp(toneAt(lo), toneAt(int2(hi.x, lo.y)), w.x),
                lerp(toneAt(int2(lo.x, hi.y)), toneAt(hi), w.x), w.y);
}

// The least and the most of each channel in the render's 3x3 around an output
// pixel, blended between the four nearest as the colour is.
void aroundAt(float2 p, out float3 least, out float3 most) {
    float2 at = gridAt(p);
    int2 lo = int2(at), last = int2(Cells * 2 - 1);
    float2 w = frac(at);
    float3 lows[4], highs[4];
    [unroll] for (uint i = 0; i < 4; ++i) { lows[i] = 1.0; highs[i] = 0.0; }
    [unroll] for (int y = 0; y < 4; ++y)
        [unroll] for (int x = 0; x < 4; ++x) {
            float3 c = toneAt(clamp(lo + int2(x, y) - 1, 0, last));
            [unroll] for (int k = 0; k < 4; ++k) {
                int cx = k % 2, cy = k / 2;
                if (x >= cx && x < cx + 3 && y >= cy && y < cy + 3) {
                    lows[k] = min(lows[k], c);
                    highs[k] = max(highs[k], c);
                }
            }
        }
    least = lerp(lerp(lows[0], lows[1], w.x), lerp(lows[2], lows[3], w.x), w.y);
    most = lerp(lerp(highs[0], highs[1], w.x), lerp(highs[2], highs[3], w.x), w.y);
}

float3 linearAt(float2 p) {
    float2 at = renderAt(p);
    int2 lo = int2(at);
    int2 hi = min(lo + 1, int2(Render - 1));
    float2 w = frac(at);
    return max(lerp(lerp(color[lo].rgb, color[int2(hi.x, lo.y)].rgb, w.x),
                    lerp(color[int2(lo.x, hi.y)].rgb, color[hi].rgb, w.x), w.y), 0.0);
}

float3 historyAt(int2 p) {
    float3 value;
    [branch] if (resetHistory != 0) value = currentAt(float2(p));
    else {
        // The kept x/(1+x), taken to this frame's exposure.
        value = history[p].rgb;
        float ratio = asfloat(exposure.Load(4));
        value = value * ratio / (1.0 - value + value * ratio);
    }
    return value;
}

// The square root of what grows as things come nearer: a half float keeps the far ones apart.
float nearness(int2 at) {
    float d = saturate(depth[at]);
    return sqrt(depthInverted != 0 ? d : 1.0 - d);
}

uint renderIndex(int2 at) {
    return (uint(at.y) * Render.x + uint(at.x)) * 4;
}

[numthreads(8, 8, 1)]
void findNearest(uint3 id : SV_DispatchThreadID) {
    int2 p = id.xy;
    if (any(id.xy >= Render)) return;
    float close = -1.0, wide = -1.0;
    int2 closeAt = 0, wideAt = 0;
    [unroll] for (int y = -2; y <= 2; ++y)
        [unroll] for (int x = -2; x <= 2; ++x) {
            float n = nearness(clamp(p + int2(x, y), 0, int2(Render) - 1));
            if (n > wide) { wide = n; wideAt = int2(x, y); }
            if (abs(x) <= 1 && abs(y) <= 1 && n > close) { close = n; closeAt = int2(x, y); }
        }
    uint2 a = uint2(closeAt + 2), b = uint2(wideAt + 2);
    nearest.Store(renderIndex(p), f32tof16(close) | (a.x << 16) | (a.y << 20) | (b.x << 24) | (b.y << 28));
}

[numthreads(8, 8, 1)]
void keepNearest(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= Render)) return;
    uint at = renderIndex(id.xy);
    before.Store(at, f32tof16(nearness(id.xy)) | (nearest.Load(at) << 16));
}

float2 motionOf(int2 at) {
    float2 mv = motion[clamp(at, 0, int2(Render) - 1)] * motionScale * float2(Display) / float2(Render);
    return any(isnan(mv)) || any(isinf(mv)) ? 0.0 : mv;
}

bool nearer(float a, float b) {
    return a > b * 1.049 + 0.001;
}

// The history's pixel there, by a Catmull-Rom that does not leave what is
// around it: a bilinear read every frame blurs what moves.
float3 historyAtPoint(float2 at) {
    int2 lo = int2(floor(at)), last = int2(Display) - 1;
    float2 f = at - float2(lo);
    float2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f)), w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    float2 w2 = f * (0.5 + f * (2.0 - 1.5 * f)), w3 = f * f * (-0.5 + 0.5 * f);
#define KEPT(x, y) history[clamp(lo + int2(x, y), 0, last)].rgb
    float3 a = KEPT(0, 0), b = KEPT(1, 0), c = KEPT(0, 1), d = KEPT(1, 1);
    float3 least = min(min(a, b), min(c, d)), most = max(max(a, b), max(c, d));
    float3 sum = (a * w1.x + b * w2.x) * w1.y + (c * w1.x + d * w2.x) * w2.y;
    // The four corners weigh next to nothing: the eight at the sides make up for them.
    sum += (KEPT(-1, 0) * w1.y + KEPT(-1, 1) * w2.y) * w0.x + (KEPT(2, 0) * w1.y + KEPT(2, 1) * w2.y) * w3.x;
    sum += (KEPT(0, -1) * w1.x + KEPT(1, -1) * w2.x) * w0.y + (KEPT(0, 2) * w1.x + KEPT(1, 2) * w2.x) * w3.y;
    sum /= 1.0 - (w0.x + w3.x) * (w0.y + w3.y);
    float3 value = clamp(sum, least, most);
    float ratio = asfloat(exposure.Load(4));
    return value * ratio / (1.0 - value + value * ratio);
}

// What the history has for an output pixel. The motion is that of the nearest
// surface around it, so an outline moves whole; where the ground was behind
// something the frame before, or takes a motion not its own beside an outline,
// there is no history: this frame's colour stands in and its age starts again.
float3 warpedAt(uint2 p) {
    int2 at = min(int2((float2(p) + 0.5) * float2(Render) / float2(Display)), int2(Render) - 1);
    uint found = nearest.Load(renderIndex(at));
    float close = f16tof32(found & 0xffff);
    float2 move = motionOf(at + int2((found >> 16) & 15, (found >> 20) & 15) - 2);
    float2 from = float2(p) - move;
    bool fresh = resetHistory != 0 || any(from < -0.5) || any(from > float2(Display) - 0.5);
    from = clamp(from, 0.0, float2(Display) - 1.0);
    if (!fresh) {
        int2 lo = int2(floor(renderAt(from)));
        float was = 0.0, around = 0.0;
        [unroll] for (int i = 0; i < 4; ++i) {
            uint kept = before.Load(renderIndex(min(lo + int2(i & 1, i >> 1), int2(Render) - 1)));
            was = max(was, f16tof32(kept & 0xffff));
            around = max(around, f16tof32(kept >> 16));
        }
        fresh = nearer(was, close);
        // Beside an outline only: elsewhere these reads are for nothing.
        [branch] if (!fresh && (nearer(around, close) || nearer(close, nearness(at)))) {
            float2 wide = motionOf(at + int2((found >> 24) & 15, found >> 28) - 2);
            fresh = (nearer(around, close) && length(wide - move) > 0.3)
                || (nearer(close, nearness(at)) && length(motionOf(at) - move) > 0.3);
        }
    }
    float3 value;
    float age = 0.0;
    [branch] if (fresh) value = currentAt(float2(p));
    else {
        value = historyAtPoint(from);
        age = min(history[int2(from + 0.5)].a + 1.0, 30.0);
    }
    if (all(p < Display))
        past.Store((p.y * Display.x + p.x) * 4, uint(age + 0.5) | (uint(saturate(1.0 - length(move) * 2.0) * 255.0 + 0.5) << 8));
    return value;
}

uint indexOf(uint c, uint2 p, uint2 size) {
    return (c * size.y + p.y) * size.x + p.x;
}

float readHalf(RWByteAddressBuffer buffer, uint index) {
    uint pair = buffer.Load((index >> 1) * 4);
    return f16tof32((pair >> ((index & 1) * 16)) & 0xffff);
}

void writePair(RWByteAddressBuffer buffer, uint index, float a, float b) {
    buffer.Store(index * 2, f32tof16(a) | (f32tof16(b) << 16));
}

float colorDepthAt(uint c, uint2 cell) {
    uint sub = c % 4;
    int2 p = pick(int2(cell * 2 + uint2(sub % 2, sub / 2)));
    float value;
    [branch] if (c >= 12) value = saturate(depth[p]);
    else value = tone(color[p].rgb)[c / 4];
    return value;
}

// Pair adjacent x positions to avoid racing writes to a packed FP16 word.
[numthreads(8, 8, 1)]
void prepare(uint3 id : SV_DispatchThreadID) {
    uint2 a = uint2(id.x * 2, id.y);
    if (any(a >= Cells)) return;
    uint2 b = a + uint2(1, 0);
    if (id.z < 16) {
        writePair(inputTensor, indexOf(id.z, a, Cells), colorDepthAt(id.z, a), colorDepthAt(id.z, b));
    } else if (id.z < 25) {
        uint n = id.z - 16;
        uint2 sub = uint2(n % 3, n / 3);
        float3 pa = warpedAt(a * 3 + sub);
        float3 pb = warpedAt(b * 3 + sub);
        [unroll] for (uint c = 0; c < 3; ++c)
            writePair(inputTensor, indexOf(id.z + c * 9, a, Cells), pa[c], pb[c]);
    } else {
        uint axis = min(id.z - 25, 1);
        writePair(inputTensor, indexOf(id.z + 18, a, Cells), jitterAt(a * 2)[axis], jitterAt(b * 2)[axis]);
    }
}

float joinedAt(RWByteAddressBuffer skip, RWByteAddressBuffer shuffled, uint c, uint2 p, uint2 size, uint channels) {
    float value;
    [branch] if (c < channels) value = readHalf(skip, indexOf(c, p, size));
    else {
        uint sub = (p.y % 2) * 2 + p.x % 2;
        value = readHalf(shuffled, indexOf((c - channels) * 4 + sub, p / 2, size / 2));
    }
    return value;
}

[numthreads(8, 8, 1)]
void stitchHalf(uint3 id : SV_DispatchThreadID) {
    uint2 size = Cells / 2;
    uint2 a = uint2(id.x * 2, id.y), b = a + uint2(1, 0);
    if (any(a >= size)) return;
    writePair(joinHalf, indexOf(id.z, a, size),
        joinedAt(skipHalf, shuffleHalf, id.z, a, size, halfChannels),
        joinedAt(skipHalf, shuffleHalf, id.z, b, size, halfChannels));
}

[numthreads(8, 8, 1)]
void stitchFull(uint3 id : SV_DispatchThreadID) {
    uint2 a = uint2(id.x * 2, id.y), b = a + uint2(1, 0);
    if (any(a >= Cells)) return;
    writePair(joinFull, indexOf(id.z, a, Cells),
        joinedAt(skipFull, shuffleFull, id.z, a, Cells, fullChannels),
        joinedAt(skipFull, shuffleFull, id.z, b, Cells, fullChannels));
}

[numthreads(8, 8, 1)]
void compose(uint3 id : SV_DispatchThreadID) {
    uint2 p = id.xy;
    if (any(p >= Display)) return;
    uint2 cell = p / 3;
    uint sub = (p.y % 3) * 3 + p.x % 3;
    float3 next = currentAt(float2(p));
    float3 warped;
    [unroll] for (uint c = 0; c < 3; ++c) {
        uint channel = c * 9 + sub;
        next[c] = saturate(next[c] + readHalf(prediction, indexOf(channel, cell, Cells)));
        warped[c] = readHalf(inputTensor, indexOf(16 + channel, cell, Cells));
    }
    float weight = rcp(1.0 + exp(-readHalf(prediction, indexOf(27 + sub, cell, Cells))));
    float3 value = lerp(next, warped, weight);
    // Leaves against the sky flickered: the network's answer swings with the
    // jitter. It stays within what the render shows around it (or the history held).
    float3 least, most;
    aroundAt(float2(p), least, most);
    value = min(max(value, min(least, warped)), max(most, warped));
    // Without a history of some frames the network draws dots: until then, the plain mean of the frames.
    uint kept = past.Load((p.y * Display.x + p.x) * 4);
    float age = float(kept & 255);
    float3 mean = clamp(warped, least, most);
    mean += (currentAt(float2(p)) - mean) * max(rcp(age + 1.0), 0.1);
    value = lerp(mean, value, saturate((age - 1.0) / 6.0));
    // What stands still and agrees with its history moves half of the way a frame.
    if (age >= 12.0 && all(warped >= least - 0.02) && all(warped <= most + 0.02))
        value = warped + (value - warped) * (1.0 - 0.5 * float((kept >> 8) & 255) / 255.0);
    history[p] = float4(value, age);
}

float3 keptAt(int2 p) {
    return history[clamp(p, 0, int2(Display) - 1)].rgb;
}

// The picture out of the history, sharpened (the history itself is not, or it would grow).
[numthreads(8, 8, 1)]
void finish(uint3 id : SV_DispatchThreadID) {
    uint2 p = id.xy;
    if (any(p >= Display)) return;
    float3 value = keptAt(p);
    if (sharpness > 0.0) {
        float3 a = keptAt(int2(p) + int2(0, -1)), b = keptAt(int2(p) + int2(-1, 0));
        float3 c = keptAt(int2(p) + int2(1, 0)), d = keptAt(int2(p) + int2(0, 1));
        float3 least = min(min(a, b), min(c, d)), most = max(max(a, b), max(c, d));
        // As much as the neighbours allow without leaving 0 to 1, a fifth at most.
        float3 room = min(least / (4.0 * most + 1e-5), (1.0 - most) / (4.0 - 4.0 * least + 1e-5));
        float lobe = clamp(min(room.r, min(room.g, room.b)), 0.0, 0.1875) * exp2(sharpness - 1.0);
        value = (value - lobe * (a + b + c + d)) / (1.0 - 4.0 * lobe);
    }
    value = clamp(value, 0.0, 0.999);
    float3 result = value / (1.0 - value) / asfloat(exposure.Load(0));
    // Lamps and the sun pass what x/(1+x) can hold: near its end the title's own light goes through.
    float3 bright = smoothstep(0.98, 0.998, value);
    if (any(bright > 0.0)) result = lerp(result, max(result, linearAt(float2(p))), bright);
    outputImage[p] = float4(result, 1.0);
}
