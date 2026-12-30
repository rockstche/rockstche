float4 correct_scene(Corner c) : SV_Target {
    float4 col = plane.Sample(stretch, c.uv);
    if (reduction > 0.0) {
        bool hdr = (flags & 1u) != 0u;
        bool srgb_view = (flags & 4u) != 0u;
        float3 rgb = hdr ? pq_to_nits(col.rgb) : (srgb_view ? col.rgb : srgb_to_linear(col.rgb));
        // Only neutralise the excess shared by red and green. Limit the
        // blue lift to 30% of its light so saturated yellows stay yellow.
        float lift = reduction * clamp(min(rgb.r, rgb.g) - rgb.b, 0.0, 0.30 * rgb.b);
        // Subtract the added luminance in BT.2020 or BT.709, respectively.
        rgb += lift * (float3(0.0, 0.0, 1.0) - (hdr ? 0.0593 : 0.0722));
        if (lift > 0.0 || srgb_view)
            col.rgb = hdr ? nits_to_pq(rgb) : linear_to_srgb(rgb);
    } else if ((flags & 4u) != 0u) {
        col.rgb = linear_to_srgb(col.rgb);
    }
    col.rgb = improved(c, col.rgb);
    return col;
}
