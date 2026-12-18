#ifndef LARP_RAY_GUARD_INCLUDED
#define LARP_RAY_GUARD_INCLUDED

// RQ_RAY_GUARD(ok, origin, direction, tmin, tmax): a ray query's guard before TraceRayInline, ok, and with the define
// also whether the ray, read from the title's data, is one D3D12 defines. The build compiles each replacement that
// includes this file a second time with LARP_RQ_GUARDS=1, into rq-guards/ beside the others (apps/larp/build.rs),
// and the layer takes those with the switch LARP_RQ_GUARDS=1 (crates/larp-gpu/src/shader_replace.rs). There a ray is
// traced only when its origin, direction and t min are finite, its direction is not zero, t min is at least 0 and
// t max is not below t min. t max may be +Inf, and t min equal to t max stays valid, as D3D12 has it. A direction
// whose components are all zero or subnormal counts as zero: the host may flush subnormals. The tests read the bits,
// so no float mode can fold them away. A ray left out is a miss, as one with a NaN already is. Without the define
// RQ_RAY_GUARD is (ok) and the replacement compiles to the same DXIL as before. The finite rule is LarpCity PR
// 1482's (ZerefDragnee1l), there in the translator; the zero direction is added here.
#if defined(LARP_RQ_GUARDS) && LARP_RQ_GUARDS
bool rq_ray_ok(float3 origin, float3 direction, float tmin, float tmax)
{
    // A float is finite when its exponent is not all ones (+-Inf and NaN).
    bool finite = all((asuint(origin) & 0x7fffffffu) < 0x7f800000u)
        && all((asuint(direction) & 0x7fffffffu) < 0x7f800000u)
        && ((asuint(tmin) & 0x7fffffffu) < 0x7f800000u);
    // Some component has a nonzero exponent: the direction is neither zero nor all subnormal.
    bool moves = any((asuint(direction) & 0x7f800000u) != 0u);
    // Ordered compares: a NaN t max fails them.
    return finite && moves && (0.0f <= tmin) && (tmin <= tmax);
}
#define RQ_RAY_GUARD(ok, origin, direction, tmin, tmax) ((ok) && rq_ray_ok((origin), (direction), (tmin), (tmax)))
#else
#define RQ_RAY_GUARD(ok, origin, direction, tmin, tmax) (ok)
#endif

#endif
