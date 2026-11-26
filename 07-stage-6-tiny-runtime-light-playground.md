# Stage 6 · Interactive light playground

**Outcome.** On native and web, moving a single emitter visibly moves shadows and changes the room's
lighting. The viewer renders a new state every time the light moves and accumulates a cleaner result
when it stops. Allow 2–3 focused workdays.

## Runtime boundary

- Use a dedicated Cornell playground scene ID and one emissive quad with a fixed size, orientation and
  intensity. Keep walls and blocks in a resident static triangle BVH. Store the emitter separately and
  update its small GPU payload on drag. Primary and continuation rays still intersect its geometry.
  Explicit light sampling uses the same position, geometric normal and area, so the emitter and its
  shadow tests stay in sync.
- The viewer owns camera and interaction state. The renderer consumes scene data and exposes a small
  light update. Send an update only when the position changes, and bump the same radiance revision
  that drives camera invalidation. Draw the first new sample with the updated light and reset history
  in that frame. The camera and the light share an invalidation path.
- Pick the visible emitter with a camera ray, then drag on a horizontal plane near the ceiling. Clamp
  it within room bounds with clearance from walls and blocks. Preserve the grab offset and last valid
  position. For a near-parallel ray or lost pointer, end or suspend the operation cleanly. Capture the
  pointer during drag and release on pointer-up/cancel. Disable orbiting during an emitter drag.
- Offer a keyboard-accessible way to reposition the emitter and a reset action. Document control
  bindings. Fixed test positions should visibly change shadows across one block and the indirect tint
  on nearby surfaces after accumulation.

## Validation

1. Unit-test emitter hit and sample agreement after a move, bounds, near-parallel drag, and
   invalidation with unchanged camera. After moving the light, the first submitted render is at 1 spp,
   and a stationary next frame reaches 2 spp.
2. Run a scripted 60-second drag at 800×600 when supported. Record median/p95 frame intervals,
   measured resolution, and update timing. Compare it with an otherwise identical stationary-light run
   at 1 spp per frame. Verify manually that controls stay responsive and that the first updated render
   reflects the latest light state.
3. Save two stills from the same camera at fixed emitter positions and a short clip showing drag,
   moving shadows, and settling. Use an indirect-only diagnostic or a direct-only comparison for the
   bounce-light example if needed to make the difference legible.

## Acceptance

Both supported viewers can move and reset the emitter, the static BVH remains resident, and the tests
and footage show responsive relighting without stale samples. Follow with the
[benchmark comparison](08-stage-7-benchmark-and-comparison.md). A Sponza walkthrough at fixed eye
height or additional lights are optional extensions after the preview evidence is complete.
