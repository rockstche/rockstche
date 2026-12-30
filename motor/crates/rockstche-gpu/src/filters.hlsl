// The picture filters of the F10 menu's Improvements tab, over the finished
// SDR picture. `plane`, `stretch` and the constants are planes.rs's.
// The picture's colour there, as the display takes it (a sRGB view reads light).
float3 tap(float2 uv, float2 d) {
    float3 v = plane.SampleLevel(stretch, uv + d, 0).rgb;
    return (flags & 4u) != 0u ? linear_to_srgb(v) : v;
}
float vbright(float3 v) { return dot(v, float3(0.2126, 0.7152, 0.0722)); }
// The brightness of 3 x 3 pixels around `at` (pixels from this one), their mean by four linear taps:
// the one to one and a half pixel dots the title draws its soft parts with (and the upscaler
// leaves some of) are not in it.
float box3(float2 uv, float2 px, float2 at) {
    const float q = 2.0 / 3.0;
    return 0.25 * (vbright(tap(uv, px * (at + float2(-q, -q)))) + vbright(tap(uv, px * (at + float2(q, -q))))
        + vbright(tap(uv, px * (at + float2(-q, q)))) + vbright(tap(uv, px * (at + float2(q, q)))));
}
float hash(float2 p) { return frac(sin(dot(p, float2(12.9898, 78.233))) * 43758.5453); }
// The filters over the finished SDR picture: sharpening by local contrast
// (after AMD FidelityFX CAS, MIT), smoothing of flat gradients (colour
// bands), vibrance (more colour where there is little), an S-curve of
// contrast.
float3 filtered(Corner c, float3 e0) {
    uint w, h;
    plane.GetDimensions(w, h);
    float2 px = 1.0 / float2(w, h);
    float3 e = e0;
    if (clarity > 0.0) {
        float3 a = tap(c.uv, px * float2(-1, -1)), b = tap(c.uv, px * float2(0, -1)), cc = tap(c.uv, px * float2(1, -1));
        float3 d = tap(c.uv, px * float2(-1, 0)), f = tap(c.uv, px * float2(1, 0));
        float3 g = tap(c.uv, px * float2(-1, 1)), hh = tap(c.uv, px * float2(0, 1)), i = tap(c.uv, px * float2(1, 1));
        float3 mn = min(min(min(d, e), min(f, b)), hh);
        mn += min(mn, min(min(a, cc), min(g, i)));
        float3 mx = max(max(max(d, e), max(f, b)), hh);
        mx += max(mx, max(max(a, cc), max(g, i)));
        float3 amp = sqrt(saturate(min(mn, 2.0 - mx) / max(mx, 1e-5)));
        float3 wgt = amp * (-1.0 / lerp(8.0, 5.0, saturate(clarity)));
        // Local contrast alone takes the dots on skin, cloth and the soft edge of a shadow for
        // detail (there the weight is the greatest): flat parts are left, by the boxes around.
        float n0 = box3(c.uv, px, float2(-1.5, 0)), n1 = box3(c.uv, px, float2(1.5, 0));
        float n2 = box3(c.uv, px, float2(0, -1.5)), n3 = box3(c.uv, px, float2(0, 1.5));
        wgt *= smoothstep(0.015, 0.07, max(max(n0, n1), max(n2, n3)) - min(min(n0, n1), min(n2, n3)));
        e = saturate((b * wgt + d * wgt + f * wgt + hh * wgt + e) / (1.0 + 4.0 * wgt));
    }
    if (deband > 0.0) {
        float ang = hash(c.at.xy) * 6.2831853;
        float r = lerp(4.0, 14.0, hash(c.at.xy + 17.0)) * max(float(h) / 1080.0, 0.5);
        float2 o = float2(cos(ang), sin(ang)) * r * px;
        float2 o2 = float2(-o.y, o.x);
        float3 s0 = tap(c.uv, o), s1 = tap(c.uv, -o), s2 = tap(c.uv, o2), s3 = tap(c.uv, -o2);
        float3 diff = max(max(abs(s0 - e0), abs(s1 - e0)), max(abs(s2 - e0), abs(s3 - e0)));
        if (all(diff < 0.012)) {
            e = (s0 + s1 + s2 + s3 + e0) * 0.2;
        }
    }
    if (vibrance != 0.0) {
        float l = dot(e, float3(0.2126, 0.7152, 0.0722));
        float sat = max(e.r, max(e.g, e.b)) - min(e.r, min(e.g, e.b));
        // Not over the bright, nearly white parts (sunlight, sky, lamps):
        // there it would tint white light yellow.
        float hl = saturate((l - 0.55) / 0.3);
        e = saturate(lerp(l.xxx, e, 1.0 + vibrance * (1.0 - sat) * (1.0 - hl)));
    }
    if (contrast != 0.0) {
        // On the brightness only, the colours kept: a curve on each channel
        // pulls them apart (warm light turns yellow).
        float l = dot(e, float3(0.2126, 0.7152, 0.0722));
        float s = lerp(l, l * l * (3.0 - 2.0 * l), contrast);
        e = saturate(e * (s / max(l, 1e-4)));
    }
    if (deband > 0.0) {
        e += (hash(c.at.xy + 3.1) - 0.5) / 255.0;
    }
    return e;
}
// The "Laboratório Visual" (the player's own, calibrated on captures of
// the game): adaptive sharpening that spares flat areas and strong edges,
// a luminance curve (contrast, lifted shadows), selective colour and
// protected highlights. Four neighbours of the current frame only; `k` is
// the strength, 0 to 1. Its weights are the package's: the learned detail
// weight 0.6134 times the lighting profile's 1.25, contrast 0.5391,
// shadows 0.2425, colour gain 0.18 (knee 0.1804, highlights from 0.7686),
// edges: flat 0.01877, from 0.1087 to 0.3762, least gain 0.45.
// The value is the strength plus the profile: (0, 1] that one, (1, 2] the
// lab's "Fotográfico" (fitted on public photographs, checked on another:
// detail 0.9, contrast 0.3774, shadows 0.1645, colour gain 0.24, the rest
// as above, and its colour cube), (2, 3] "Retratos" (the same with the
// portraits' cube), (3, 4] "Somente detalhes" (the learned sharpening
// alone, no curve, colour or edge limits). The cube is looked up by the
// colour as it came, trilinear, and its residual added at the strength.
float3 visual_cube_at(uint which, uint3 p) {
    uint i = p.r + p.g * 16u + p.b * 256u;
    uint4 e = which == 1u ? visual_cube_photo[i >> 2] : visual_cube_portrait[i >> 2];
    uint packed = e[i & 3u];
    return float3(float((packed >> 16) & 255u), float((packed >> 8) & 255u), float(packed & 255u));
}
float3 visual_cube(uint which, float3 original) {
    float3 pos = saturate(original) * 15.0;
    uint3 a = uint3(floor(pos));
    uint3 b = min(a + 1u, uint3(15u, 15u, 15u));
    float3 f = pos - float3(a);
    float3 c00 = lerp(visual_cube_at(which, uint3(a.r, a.g, a.b)), visual_cube_at(which, uint3(b.r, a.g, a.b)), f.r);
    float3 c10 = lerp(visual_cube_at(which, uint3(a.r, b.g, a.b)), visual_cube_at(which, uint3(b.r, b.g, a.b)), f.r);
    float3 c01 = lerp(visual_cube_at(which, uint3(a.r, a.g, b.b)), visual_cube_at(which, uint3(b.r, a.g, b.b)), f.r);
    float3 c11 = lerp(visual_cube_at(which, uint3(a.r, b.g, b.b)), visual_cube_at(which, uint3(b.r, b.g, b.b)), f.r);
    float3 bytes = lerp(lerp(c00, c10, f.g), lerp(c01, c11, f.g), f.b);
    return (bytes - 128.0) / 1024.0;
}
// `raw` is the plane's own colour here, as its neighbours are read: against `color`, which the
// filters before changed, their contrast and colour would count as detail.
float3 visual_lab(Corner c, float3 color, float3 raw, float v) {
    uint profile = min(uint(ceil(v)) - 1u, 3u);
    float k = v - float(profile);
    bool photo = profile == 1u || profile == 2u;
    bool detail_only = profile == 3u;
    float3 original = color;
    float detail_mul = detail_only ? 1.0 : photo ? 0.9 : 1.25;
    float tone_contrast = detail_only ? 0.0 : photo ? 0.3774132 : 0.5391201;
    float tone_shadows = detail_only ? 0.0 : photo ? 0.1644946 : 0.2425394;
    float colour_gain = photo ? 0.24 : 0.18;
    uint w, h;
    plane.GetDimensions(w, h);
    float2 px = 1.0 / float2(w, h);
    float y = vbright(color);
    float left = vbright(tap(c.uv, float2(-px.x, 0))), right = vbright(tap(c.uv, float2(px.x, 0)));
    float above = vbright(tap(c.uv, float2(0, -px.y))), below = vbright(tap(c.uv, float2(0, px.y)));
    // A 3 x 3 box against four taps further out, not the pixel against its four neighbours: that
    // answers the most to dots of one pixel, which are no detail.
    const float t = 5.0 / 3.0;
    float around = 0.25 * (vbright(tap(c.uv, px * float2(-t, -t))) + vbright(tap(c.uv, px * float2(t, -t)))
        + vbright(tap(c.uv, px * float2(-t, t))) + vbright(tap(c.uv, px * float2(t, t))));
    float detail = 0.6133958 * detail_mul * k * 0.4 * (box3(c.uv, px, float2(0, 0)) - around);
    float own = vbright(raw);
    float localHigh = max(own, max(max(left, right), max(above, below)));
    float localLow = min(own, min(min(left, right), min(above, below)));
    float localRange = localHigh - localLow;
    detail *= detail_only ? 1.0 : smoothstep(0.0, 0.0187741, localRange) * lerp(1.0, 0.45, smoothstep(0.1086870, 0.3762416, localRange));
    float delta = detail;
    delta += y * (1.0 - y) * (tone_contrast * k * (2.0 * y - 1.0) + tone_shadows * k * (1.0 - y));
    float high = max(color.r, max(color.g, color.b));
    float low = min(color.r, min(color.g, color.b));
    float highlight = smoothstep(0.7686275, 0.99, high);
    float chroma = colour_gain * k * (1.0 - smoothstep(0.0, 0.1803922, high - low)) * smoothstep(0.06, 0.25, y) * (1.0 - highlight);
    float brightened = high + (high - y) * chroma;
    float darkened = low + (low - y) * chroma;
    if (detail_only) {
        delta = clamp(delta, -0.16, 0.16);
    } else {
        color += (color - y.xxx) * chroma;
        delta = min(delta, 0.0) + max(delta, 0.0) * (1.0 - highlight);
        delta = clamp(clamp(delta, -0.16, 0.16), -darkened, 1.0 - brightened);
    }
    color += delta.xxx;
    if (photo) {
        color = saturate(color + visual_cube(profile, original) * k);
    }
    return saturate(color);
}
// The filters chosen, over `color` as the display takes it.
float3 improved(Corner c, float3 color) {
    bool hdr = (flags & 1u) != 0u;
    float3 raw = tap(c.uv, float2(0, 0));
    if (!hdr && (clarity > 0.0 || deband > 0.0 || vibrance != 0.0 || contrast != 0.0)) {
        color = filtered(c, color);
    }
    if (!hdr && visual > 0.0) {
        color = visual_lab(c, color, raw, visual);
    }
    if (exposure_mul != 1.0) {
        color = hdr ? nits_to_pq(pq_to_nits(color) * exposure_mul)
            : pow(saturate(pow(max(color, 0.0), 2.2) * exposure_mul), 1.0 / 2.2);
    }
    return color;
}
