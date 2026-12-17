// MEASUREMENT ONLY — NOT A FIX.
//
// 4a399c417a239bc8, pixel: the alpha-tested pixel program of the dense shadow-map caster
// pair (vertex 5d627391703fcb4c; T30-14, the depth-pass audit's action 1). The shipped
// translation samples one texture (11 sample ops), alpha-tests with 3 discards and
// computes SV_DepthGreaterEqual over ~4,942 DXIL instructions. This file keeps the
// translated program's interface and the two output stores (SV_Target0,
// SV_DepthGreaterEqual) and does none of that work: no sample, no discard, no material
// arithmetic, no depth computation. Depth is the interpolated SV_Position.z; the target
// is a dummy sum of every input the translation reads (exactly its read masks, so input
// interpolation stays the same), and the PSO has no RTV bound to it anyway.
//
// What it is for: the dense A/B for T30-14. With LARP_SHADOW_PS_PROBE=1 the pair's
// pixel-stage shader work is removed, and the drop in the pair's ms against
// dense-profile-1's 12.24 ms (four pipeline keys) is the pixel stage's share.
//
// It is not a fix and must not ship. The real program discards alpha-tested texels and
// writes a computed depth; this one writes depth for every covered texel, so the
// shadow picture will likely be wrong while the arm is on.
//
// Selected only when LARP_SHADOW_PS_PROBE is on (crates/larp-gpu/src/shader_replace.rs);
// off (the default — unset, 0, off, false or no), this file is refused by name and the
// translation is used. It binds no view, sampler or user data: the host interface is
// the translation's (shaders/replace/README.md, "The one rule").
//
// Interface: the translation's, part for part (ISG1, OSG1 and the interpolation modes):
// inputs SV_Position<0> (register 0, xyzw, centroid; x, y and z read), TEXCOORD1
// (register 1, xyzw, none read), COLOR1 (register 2, xyzw, w read), TEXCOORD2
// (register 3, x read), TEXCOORD3 (register 4, xyzw, all read), TEXCOORD4 (register 5,
// xyzw, all read), TEXCOORD5 (register 6, xyzw, all read), TEXCOORD6 (register 7, xyz),
// TEXCOORD7 (register 8, xyzw, nointerpolation), TEXCOORD8 (register 9, uint3,
// nointerpolation), SV_Barycentrics<0> (linear, y and z read); outputs SV_Target0
// (register 0, xyzw) and SV_DepthGreaterEqual (x).
//
// The include is what makes `apps/larp/build.rs` emit the `heap-2097152` wide
// variant of this file: the variant's constants are unused here, but without the
// include `shader_replace::missing_wide_variants()` counts the probe and every run
// drops to the 1,000,000-view heap, and `pick_heap_variant` would refuse this file
// on a wide host (both arms must run at master's view-heap limit for the A/B).

#include "view_heap_layout.hlsli"

struct PSIn
{
    centroid float4 pos : SV_Position;
    float4 t1 : TEXCOORD1;
    float4 c1 : COLOR1;
    float4 t2 : TEXCOORD2;
    float4 t3 : TEXCOORD3;
    float4 t4 : TEXCOORD4;
    float4 t5 : TEXCOORD5;
    float3 t6 : TEXCOORD6;
    nointerpolation float4 t7 : TEXCOORD7;
    nointerpolation uint3 t8 : TEXCOORD8;
    float3 bary : SV_Barycentrics;
};

struct PSOut
{
    float4 target : SV_Target0;
    float depth : SV_DepthGreaterEqual;
};

PSOut main(PSIn i)
{
    PSOut o;
    // Reads only the components the translation reads (its ISG1 read masks), so input
    // interpolation stays the same. The target has no RTV bound; its value is dropped.
    float4 a = float4(
        i.t3.x + i.t4.x + i.t5.x + i.t6.x + i.t7.x + asfloat(i.t8.x),
        i.t3.y + i.t4.y + i.t5.y + i.t6.y + i.t7.y + asfloat(i.t8.y),
        i.t3.z + i.t4.z + i.t5.z + i.t6.z + i.t7.z + asfloat(i.t8.z),
        i.t3.w + i.t4.w + i.t5.w + i.t7.w);
    o.target = a + float4(i.pos.x + i.c1.w + i.t2.x, i.pos.y + i.bary.y, i.bary.z, 0.0f);
    o.depth = i.pos.z;
    return o;
}
