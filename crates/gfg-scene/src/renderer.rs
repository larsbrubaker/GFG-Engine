//! The GPU side of a scene. `SceneRenderer` holds this frame's `Scene`, the models a game gave
//! it (`add_model`, once each, answering the `ModelId` instances name them by) and, once it has
//! a device, the pipelines, the shapes' meshes, the models' buffers and textures (`model_gpu`),
//! a growing instance buffer per shape and per model, and an off-screen picture with depth.
//! `render` (agg-gui-wgpu's custom render hook) draws each shape's instances in one instanced
//! draw, then each model's (one draw per part), into the picture, then copies the picture into
//! the frame at the widget's rectangle. `paint_scene`, called from a widget's paint, queues that.
//!
//! Everything GPU is made on first use and made again when the device changes (a lost device
//! rebuilt, `device_generation`) or the frame's colour format does; a model is uploaded the
//! first frame after it is added, and again after such a change, so the renderer keeps each
//! `Model` it was given. Only what WebGL2 has is used: per-instance vertex attributes (a model
//! matrix, a normal matrix and a colour: ten attributes for a shape, twelve for a model, under
//! WebGL2's sixteen), the scene's one uniform buffer (and a material's, for a model), 16-bit
//! indices. When the frame's format is not an sRGB one, the shaders encode their linear light to
//! sRGB themselves.

use std::cell::RefCell;
use std::rc::Rc;

use agg_gui::draw_ctx::DrawCtx;
use agg_gui::geometry::Rect;
use agg_gui_wgpu::{SsaaFramebuffer, WgpuCustomRender, WgpuCustomRenderCtx, WgpuGfxCtx};
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Vec3};

use crate::model::Model;
use crate::model_gpu::{GpuModel, ModelPipeline};
use crate::scene::{Drawn, Instance, ModelId, Scene};
use crate::shape::Shape;

pub(crate) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// The scene's uniforms (`Uniforms`), in front of both shaders.
pub(crate) const UNIFORMS_WGSL: &str = "
struct U {
    view_proj: mat4x4<f32>,
    sun_dir: vec4<f32>,
    sun: vec4<f32>,
    sky: vec4<f32>,
    ground: vec4<f32>,
    eye: vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: U;
";

pub(crate) const SHAPE_SHADER: &str = "

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) m0: vec4<f32>,
    @location(3) m1: vec4<f32>,
    @location(4) m2: vec4<f32>,
    @location(5) m3: vec4<f32>,
    @location(6) n0: vec4<f32>,
    @location(7) n1: vec4<f32>,
    @location(8) n2: vec4<f32>,
    @location(9) color: vec4<f32>,
}
struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>,
}

@vertex fn vs_main(v: VIn) -> VOut {
    let model = mat4x4<f32>(v.m0, v.m1, v.m2, v.m3);
    let normal_m = mat3x3<f32>(v.n0.xyz, v.n1.xyz, v.n2.xyz);
    var out: VOut;
    out.clip = u.view_proj * (model * vec4<f32>(v.pos, 1.0));
    out.normal = normal_m * v.normal;
    out.color = v.color;
    return out;
}

@fragment fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    let n = normalize(v.normal);
    let sun = max(dot(n, u.sun_dir.xyz), 0.0) * u.sun.rgb;
    let sky = mix(u.ground.rgb, u.sky.rgb, n.z * 0.5 + 0.5);
    let lit = v.color.rgb * (sun + sky);
    var c = mix(lit, v.color.rgb, v.color.a);
    if (u.sun.w > 0.5) {
        c = pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    }
    return vec4<f32>(c, 1.0);
}
";

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Uniforms {
    view_proj: [f32; 16],
    sun_dir: [f32; 4],
    /// w: 1 when the shader must encode sRGB itself.
    sun: [f32; 4],
    sky: [f32; 4],
    ground: [f32; 4],
    /// The camera's eye, for a model's highlights.
    eye: [f32; 4],
}

/// One instance as the vertex buffer holds it: 32 floats, 128 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct InstanceData {
    model: [f32; 16],
    normal: [f32; 12],
    color: [f32; 4],
}

pub(crate) const INSTANCE_BYTES: u64 = std::mem::size_of::<InstanceData>() as u64;

impl InstanceData {
    fn of(i: &Instance) -> InstanceData {
        let m3 = Mat3::from_mat4(i.model);
        let normal = if m3.determinant().abs() > 1e-12 {
            m3.inverse().transpose()
        } else {
            Mat3::IDENTITY
        };
        let n = normal.to_cols_array();
        InstanceData {
            model: i.model.to_cols_array(),
            normal: [
                n[0], n[1], n[2], 0.0, n[3], n[4], n[5], 0.0, n[6], n[7], n[8], 0.0,
            ],
            color: i.color.extend(i.glow).to_array(),
        }
    }
}

struct MeshBuffers {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
}

pub(crate) struct InstanceBuffer {
    pub(crate) buffer: wgpu::Buffer,
    capacity: u64,
}

/// Writes `data` into `slot`'s buffer, first growing it (the old one retired) when it is too
/// small. Nothing for no data.
fn fill_instances(
    ctx: &mut WgpuCustomRenderCtx<'_>,
    slot: &mut Option<InstanceBuffer>,
    data: &[InstanceData],
) {
    if data.is_empty() {
        return;
    }
    let bytes = data.len() as u64 * INSTANCE_BYTES;
    if slot.as_ref().is_none_or(|b| b.capacity < bytes) {
        let capacity = bytes.next_power_of_two().max(INSTANCE_BYTES * 64);
        let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gfg_scene_instances"),
            size: capacity,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if let Some(old) = slot.replace(InstanceBuffer { buffer, capacity }) {
            ctx.retire_buffer(old.buffer);
        }
    }
    if let Some(b) = slot.as_ref() {
        ctx.queue
            .write_buffer(&b.buffer, 0, bytemuck::cast_slice(data));
    }
}

struct Gpu {
    generation: u64,
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    meshes: Vec<MeshBuffers>,
    instances: Vec<Option<InstanceBuffer>>,
    model_pipeline: ModelPipeline,
    /// `SceneRenderer::models` uploaded so far, in the same order.
    models: Vec<GpuModel>,
    picture: Option<SsaaFramebuffer>,
}

/// Draws a `Scene` (see the module header).
pub struct SceneRenderer {
    scene: Option<Scene>,
    supersample: u32,
    /// By `ModelId`: kept to upload again after a device change.
    models: Vec<Model>,
    gpu: Option<Gpu>,
}

impl Default for SceneRenderer {
    fn default() -> Self {
        SceneRenderer::new()
    }
}

impl SceneRenderer {
    /// Nothing to draw yet, at one sample a pixel.
    pub fn new() -> SceneRenderer {
        SceneRenderer {
            scene: None,
            supersample: 1,
            models: Vec::new(),
            gpu: None,
        }
    }

    /// The scene the next frame draws.
    pub fn set_scene(&mut self, scene: Scene) {
        self.scene = Some(scene);
    }

    /// The scene last set.
    pub fn scene(&self) -> Option<&Scene> {
        self.scene.as_ref()
    }

    /// Takes `model` (`Model::from_glb`) to draw wherever an instance names the answer; it goes
    /// to the GPU the next frame. Add each model once, when a game loads, not per frame.
    pub fn add_model(&mut self, model: Model) -> ModelId {
        self.models.push(model);
        ModelId(self.models.len() as u32 - 1)
    }

    /// The model `id` names, if this renderer holds it.
    pub fn model(&self, id: ModelId) -> Option<&Model> {
        self.models.get(id.0 as usize)
    }

    /// Draw `scale` times the pixels across and down (1 to 4) and shrink, for smoother edges at
    /// a cost a phone may not afford.
    pub fn set_supersample(&mut self, scale: u32) {
        self.supersample = scale.clamp(1, 4);
    }
}

/// Queues `renderer` to draw its scene over a widget `width` by `height` (its own units) from
/// the widget's paint. Returns false when the frame is not a wgpu one (nothing is drawn).
pub fn paint_scene(
    ctx: &mut dyn DrawCtx,
    renderer: &Rc<RefCell<SceneRenderer>>,
    width: f64,
    height: f64,
) -> bool {
    let t = ctx.transform();
    let mut min = (f64::INFINITY, f64::INFINITY);
    let mut max = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for (mut x, mut y) in [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)] {
        t.transform(&mut x, &mut y);
        min = (min.0.min(x), min.1.min(y));
        max = (max.0.max(x), max.1.max(y));
    }
    let screen = Rect::new(min.0, min.1, max.0 - min.0, max.1 - min.1);
    let Some(any) = ctx.as_any_mut() else {
        return false;
    };
    let Some(wgpu_ctx) = any.downcast_mut::<WgpuGfxCtx>() else {
        return false;
    };
    let shared: agg_gui_wgpu::SharedCustomRenderer = renderer.clone();
    wgpu_ctx.push_custom_render(shared, screen);
    true
}

/// A Y-up rectangle's whole pixels: `[x, y, w, h]`.
fn pixel_rect(rect: Rect) -> [i32; 4] {
    let x0 = rect.x.floor() as i32;
    let y0 = rect.y.floor() as i32;
    let x1 = (rect.x + rect.width).ceil() as i32;
    let y1 = (rect.y + rect.height).ceil() as i32;
    [x0, y0, (x1 - x0).max(0), (y1 - y0).max(0)]
}

fn encode(c: Vec3, needs_encoding: bool) -> Vec3 {
    if needs_encoding {
        Vec3::new(
            c.x.max(0.0).powf(1.0 / 2.2),
            c.y.max(0.0).powf(1.0 / 2.2),
            c.z.max(0.0).powf(1.0 / 2.2),
        )
    } else {
        c
    }
}

impl Gpu {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        generation: u64,
    ) -> Gpu {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gfg_scene"),
            source: wgpu::ShaderSource::Wgsl(format!("{UNIFORMS_WGSL}{SHAPE_SHADER}").into()),
        });
        let layout_entry = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gfg_scene_bgl"),
            entries: &[layout_entry],
        });
        let layouts: Vec<Option<&wgpu::BindGroupLayout>> = vec![Some(&bgl)];
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("gfg_scene_layout"),
            bind_group_layouts: &layouts,
            immediate_size: 0,
        });
        let vertex_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 12,
                shader_location: 1,
            },
        ];
        let instance_attrs: Vec<wgpu::VertexAttribute> = (0..8)
            .map(|i| wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: if i < 4 {
                    i * 16
                } else if i < 7 {
                    64 + (i - 4) * 16
                } else {
                    112
                },
                shader_location: 2 + i as u32,
            })
            .collect();
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gfg_scene_pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: 24,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &vertex_attrs,
                    },
                    wgpu::VertexBufferLayout {
                        array_stride: INSTANCE_BYTES,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &instance_attrs,
                    },
                ],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                // A mirrored instance (a negative scale on one axis) turns its winding over;
                // drawing both faces keeps it solid.
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gfg_scene_uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gfg_scene_bg"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let meshes = Shape::ALL
            .iter()
            .map(|shape| {
                let mesh = shape.mesh();
                let vertices = agg_gui_wgpu::create_buffer_filled(
                    device,
                    queue,
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("gfg_scene_vertices"),
                        contents: bytemuck::cast_slice(&mesh.interleaved()),
                        usage: wgpu::BufferUsages::VERTEX,
                    },
                );
                // Index buffers must be a multiple of 4 bytes long.
                let mut idx = mesh.indices.clone();
                if idx.len() % 2 == 1 {
                    idx.push(0);
                }
                let indices = agg_gui_wgpu::create_buffer_filled(
                    device,
                    queue,
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("gfg_scene_indices"),
                        contents: bytemuck::cast_slice(&idx),
                        usage: wgpu::BufferUsages::INDEX,
                    },
                );
                MeshBuffers {
                    vertices,
                    indices,
                    count: mesh.indices.len() as u32,
                }
            })
            .collect();
        let model_pipeline = ModelPipeline::new(device, queue, format, &bgl);
        Gpu {
            generation,
            format,
            pipeline,
            uniforms,
            bind_group,
            meshes,
            instances: Shape::ALL.iter().map(|_| None).collect(),
            model_pipeline,
            models: Vec::new(),
            picture: None,
        }
    }
}

impl WgpuCustomRender for SceneRenderer {
    fn render(&mut self, mut ctx: WgpuCustomRenderCtx<'_>) {
        let Some(scene) = self.scene.as_ref() else {
            return;
        };
        let [_, _, w, h] = pixel_rect(ctx.screen_rect);
        if w <= 0 || h <= 0 {
            return;
        }
        let stale = match &self.gpu {
            Some(g) => g.generation != ctx.device_generation || g.format != ctx.surface_format,
            None => true,
        };
        if stale {
            self.gpu = Some(Gpu::new(
                ctx.device,
                ctx.queue,
                ctx.surface_format,
                ctx.device_generation,
            ));
        }
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        for model in &self.models[gpu.models.len()..] {
            let uploaded = GpuModel::upload(ctx.device, ctx.queue, &gpu.model_pipeline, model);
            gpu.models.push(uploaded);
        }
        let scale = self.supersample.max(1);
        let (pw, ph) = ((w as u32 * scale).max(1), (h as u32 * scale).max(1));
        let picture = gpu.picture.get_or_insert_with(|| {
            SsaaFramebuffer::new(ctx.device, pw, ph, ctx.surface_format, true)
        });
        picture.ensure_size(ctx.device, pw, ph);

        let needs_encoding = !ctx.surface_format.is_srgb();
        let l = &scene.light;
        let sun_dir = l.sun_direction.normalize_or(Vec3::Z);
        let uniforms = Uniforms {
            view_proj: scene.camera.view_proj(w as f32 / h as f32).to_cols_array(),
            sun_dir: sun_dir.extend(0.0).to_array(),
            sun: l
                .sun
                .extend(if needs_encoding { 1.0 } else { 0.0 })
                .to_array(),
            sky: l.sky.extend(0.0).to_array(),
            ground: l.ground.extend(0.0).to_array(),
            eye: scene.camera.eye.extend(1.0).to_array(),
        };
        ctx.queue
            .write_buffer(&gpu.uniforms, 0, bytemuck::bytes_of(&uniforms));

        // Each shape's instances, then each model's, in one buffer each.
        let mut counts = [0u32; 3];
        for shape in Shape::ALL {
            let data: Vec<InstanceData> = scene
                .instances
                .iter()
                .filter(|i| i.drawn == Drawn::Shape(shape))
                .map(InstanceData::of)
                .collect();
            counts[shape.index()] = data.len() as u32;
            fill_instances(&mut ctx, &mut gpu.instances[shape.index()], &data);
        }
        let mut by_model: Vec<Vec<InstanceData>> = vec![Vec::new(); gpu.models.len()];
        for i in &scene.instances {
            if let Drawn::Model(id) = i.drawn {
                if let Some(list) = by_model.get_mut(id.0 as usize) {
                    list.push(InstanceData::of(i));
                }
            }
        }
        for (model, data) in gpu.models.iter_mut().zip(&by_model) {
            fill_instances(&mut ctx, &mut model.instances, data);
        }

        let bg = encode(scene.background, needs_encoding);
        {
            let mut pass = ctx.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gfg_scene_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: picture.render_view(),
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(bg.x),
                            g: f64::from(bg.y),
                            b: f64::from(bg.z),
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: picture.depth_view().map(|view| {
                    wgpu::RenderPassDepthStencilAttachment {
                        view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    }
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_viewport(0.0, 0.0, pw as f32, ph as f32, 0.0, 1.0);
            pass.set_scissor_rect(0, 0, pw, ph);
            pass.set_pipeline(&gpu.pipeline);
            pass.set_bind_group(0, &gpu.bind_group, &[]);
            for shape in Shape::ALL {
                let n = counts[shape.index()];
                let (Some(inst), mesh) =
                    (&gpu.instances[shape.index()], &gpu.meshes[shape.index()])
                else {
                    continue;
                };
                if n == 0 {
                    continue;
                }
                pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                pass.set_vertex_buffer(1, inst.buffer.slice(..u64::from(n) * INSTANCE_BYTES));
                pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint16);
                pass.draw_indexed(0..mesh.count, 0, 0..n);
            }
            if by_model.iter().any(|d| !d.is_empty()) {
                pass.set_pipeline(gpu.model_pipeline.pipeline());
                pass.set_bind_group(0, &gpu.bind_group, &[]);
                for (model, data) in gpu.models.iter().zip(&by_model) {
                    model.draw(&mut pass, data.len() as u32);
                }
            }
        }
        picture.blit_downsample_in(&mut ctx, scale);
    }
}
