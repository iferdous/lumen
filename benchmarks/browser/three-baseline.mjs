import * as THREE from "./vendor/three.module.min.js";

const vector = values => new THREE.Vector3(...values);
const color = values => new THREE.Color().setRGB(...values, THREE.LinearSRGBColorSpace);

export async function openThree(canvas, fixture, cameraTable, settings, scale) {
  if (THREE.REVISION !== settings.revision) throw new Error("Unexpected three.js revision");
  const [width, height] = fixture.extent;
  const gl = canvas.getContext("webgl2", { antialias: true, alpha: false });
  if (!gl) throw new Error("WebGL2 is unavailable");
  const renderer = new THREE.WebGLRenderer({ canvas, context: gl });
  renderer.setPixelRatio(1);
  renderer.setSize(width, height, false);
  renderer.toneMapping = THREE.ReinhardToneMapping;
  renderer.toneMappingExposure = 1;
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.PCFShadowMap;
  renderer.shadowMap.autoUpdate = false;
  renderer.shadowMap.needsUpdate = true;
  const msaa = gl.getParameter(gl.SAMPLES);
  if (!gl.getContextAttributes().antialias || msaa < 2) throw new Error("Multisample antialiasing is unavailable");

  const scene = new THREE.Scene();
  scene.background = color(fixture.background);
  const camera = new THREE.PerspectiveCamera(fixture.vertical_fov_degrees, width / height, 0.01, 20);
  const objects = [];
  for (const [index, material] of fixture.materials.entries()) {
    const surface = material.diffuse
      ? new THREE.MeshStandardMaterial({ color: color(material.diffuse), roughness: 1, metalness: 0, side: THREE.DoubleSide })
      : new THREE.MeshBasicMaterial({ color: color(material.emission) });
    for (const cast of [false, true]) {
      const points = fixture.triangles.filter(t => t.material === index && t.casts_interior_shadow === cast)
        .flatMap(t => t.vertices.flat());
      if (!points.length) continue;
      const geometry = new THREE.BufferGeometry();
      geometry.setAttribute("position", new THREE.Float32BufferAttribute(points, 3));
      geometry.computeVertexNormals();
      const mesh = new THREE.Mesh(geometry, surface);
      mesh.castShadow = cast;
      mesh.receiveShadow = !!material.diffuse;
      scene.add(mesh);
      objects.push(mesh);
    }
  }
  const { emitter } = fixture;
  const origin = vector(emitter.origin);
  const u = vector(emitter.u);
  const v = vector(emitter.v);
  const normal = vector(emitter.normal);
  const side = settings.grid_side;
  const radiance = Math.max(...emitter.radiance);
  const rgb = color(emitter.radiance.map(value => value / radiance));
  for (let row = 0; row < side; row++) {
    for (let column = 0; column < side; column++) {
      const light = new THREE.SpotLight(rgb, scale * radiance * emitter.area / side ** 2, 0,
        THREE.MathUtils.degToRad(settings.spot_half_angle_degrees), settings.spot_penumbra, 2);
      light.position.copy(origin).addScaledVector(u, (column + 0.5) / side).addScaledVector(v, (row + 0.5) / side);
      light.target.position.copy(light.position).add(normal);
      light.castShadow = true;
      light.shadow.mapSize.setScalar(settings.shadow_map_pixels);
      light.shadow.camera.near = settings.shadow_near;
      light.shadow.camera.far = settings.shadow_far;
      light.shadow.focus = settings.shadow_focus;
      light.shadow.bias = settings.shadow_bias;
      light.shadow.normalBias = settings.shadow_normal_bias;
      scene.add(light, light.target);
    }
  }
  const target = new THREE.Vector3();
  function setCamera(tick) {
    const at = tick * fixture.camera_columns.length;
    camera.position.fromArray(cameraTable, at);
    camera.lookAt(target.fromArray(cameraTable, at + 3).add(camera.position));
  }
  setCamera(0);
  await renderer.compileAsync(scene, camera);
  function render(tick) {
    setCamera(tick);
    renderer.render(scene, camera);
  }
  const fences = [];
  function poll() {
    while (fences.length) {
      const status = gl.clientWaitSync(fences[0], 0, 0);
      if (status === gl.TIMEOUT_EXPIRED) break;
      if (status === gl.WAIT_FAILED) throw new Error("WebGL fence wait failed");
      gl.deleteSync(fences.shift());
    }
    return fences.length;
  }
  function fence() {
    const sync = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
    if (!sync) throw new Error("WebGL fence creation failed");
    fences.push(sync);
    gl.flush();
  }
  const timer = gl.getExtension("EXT_disjoint_timer_query_webgl2");
  const debug = gl.getExtension("WEBGL_debug_renderer_info");
  const adapter = gl.getParameter(debug ? debug.UNMASKED_RENDERER_WEBGL : gl.RENDERER);
  return {
    submit(tick) {
      if (poll() >= 2) return false;
      render(tick);
      fence();
      return true;
    },
    pending: poll,
    samples: () => null,
    metadata: {
      backend: "WebGL2",
      renderer: adapter,
      revision: THREE.REVISION,
      msaa,
      shadowMaps: side ** 2,
      shadows: "static PCF shadow maps",
      timerQueries: !!timer,
      width: gl.drawingBufferWidth,
      height: gl.drawingBufferHeight,
    },
    mask(tick) {
      const flat = new THREE.MeshBasicMaterial({ color: 0xffffff, toneMapped: false, side: THREE.DoubleSide });
      const materials = objects.map(object => object.material);
      for (const object of objects) object.material = flat;
      render(tick);
      fence();
      objects.forEach((object, index) => { object.material = materials[index]; });
      flat.dispose();
    },
    async profile(ticks, frame) {
      if (!timer) return { reason: "EXT_disjoint_timer_query_webgl2 unavailable" };
      const times = [];
      gl.getParameter(timer.GPU_DISJOINT_EXT);
      for (const tick of ticks) {
        const query = gl.createQuery();
        gl.beginQuery(timer.TIME_ELAPSED_EXT, query);
        render(tick);
        gl.endQuery(timer.TIME_ELAPSED_EXT);
        gl.flush();
        for (let pollIndex = 0; pollIndex < 120 && !gl.getQueryParameter(query, gl.QUERY_RESULT_AVAILABLE); pollIndex++) {
          await frame();
        }
        const available = gl.getQueryParameter(query, gl.QUERY_RESULT_AVAILABLE);
        const elapsed = available ? gl.getQueryParameter(query, gl.QUERY_RESULT) : null;
        gl.deleteQuery(query);
        if (!available || gl.getParameter(timer.GPU_DISJOINT_EXT)) return { reason: "WebGL GPU timer timed out or became disjoint" };
        times.push(elapsed / 1e6);
      }
      return { scope: "WebGL render with cached shadow maps", milliseconds: times };
    },
  };
}
