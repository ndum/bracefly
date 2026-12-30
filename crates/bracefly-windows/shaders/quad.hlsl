// Draws the quads of a frame: one instance per quad, four vertices per instance
// made from SV_VertexID, positions in physical pixels. A quad with an atlas
// rectangle of width zero is a filled rectangle, and one with a width below
// zero shows a part of a rectangle with round corners, whose numbers the module
// render::shape of the core packs. Any other quad is a glyph whose coverage
// comes from the one-channel glyph atlas, or, with a negative height, one whose
// colours come from the second atlas. Compiled by fxc in build.rs at build
// time, shader model 4.0.

cbuffer Viewport : register(b0)
{
    float2 viewport_size;
    float2 unused;
};

struct Instance
{
    float4 rect : RECT;      // left, top, width, height in pixels
    float4 color : COLOR;    // straight alpha
    float4 atlas : ATLAS;    // left, top, width, height in texels
};

struct Pixel
{
    float4 position : SV_Position;
    float4 color : COLOR;
    float2 texel : TEXCOORD0;               // of a SHAPED one: from its middle
    nointerpolation float kind : TEXCOORD1; // one of the four below
    nointerpolation float2 extent : TEXCOORD2; // half the size of a SHAPED one
    nointerpolation float3 shape : TEXCOORD3;  // its radius, shadow and line
};

static const float FILLED = 0.0;
static const float COVERED = 1.0;
static const float COLORED = 2.0;
static const float SHAPED = 3.0;

// How the numbers of a shape are packed.
static const float BIAS = 512.0;
static const float STEP = 1024.0;

Pixel vs_main(Instance instance, uint vertex : SV_VertexID)
{
    float2 corner = float2(vertex & 1, vertex >> 1);
    float2 pixel = instance.rect.xy + corner * instance.rect.zw;
    Pixel output;
    output.position = float4(pixel / viewport_size * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    output.color = instance.color;
    output.texel = instance.atlas.xy + corner * abs(instance.atlas.zw);
    output.kind = instance.atlas.z == 0.0 ? FILLED : instance.atlas.w < 0.0 ? COLORED : COVERED;
    output.extent = 0.0;
    output.shape = 0.0;
    if (instance.atlas.z < 0.0)
    {
        // How far inside the edges of the shape lie: left and top, then right
        // and bottom.
        float2 second = floor(instance.atlas.xy / STEP);
        float2 low = instance.rect.xy + instance.atlas.xy - STEP * second - BIAS;
        float2 high = instance.rect.xy + instance.rect.zw - second + BIAS;
        float corners = -instance.atlas.z - 1.0;
        float shadow = floor(corners / STEP);
        output.kind = SHAPED;
        output.texel = pixel - (low + high) / 2.0;
        output.extent = (high - low) / 2.0;
        output.shape = float3(corners - STEP * shadow, shadow, instance.atlas.w);
    }
    return output;
}

Texture2D<float> glyph_atlas : register(t0);
Texture2D<float4> color_atlas : register(t1);

// How much of the pixel a shape covers.
float shaped(float2 from_middle, float2 extent, float radius, float shadow, float line_width)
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

float4 ps_main(Pixel input) : SV_Target
{
    if (input.kind == COLORED)
    {
        return color_atlas.Load(int3(input.texel, 0)) * float4(1.0, 1.0, 1.0, input.color.a);
    }
    float coverage = 1.0;
    if (input.kind == COVERED)
    {
        coverage = glyph_atlas.Load(int3(input.texel, 0));
    }
    else if (input.kind == SHAPED)
    {
        coverage = shaped(input.texel, input.extent, input.shape.x, input.shape.y, input.shape.z);
    }
    return float4(input.color.rgb, input.color.a * coverage);
}
