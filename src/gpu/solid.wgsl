// Solid viewport shading: transform by view_proj, headlight-style lambert plus ambient (workbench studio role).
struct SolidU {
  view_proj: mat4x4<f32>,
  light_dir: vec4<f32>,
  color: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: SolidU;

struct VIn {
  @location(0) pos: vec3<f32>,
  @location(1) nrm: vec3<f32>,
  @location(2) id: u32,
};
struct VOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) nrm: vec3<f32>,
  @location(1) @interpolate(flat) id: u32,
};
struct FOut {
  @location(0) color: vec4<f32>,
  @location(1) id: u32,
  @location(2) depth: u32,
};

@vertex
fn vs(v: VIn) -> VOut {
  var o: VOut;
  o.clip = u.view_proj * vec4<f32>(v.pos, 1.0);
  o.nrm = v.nrm;
  o.id = v.id;
  return o;
}

@fragment
fn fs(i: VOut) -> FOut {
  let n = normalize(i.nrm);
  let diffuse = abs(dot(n, normalize(u.light_dir.xyz)));
  let shade = 0.25 + 0.75 * diffuse;
  var o: FOut;
  o.color = vec4<f32>(u.color.rgb * shade, 1.0);
  o.id = i.id;
  o.depth = bitcast<u32>(i.clip.z);
  return o;
}
