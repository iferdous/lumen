# Product lighting study

Choose a key-light position for an original desktop audio dial before setting up a physical shoot. The camera stays fixed while the softbox moves left or right. Look at the relief between the dial and its base and decide which side can accommodate a cast shadow. This is a previsualization workflow for a simple matte product and one light.

| Softbox left | Softbox right |
|---|---|
| ![Dial lit from the left with the cast shadow extending right](../benchmarks/results/stage-8/studio-left.png) | ![Dial lit from the right with the cast shadow extending left](../benchmarks/results/stage-8/studio-right.png) |

## Reproduce the stills

Build the offline renderer and run both presets from the repository root. The scene, lens, geometry, materials, exposure, light area and light radiance are identical. The light center moves between `x = −1.15` and `x = +1.15` in scene units. Both presets use a constant fill and a downward-facing emitter. The raised knob, beveled base and position marker are generated from code.

```sh
cargo build --locked --release --features gpu --bin gpu-offline
for side in left right; do
  target/release/gpu-offline --scene studio-dial --studio-light "$side" \
    --width 800 --height 600 --spp 256 --seed 42 --bounces 4 \
    --samples-per-dispatch 16 --output "out/studio-$side.png" \
    --linear-output "out/studio-$side.pfm"
done
```

Run `python3 benchmarks/stage8.py` with NumPy installed to repeat the analysis. It saves the two preset renders at two independent seeds, original PFM readbacks, per-render logs and a JSON summary. The two public-facing PNGs use seed 42. The experiment measures fixed, mirrored image patches on the sides of the knob and on the sweep beside the base. The statistic is the mean of `0.2126 R + 0.7152 G + 0.0722 B` in the scene-linear PFM, using relative RGB radiance. The sweep ratio compares the same patch when lit and when it falls in the cast shadow. This keeps material and surface location fixed.

| Region | Bright-to-dark ratio across both seeds and mirrored patches | Production decision |
|---|---:|---|
| Knob side | 4.82–4.84× | Put the key on the side where you want the relief to read most clearly. |
| Sweep beside the base | 11.96–11.98× | Place the key opposite the side where you want the cast shadow. |

The Apple M3 Metal passes took 3.69–3.80 s per still at 800 × 600 and 256 spp, measured from render dispatch through mapped readback. See the measured run for seed-level results, exact timings, coordinates and checksums. The ratio describes the selected patches in a synthetic experiment. A brighter fill, larger light, different material or moved camera can change it. Four runs on one implementation measure repeatability under sampling. Validating a particular physical setup would require measured lights and materials, camera response and a matched photograph. [Measurement data](../benchmarks/results/stage-8/lighting-and-convergence.json)

## Why this application fits

- **Virtual product photography.** Adobe Stager’s workflow keeps light, materials and framing independently adjustable. This study isolates its light-placement step using the same inputs for both renders. Moving a one-sided area source alters the surface-to-light geometry and the fraction of the source visible behind the dial. That is why both the light-to-dark gradient and the soft-edged shadow move. A catalog pipeline would also need product model import, richer surface models, multi-light rigs and calibrated image output. [Adobe Stager workflow](https://helpx.adobe.com/substance-3d-stager/desktop/using-stager/stage-3d-scenes.html) · [PBRT area lights](https://www.pbr-book.org/4ed/Light_Sources/Area_Lights)
- **Architectural lighting.** The Cornell and Sponza fixtures are useful for visual explanations of indirect light, occlusion and the cost of tracing larger geometry. Lighting design that relies on illuminance needs real luminaire data, measured reflectance and validation against the space. Radiance’s published daylight studies compare predicted illuminance with measurements in full-scale rooms under real skies. Lumen currently provides RGB image comparisons in relative units. [Berkeley Lab’s Radiance paper](https://smartersmallbuildings.lbl.gov/publications/radiance-lighting-simulation-and) · [Radiance daylight validation](https://radsite.lbl.gov/radiance/refer/s98c33.pdf)
- **Computer-vision test imagery.** The dial presets can seed a prototype test for sensitivity to light direction by keeping pose fixed. A dataset for training or evaluating pose estimation requires controlled variation, object IDs, calibrated camera poses, semantic masks, depth and real-image validation. The primitive debug view is useful for diagnosing geometry. Dedicated semantic annotations and sensor data are outside the preview. [NVIDIA’s Falling Things dataset](https://research.nvidia.com/publication/2018-06_falling-things-synthetic-dataset-3d-object-detection-and-pose-estimation) · [NVIDIA’s domain-randomization paper](https://research.nvidia.com/publication/2018-04_training-deep-networks-synthetic-data-bridging-reality-gap-domain-randomization)
