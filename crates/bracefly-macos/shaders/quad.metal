// Draws the quads of a frame: one instance per quad, four vertices per instance
// made from the vertex id, positions in physical pixels. A quad with an atlas
// rectangle of width zero is a filled rectangle, and one with a width below
// zero shows a part of a rectangle with round corners, whose numbers the module
// render::shape of the core packs. Any other quad is a glyph whose coverage
// comes from the one-channel glyph atlas, or, with a negative height, one whose
// colours come from the second atlas. The same program as shaders/quad.hlsl of
// bracefly-windows. The editor carries it as it stands here, and macOS compiles
// it at the start.

#include <metal_stdlib>
using namespace metal;

struct Quad
{
    float4 rect;   // left, top, width, height in pixels
    float4 color;  // straight alpha
    float4 atlas;  // left, top, width, height in texels
};

struct Pixel
{
    float4 position [[position]];
    float4 color;
    float2 texel;           // of a SHAPED one: from its middle
    float kind [[flat]];    // one of the four below
    float2 extent [[flat]]; // half the size of a SHAPED one
    float3 shape [[flat]];  // its radius, shadow and line
};

constant float FILLED = 0.0;
constant float COVERED = 1.0;
constant float COLORED = 2.0;
constant float SHAPED = 3.0;

// How the numbers of a shape are packed.
constant float BIAS = 512.0;
constant float STEP = 1024.0;

vertex Pixel vs_main(uint vertex_id [[vertex_id]],
                     uint instance_id [[instance_id]],
                     const device Quad *quads [[buffer(0)]],
                     constant float2 &viewport_size [[buffer(1)]])
{
    Quad quad = quads[instance_id];
    float2 corner = float2(vertex_id & 1, vertex_id >> 1);
    float2 pixel = quad.rect.xy + corner * quad.rect.zw;
    Pixel output;
    output.position = float4(pixel / viewport_size * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    output.color = quad.color;
    output.texel = quad.atlas.xy + corner * abs(quad.atlas.zw);
    output.kind = quad.atlas.z == 0.0 ? FILLED : quad.atlas.w < 0.0 ? COLORED : COVERED;
    output.extent = float2(0.0);
    output.shape = float3(0.0);
    if (quad.atlas.z < 0.0)
    {
        // How far inside the edges of the shape lie: left and top, then right
        // and bottom.
        float2 second = floor(quad.atlas.xy / STEP);
        float2 low = quad.rect.xy + quad.atlas.xy - STEP * second - BIAS;
        float2 high = quad.rect.xy + quad.rect.zw - second + BIAS;
        float corners = -quad.atlas.z - 1.0;
        float shadow = floor(corners / STEP);
        output.kind = SHAPED;
        output.texel = pixel - (low + high) / 2.0;
        output.extent = (high - low) / 2.0;
        output.shape = float3(corners - STEP * shadow, shadow, quad.atlas.w);
    }
    return output;
}

// How much of the pixel a shape covers.
static float shaped(float2 from_middle, float2 extent, float radius, float shadow, float line_width)
{
    float2 corner = abs(from_middle) - extent + radius;
    float away = length(max(corner, 0.0)) + min(max(corner.x, corner.y), 0.0) - radius;
    if (shadow > 0.0)
    {
        return smoothstep(0.0, 1.0, 0.5 - away / (2.0 * shadow));
    }
    float inside = saturate(0.5 - away);
    if (line_width < 0.0)
    {
        return 1.0 - inside;
    }
    return line_width > 0.0 ? inside - saturate(0.5 - away - line_width) : inside;
}

fragment float4 ps_main(Pixel input [[stage_in]],
                        texture2d<float, access::read> glyph_atlas [[texture(0)]],
                        texture2d<float, access::read> color_atlas [[texture(1)]])
{
    if (input.kind == COLORED)
    {
        return color_atlas.read(uint2(input.texel)) * float4(1.0, 1.0, 1.0, input.color.a);
    }
    float coverage = 1.0;
    if (input.kind == COVERED)
    {
        coverage = glyph_atlas.read(uint2(input.texel)).r;
    }
    else if (input.kind == SHAPED)
    {
        coverage = shaped(input.texel, input.extent, input.shape.x, input.shape.y, input.shape.z);
    }
    return float4(input.color.rgb, input.color.a * coverage);
}
