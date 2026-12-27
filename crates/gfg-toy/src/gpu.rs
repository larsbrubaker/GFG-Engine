//! What `renderer` keeps on the GPU: the shader's own data layouts, meshes, pipelines, each view's
//! shadow maps and the picture, and how a `scene` becomes those layouts (`uniforms`, `gather`).

use agg_gui_wgpu::SsaaFramebuffer;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

use crate::mesh::{Mesh, Vertex};
use crate::patches::{cut, Patch};
use crate::scene::{Lamp, Lights, Part, Quality, Toy, MOST_BALLS, MOST_LAMPS};

pub(crate) const SHADER: &str = include_str!("toy.wgsl");
pub(crate) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub(crate) const SAMPLES: u32 = 4;
/// How far above and below the focus the maps reach, metres.
pub(crate) const DEEP: f32 = 40.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct BallData {
    pub(crate) at: [f32; 4],
    pub(crate) color: [f32; 4],
    pub(crate) ground: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Uniforms {
    pub(crate) view_proj: [f32; 16],
    pub(crate) sun_proj: [f32; 16],
    pub(crate) sky_proj: [f32; 16],
    pub(crate) eye: [f32; 4],
    pub(crate) sun_dir: [f32; 4],
    pub(crate) sun: [f32; 4],
    pub(crate) sky: [f32; 4],
    pub(crate) back: [f32; 4],
    pub(crate) view: [f32; 4],
    pub(crate) misc: [f32; 4],
    pub(crate) balls: [BallData; MOST_BALLS],
    /// Place and reach, then colour.
    pub(crate) lamps: [[[f32; 4]; 2]; MOST_LAMPS],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct Instance {
    pub(crate) place: [f32; 16],
    pub(crate) tint: [f32; 4],
}

pub(crate) const INSTANCE: u64 = std::mem::size_of::<Instance>() as u64;

pub(crate) struct GpuMesh {
    pub(crate) vertices: wgpu::Buffer,
    pub(crate) indices: wgpu::Buffer,
    pub(crate) count: u32,
    pub(crate) patches: Vec<Patch>,
    /// Its own number among all there have been, for a mesh whose place another has taken.
    pub(crate) serial: u64,
}

/// A run of instances of one mesh in the instance buffer.
pub(crate) struct Draw {
    pub(crate) mesh: usize,
    pub(crate) from: u32,
    pub(crate) to: u32,
}

/// What one view needs of its own.
pub(crate) struct ViewGpu {
    pub(crate) uniforms: [wgpu::Buffer; 2],
    /// For the maps' own passes: the uniforms alone.
    pub(crate) plain: wgpu::BindGroup,
    /// For the picture and for its lettering: the uniforms and the maps.
    pub(crate) full: [wgpu::BindGroup; 2],
    /// The sun's and the sky's.
    pub(crate) maps: [Map; 2],
    /// What stands in `Map::kept`, and how it was seen.
    pub(crate) standing: Option<Standing>,
}

pub(crate) struct Map {
    pub(crate) view: wgpu::TextureView,
    /// The same with only what stays still.
    pub(crate) kept: Option<wgpu::TextureView>,
}

/// Everything a map of what stays still depends on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Standing {
    pub(crate) maps: [[f32; 16]; 2],
    /// Each mesh's number, which upload of it, and its place.
    pub(crate) parts: Vec<(usize, u64, [f32; 16])>,
}

pub(crate) struct Picture {
    pub(crate) size: (u32, u32),
    pub(crate) color: wgpu::TextureView,
    pub(crate) depth: wgpu::TextureView,
    pub(crate) behind: wgpu::TextureView,
    pub(crate) behind_group: wgpu::BindGroup,
}

pub(crate) struct Pipelines {
    pub(crate) solid: wgpu::RenderPipeline,
    pub(crate) glass: wgpu::RenderPipeline,
    pub(crate) glow: wgpu::RenderPipeline,
    pub(crate) sun: wgpu::RenderPipeline,
    pub(crate) sky: wgpu::RenderPipeline,
}

pub(crate) struct Gpu {
    pub(crate) generation: u64,
    pub(crate) format: wgpu::TextureFormat,
    /// Its maps and taps are built in; its share of the pixels may change.
    pub(crate) quality: Quality,
    pub(crate) pipelines: Pipelines,
    pub(crate) plain_layout: wgpu::BindGroupLayout,
    pub(crate) full_layout: wgpu::BindGroupLayout,
    pub(crate) behind_layout: wgpu::BindGroupLayout,
    pub(crate) compare: wgpu::Sampler,
    pub(crate) smooth: wgpu::Sampler,
    /// For marbles nothing is seen through.
    pub(crate) blank_group: wgpu::BindGroup,
    pub(crate) rock: wgpu::TextureView,
    pub(crate) round: wgpu::Sampler,
    pub(crate) meshes: Vec<Option<GpuMesh>>,
    /// The glass's own ball, and the floor.
    pub(crate) ball: GpuMesh,
    pub(crate) floor: GpuMesh,
    pub(crate) views: Vec<ViewGpu>,
    pub(crate) instances: Option<(wgpu::Buffer, u64)>,
    pub(crate) picture: Option<Picture>,
    pub(crate) out: Option<SsaaFramebuffer>,
}

/// Never the same twice.
fn serial() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn upload(device: &wgpu::Device, queue: &wgpu::Queue, mesh: &Mesh) -> GpuMesh {
    let fill = |label, contents, usage| {
        agg_gui_wgpu::create_buffer_filled(
            device,
            queue,
            &wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            },
        )
    };
    let (indices, patches) = cut(mesh);
    GpuMesh {
        patches,
        vertices: fill(
            "gfg_toy_vertices",
            bytemuck::cast_slice(&mesh.vertices),
            wgpu::BufferUsages::VERTEX,
        ),
        indices: fill(
            "gfg_toy_indices",
            bytemuck::cast_slice(&indices),
            wgpu::BufferUsages::INDEX,
        ),
        count: indices.len() as u32,
        serial: serial(),
    }
}

pub(crate) fn target(
    device: &wgpu::Device,
    label: &str,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    samples: u32,
) -> wgpu::TextureView {
    let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
    if samples == 1 {
        usage |= wgpu::TextureUsages::TEXTURE_BINDING;
    }
    texture(device, label, (width, height), format, samples, usage)
        .create_view(&wgpu::TextureViewDescriptor::default())
}

fn texture(
    device: &wgpu::Device,
    label: &str,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    samples: u32,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

/// A shadow map's own texture, which can be copied to another like it.
fn map(device: &wgpu::Device, label: &str, side: u32) -> wgpu::TextureView {
    let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
    if can_copy(device) {
        usage |= wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST;
    }
    texture(device, label, (side, side), DEPTH, 1, usage)
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// WebGL2 has no way to copy depths.
fn can_copy(device: &wgpu::Device) -> bool {
    device.adapter_info().backend != wgpu::Backend::Gl
}

/// What the marbles' shader reads of the picture behind them.
fn seen_through(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    behind: &wgpu::TextureView,
    smooth: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("gfg_toy_behind"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(behind),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(smooth),
            },
        ],
    })
}

pub(crate) fn buffer_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

pub(crate) fn texture_entry(
    binding: u32,
    sample_type: wgpu::TextureSampleType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub(crate) fn sampler_entry(
    binding: u32,
    kind: wgpu::SamplerBindingType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(kind),
        count: None,
    }
}

pub(crate) const VERTEX_ATTRS: [wgpu::VertexAttribute; 4] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x4];
pub(crate) const INSTANCE_ATTRS: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4];

impl Gpu {
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        generation: u64,
        quality: Quality,
    ) -> Gpu {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gfg_toy"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        let plain_layout = layout("gfg_toy_plain", &[buffer_entry(0)]);
        let full_layout = layout(
            "gfg_toy_full",
            &[
                buffer_entry(0),
                texture_entry(1, wgpu::TextureSampleType::Depth),
                sampler_entry(2, wgpu::SamplerBindingType::Comparison),
                texture_entry(3, wgpu::TextureSampleType::Depth),
                wgpu::BindGroupLayoutEntry {
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    ..texture_entry(4, wgpu::TextureSampleType::Depth)
                },
                sampler_entry(5, wgpu::SamplerBindingType::Filtering),
            ],
        );
        let behind_layout = layout(
            "gfg_toy_behind",
            &[
                texture_entry(0, wgpu::TextureSampleType::Float { filterable: true }),
                sampler_entry(1, wgpu::SamplerBindingType::Filtering),
            ],
        );
        let buffers = [
            wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &VERTEX_ATTRS,
            },
            wgpu::VertexBufferLayout {
                array_stride: INSTANCE,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &INSTANCE_ATTRS,
            },
        ];
        let taps = [
            ("SUN_TAPS", f64::from(quality.taps.0)),
            ("SKY_TAPS", f64::from(quality.taps.1)),
        ];
        let pipeline = |label: &str,
                        vertex: &str,
                        fragment: Option<&str>,
                        groups: &[Option<&wgpu::BindGroupLayout>],
                        cull: Option<wgpu::Face>| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: groups,
                immediate_size: 0,
            });
            let added = |src_factor| wgpu::BlendComponent {
                src_factor,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            };
            let glow = vertex == "vs_glow";
            let targets = [Some(wgpu::ColorTargetState {
                format,
                blend: glow.then(|| wgpu::BlendState {
                    color: added(wgpu::BlendFactor::One),
                    alpha: added(wgpu::BlendFactor::Zero),
                }),
                write_mask: wgpu::ColorWrites::ALL,
            })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                fragment: fragment.map(|entry| wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &taps,
                        ..Default::default()
                    },
                    targets: &targets,
                }),
                primitive: wgpu::PrimitiveState {
                    cull_mode: cull,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(!glow),
                    depth_compare: Some(if glow {
                        wgpu::CompareFunction::Always
                    } else {
                        wgpu::CompareFunction::LessEqual
                    }),
                    stencil: wgpu::StencilState::default(),
                    bias: if fragment.is_none() {
                        wgpu::DepthBiasState {
                            constant: 1,
                            slope_scale: 1.5,
                            clamp: 0.0,
                        }
                    } else {
                        wgpu::DepthBiasState::default()
                    },
                }),
                multisample: wgpu::MultisampleState {
                    count: if fragment.is_some() { SAMPLES } else { 1 },
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let back = Some(wgpu::Face::Back);
        let both = [Some(&full_layout), Some(&behind_layout)];
        let pipelines = Pipelines {
            solid: pipeline(
                "gfg_toy_solid",
                "vs_main",
                Some("fs_main"),
                &both[..1],
                back,
            ),
            glass: pipeline("gfg_toy_glass", "vs_glass", Some("fs_glass"), &both, back),
            glow: pipeline("gfg_toy_glow", "vs_glow", Some("fs_glow"), &both[..1], None),
            sun: pipeline("gfg_toy_sun", "vs_sun", None, &[Some(&plain_layout)], None),
            sky: pipeline("gfg_toy_sky", "vs_sky", None, &[Some(&plain_layout)], None),
        };
        let sampler = |label, compare, address| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(label),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                compare,
                address_mode_u: address,
                address_mode_v: address,
                address_mode_w: address,
                ..Default::default()
            })
        };
        let look = (crate::mesh::Material::Paper, Vec3::ONE);
        let ball = Mesh::sphere(look);
        let mut floor = Mesh::new();
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(x, y)| floor.vertex(Vec3::new(x, y, 0.0), Vec3::Z, Vec3::ZERO, look));
        let [a, b, c, d] = corners;
        floor.indices.extend([a, b, c, a, c, d]);
        let (edge, round) = (wgpu::AddressMode::ClampToEdge, wgpu::AddressMode::Repeat);
        let smooth = sampler("gfg_toy_smooth", None, edge);
        // A new texture is black.
        let blank = target(device, "gfg_toy_blank", (1, 1), format, 1);
        let blank_group = seen_through(device, &behind_layout, &blank, &smooth);
        Gpu {
            generation,
            format,
            quality,
            pipelines,
            compare: sampler(
                "gfg_toy_compare",
                Some(wgpu::CompareFunction::LessEqual),
                edge,
            ),
            smooth,
            blank_group,
            rock: crate::rock::picture(device, queue),
            round: sampler("gfg_toy_round", None, round),
            plain_layout,
            full_layout,
            behind_layout,
            meshes: Vec::new(),
            ball: upload(device, queue, &ball),
            floor: upload(device, queue, &floor),
            views: Vec::new(),
            instances: None,
            picture: None,
            out: None,
        }
    }

    pub(crate) fn view(&self, device: &wgpu::Device) -> ViewGpu {
        let uniforms = [0, 1].map(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gfg_toy_uniforms"),
                size: std::mem::size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        let (sun, sky) = self.quality.maps;
        let kept = self.quality.ground.is_some() && can_copy(device);
        let map = |label, side| {
            let one = || map(device, label, side);
            Map {
                view: one(),
                kept: kept.then(one),
            }
        };
        let maps = [map("gfg_toy_sun_map", sun), map("gfg_toy_sky_map", sky)];
        let plain = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gfg_toy_plain"),
            layout: &self.plain_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms[0].as_entire_binding(),
            }],
        });
        let full = [0, 1].map(|i: usize| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("gfg_toy_full"),
                layout: &self.full_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniforms[i].as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&maps[0].view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.compare),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&maps[1].view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(&self.rock),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::Sampler(&self.round),
                    },
                ],
            })
        });
        ViewGpu {
            uniforms,
            plain,
            full,
            maps,
            standing: None,
        }
    }

    pub(crate) fn fit(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.picture.as_ref().is_some_and(|p| p.size == size) {
            return;
        }
        let behind = target(device, "gfg_toy_behind", size, self.format, 1);
        let behind_group = seen_through(device, &self.behind_layout, &behind, &self.smooth);
        self.picture = Some(Picture {
            size,
            color: target(device, "gfg_toy_color", size, self.format, SAMPLES),
            depth: target(device, "gfg_toy_depth", size, DEPTH, SAMPLES),
            behind,
            behind_group,
        });
    }
}

/// Everything within `reach` of `focus`, seen from `toward`, moved in whole texels so shadows do
/// not crawl as the camera follows a marble.
pub(crate) fn map_matrix(toward: Vec3, focus: Vec3, reach: f32, texels: u32) -> Mat4 {
    let up = if toward.z > 0.99 { Vec3::Y } else { Vec3::Z };
    let look = Mat4::look_at_rh(toward, Vec3::ZERO, up);
    let texel = 2.0 * reach / texels as f32;
    let at = look.transform_point3(focus);
    let at = Vec3::new(
        (at.x / texel).round() * texel,
        (at.y / texel).round() * texel,
        at.z,
    );
    let proj = Mat4::orthographic_rh(
        at.x - reach,
        at.x + reach,
        at.y - reach,
        at.y + reach,
        -at.z - DEEP,
        -at.z + DEEP,
    );
    proj * look
}

pub(crate) fn uniforms(
    toy: &Toy,
    lights: &Lights,
    place: [f32; 4],
    aspect: f32,
    encode: bool,
    quality: Quality,
) -> Uniforms {
    let maps = quality.maps;
    let (focus, reach) = quality.ground.unwrap_or((toy.focus, toy.reach));
    let sun = toy.sun_direction.normalize_or(Vec3::Z);
    let balls = toy.balls.len().min(MOST_BALLS);
    let mut data = [BallData::zeroed(); MOST_BALLS];
    for (d, b) in data.iter_mut().zip(&toy.balls) {
        let (point, normal) = b.ground;
        *d = BallData {
            at: b.at.extend(b.r).to_array(),
            color: b.color.extend(b.glow).to_array(),
            ground: normal.extend(point.dot(normal)).to_array(),
        };
    }
    let mut lamps = [[[0.0; 4]; 2]; MOST_LAMPS];
    let place_and_color = |l: &Lamp| [l.at.extend(l.reach).into(), l.color.extend(0.0).into()];
    for (d, l) in lamps.iter_mut().zip(&lights.lamps) {
        *d = place_and_color(l);
    }
    let lit = lights.lamps.len().min(MOST_LAMPS);
    Uniforms {
        view_proj: toy.camera.view_proj(aspect).to_cols_array(),
        sun_proj: map_matrix(sun, focus, reach, maps.0).to_cols_array(),
        sky_proj: map_matrix(Vec3::Z, focus, reach, maps.1).to_cols_array(),
        eye: toy.camera.eye.extend(f32::from(encode)).to_array(),
        sun_dir: sun.extend(1.0).to_array(),
        sun: toy.sun.extend(balls as f32).to_array(),
        sky: toy.sky.extend(2.0 * DEEP).to_array(),
        back: toy.background.extend(toy.floor).to_array(),
        view: place,
        misc: [0.0, toy.fade.0, toy.fade.1, lit as f32],
        balls: data,
        lamps,
    }
}

/// The parts' instances and draws, runs of the same mesh together, after what `all` holds.
pub(crate) fn gather<'a>(
    parts: impl Iterator<Item = &'a Part>,
    meshes: usize,
    all: &mut Vec<Instance>,
) -> Vec<Draw> {
    let mut order: Vec<&Part> = parts.filter(|p| p.mesh.0 < meshes).collect();
    order.sort_by_key(|p| p.mesh.0);
    let mut draws: Vec<Draw> = Vec::new();
    for p in order {
        let at = all.len() as u32;
        all.push(Instance {
            place: p.place.to_cols_array(),
            tint: p.tint.extend(p.glow).to_array(),
        });
        match draws.last_mut() {
            Some(d) if d.mesh == p.mesh.0 => d.to = at + 1,
            _ => draws.push(Draw {
                mesh: p.mesh.0,
                from: at,
                to: at + 1,
            }),
        }
    }
    draws
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_is_webgl2s() {
        use naga::back::glsl;
        let module = naga::front::wgsl::parse_str(SHADER).unwrap_or_else(|e| {
            panic!("{}", e.emit_to_string(SHADER));
        });
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("a valid shader");
        let taps = naga::back::PipelineConstants::default();
        let (module, info) =
            naga::back::pipeline_constants::process_overrides(&module, &info, None, &taps)
                .expect("the taps as numbers");
        for entry in &module.entry_points {
            let mut text = String::new();
            let options = glsl::Options {
                version: glsl::Version::Embedded {
                    version: 300,
                    is_webgl: true,
                },
                ..Default::default()
            };
            let pipeline = glsl::PipelineOptions {
                shader_stage: entry.stage,
                entry_point: entry.name.clone(),
                multiview: None,
            };
            glsl::Writer::new(
                &mut text,
                &module,
                &info,
                &options,
                &pipeline,
                naga::proc::BoundsCheckPolicies::default(),
            )
            .and_then(|mut w| w.write())
            .unwrap_or_else(|e| panic!("{}: {e}", entry.name));
        }
    }

    #[test]
    fn the_maps_hold_what_is_near_the_focus() {
        let focus = Vec3::new(10.0, 4.0, 5.0);
        for toward in [Vec3::Z, Vec3::new(-0.5, -0.3, 1.0).normalize()] {
            let m = map_matrix(toward, focus, 12.0, 2048);
            let p = m.project_point3(focus);
            assert!(
                p.x.abs() < 0.01 && p.y.abs() < 0.01 && p.z > 0.4 && p.z < 0.6,
                "{p}"
            );
            // Nearer the light is nearer in the map.
            assert!(m.project_point3(focus + toward).z < p.z);
        }
    }
}
