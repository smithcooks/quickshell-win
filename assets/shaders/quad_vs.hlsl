// SPDX-License-Identifier: GPL-3.0-or-later
// Standard fullscreen-quad vertex shader for Direct3D 11 (Shader Model 5.0).
// Draws a 4-vertex TRIANGLESTRIP (SV_VertexID 0..3) with no vertex buffer required.

struct VSOutput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

VSOutput VSMain(uint vertexId : SV_VertexID)
{
    VSOutput output;
    float2 uv = float2((float)(vertexId & 1u), (float)((vertexId >> 1u) & 1u));
    output.position = float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    output.texCoord = uv;
    return output;
}
