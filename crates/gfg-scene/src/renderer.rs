//! The GPU side of a scene. `SceneRenderer` holds this frame's `Scene`, the models a game gave
//! it (`add_model`, once each, answering the `ModelId` instances name them by) and, once it has
//! a device, the pipelines, the shapes' meshes, the models' buffers and textures (`model_gpu`),
//! a growing instance buffer per shape and per model, and an off-screen picture with depth.
//! `render` (agg-gui-wgpu's custom render hook) sorts the instances into batches (`batch`), draws
//! each shape's instances in one instanced draw, then each model's (one draw per part), and, when
//! the style outlines (`Style`), each outlined batch again as an inverted hull (`outline`), into
//! the picture, then copies the picture into the frame at the widget's rectangle. `paint_scene`,
//! called from a widget's paint, queues that. The renderer keeps its `Style` across frames
//! (`set_style`); `Style::Lit`, the default, shades exactly as before styles were added. With
//! `set_over_frame` the scene has no background of its own: its models stand on what the frame
//! already shows.
//!
//! Everything GPU is made on first use and made again when the device changes (a lost device
//! rebuilt, `device_generation`) or the frame's colour format does; a model is uploaded the
//! first frame after it is added, and again after such a change, so the renderer keeps each
//! `Model` it was given. Only what WebGL2 has is used: per-instance vertex attributes (a model
//! matrix, a normal matrix and a colour: ten attributes for a shape, twelve for a model, under
//! WebGL2's sixteen; nine for the outline), the scene's one uniform buffer (and a material's, for
//! a model), 16-bit
//! indices. When the frame's format is not an sRGB one, the shaders encode their linear light to
//! sRGB themselves.

use std::cell::RefCell;
use std::rc::Rc;

use agg_gui::draw_ctx::DrawCtx;
use agg_gui::geometry::Rect;
use agg_gui_wgpu::{SsaaFramebuffer, WgpuCustomRender, WgpuCustomRenderCtx, WgpuGfxCtx};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use crate::batch::{batches, InstanceData, INSTANCE_BYTES};
use crate::model::Model;
use crate::model_gpu::{GpuModel, ModelPipeline};
use crate::outline::{upload_hull, OutlinePipelines};
use crate::scene::{ModelId, Scene};
use crate::shape::Shape;
use crate::style::{Style, STYLE_WGSL};

pub(crate) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// The scene's uniforms (`Uniforms`), in front of every shader.
pub(crate) const UNIFORMS_WGSL: &str = "
struct U {
    view_proj: mat4x4<f32>,
    sun_dir: vec4<f32>,
    sun: vec4<f32>,
    sky: vec4<f32>,
    ground: vec4<f32>,
    eye: vec4<f32>,
    style: vec4<f32>,
    shadow: vec4<f32>,
    outline: vec4<f32>,
    viewport: vec4<f32>,
    model_params: vec4<f32>,
    model_effects: array<vec4<f32>, 8>,
}
@group(0) @binding(0) var<uniform> u: U;
";

/// A shader's whole text: the uniforms and the style's shading (`STYLE_WGSL`) in front of
/// `body`.
pub(crate) fn shader_source(body: &str) -> String {
    format!("{UNIFORMS_WGSL}{STYLE_WGSL}{body}")
}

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
    @location(2) world: vec3<f32>,
}

@vertex fn vs_main(v: VIn) -> VOut {
    let model = mat4x4<f32>(v.m0, v.m1, v.m2, v.m3);
    let normal_m = mat3x3<f32>(v.n0.xyz, v.n1.xyz, v.n2.xyz);
    let world = model * vec4<f32>(v.pos, 1.0);
    var out: VOut;
    out.clip = u.view_proj * world;
    out.normal = normal_m * v.normal;
    out.color = v.color;
    out.world = world.xyz;
    return out;
}

@fragment fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    let n = normalize(v.normal);
    var lit: vec3<f32>;
    if (cel_on()) {
        lit = v.color.rgb * cel_light(n, normalize(u.eye.xyz - v.world), 1.0);
    } else {
        let sun = max(dot(n, u.sun_dir.xyz), 0.0) * u.sun.rgb;
        let sky = mix(u.ground.rgb, u.sky.rgb, n.z * 0.5 + 0.5);
        lit = v.color.rgb * (sun + sky);
    }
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
    /// The camera's eye, for highlights and the rim.
    eye: [f32; 4],
    /// The style (`Style::uniform_words`): cel on, bands, softness, rim.
    style: [f32; 4],
    /// The shadow tint.
    shadow: [f32; 4],
    /// The outline's colour and its width in the picture's pixels.
    outline: [f32; 4],
    /// The picture's width and height in pixels.
    viewport: [f32; 4],
    model_params: [f32; 4],
    model_effects: [[f32; 4]; 8],
}

struct MeshBuffers {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    /// Positions and outline normals, for the outline pass.
    hull: wgpu::Buffer,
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
    outline: OutlinePipelines,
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
    style: Style,
    model_lighting: &'static str,
    model_params: [f32; 4],
    model_effects: [[f32; 4]; 8],
    supersample: u32,
    over_frame: bool,
    /// By `ModelId`: kept to upload again after a device change.
    models: Vec<(Model, Option<&'static str>)>,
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
        Self::with_model_lighting(crate::model_gpu::DEFAULT_LIGHTING)
    }

    /// Supply a WGSL `model_light` function in place of the default lit model
    /// lighting (see model_light.wgsl). Shared by this renderer's models only.
    /// The standard pipeline still handles textures, normals, cel style,
    /// glow, emissive and output encoding. Compiled on first use.
    pub fn with_model_lighting(model_lighting: &'static str) -> SceneRenderer {
        SceneRenderer {
            model_lighting,
            model_params: [0.0; 4],
            model_effects: [[0.; 4]; 8],
            scene: None,
            style: Style::Lit,
            supersample: 1,
            over_frame: false,
            models: Vec::new(),
            gpu: None,
        }
    }

    /// Values shared by the custom model lighting and additive effects in
    /// this renderer, available as `u.model_params` in WGSL. Initially zero.
    pub fn set_model_params(&mut self, params: [f32; 4]) {
        self.model_params = params;
    }

    /// Additional vectors for custom lighting and additive effects, exposed
    /// as u.model_effects. All channels default to zero.
    pub fn set_model_effects(&mut self, effects: [[f32; 4]; 8]) {
        self.model_effects = effects;
    }

    /// The scene the next frame draws.
    pub fn set_scene(&mut self, scene: Scene) {
        self.scene = Some(scene);
    }

    /// The scene last set.
    pub fn scene(&self) -> Option<&Scene> {
        self.scene.as_ref()
    }

    /// How every frame from the next is shaded and outlined (`Style::Lit` until set).
    pub fn set_style(&mut self, style: Style) {
        self.style = style;
    }

    /// The style frames are drawn in.
    pub fn style(&self) -> Style {
        self.style
    }

    /// Takes `model` (`Model::from_glb`) to draw wherever an instance names the answer; it goes
    /// to the GPU the next frame. Add each model once, when a game loads, not per frame.
    pub fn add_model(&mut self, model: Model) -> ModelId {
        self.models.push((model, None));
        ModelId(self.models.len() as u32 - 1)
    }

    /// Register an instanced light effect. The named fragment entry point
    /// in the model shader returns RGB to add after opaque geometry, with
    /// depth testing but no depth or alpha writes. Use without_outline().
    pub fn add_additive_model(&mut self, model: Model, fragment: &'static str) -> ModelId {
        self.models.push((model, Some(fragment)));
        ModelId(self.models.len() as u32 - 1)
    }

    /// The model `id` names, if this renderer holds it.
    pub fn model(&self, id: ModelId) -> Option<&Model> {
        self.models.get(id.0 as usize).map(|(model, _)| model)
    }

    /// Draw `scale` times the pixels across and down (1 to 4) and shrink, for smoother edges at
    /// a cost a phone may not afford.
    pub fn set_supersample(&mut self, scale: u32) {
        self.supersample = scale.clamp(1, 4);
    }

    /// Whether only the instances show, over what the frame already holds, rather than over the
    /// scene's own background: for a few models among a game's 2D pictures. False until set.
    pub fn set_over_frame(&mut self, over_frame: bool) {
        self.over_frame = over_frame;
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

/// What the picture is cleared to: the background, or for a scene drawn over the frame nothing at
/// all (the picture is premultiplied, so that is zero in every channel).
fn clear_color(background: Vec3, over_frame: bool, needs_encoding: bool) -> wgpu::Color {
    if over_frame {
        return wgpu::Color::TRANSPARENT;
    }
    let bg = encode(background, needs_encoding);
    wgpu::Color {
        r: f64::from(bg.x),
        g: f64::from(bg.y),
        b: f64::from(bg.z),
        a: 1.0,
    }
}

impl Gpu {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        generation: u64,
        model_lighting: &str,
    ) -> Gpu {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gfg_scene"),
            source: wgpu::ShaderSource::Wgsl(shader_source(SHAPE_SHADER).into()),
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
                    hull: upload_hull(device, queue, &mesh.positions, &mesh.normals),
                }
            })
            .collect();
        let model_pipeline = ModelPipeline::new(device, queue, format, &bgl, model_lighting);
        Gpu {
            generation,
            format,
            pipeline,
            outline: OutlinePipelines::new(device, format, &bgl),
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
                self.model_lighting,
            ));
        }
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        for (model, fragment) in &self.models[gpu.models.len()..] {
            let uploaded =
                GpuModel::upload(ctx.device, ctx.queue, &gpu.model_pipeline, model, *fragment);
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
        // A logical pixel is the device's scale in screen pixels, each `scale` picture pixels.
        let pixels_per_unit = agg_gui::device_scale() as f32 * scale as f32;
        let [style, shadow, outline] = self
            .style
            .uniform_words(|c| encode(c, needs_encoding), pixels_per_unit);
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
            style,
            shadow,
            outline,
            viewport: [pw as f32, ph as f32, 0.0, 0.0],
            model_params: self.model_params,
            model_effects: self.model_effects,
        };
        ctx.queue
            .write_buffer(&gpu.uniforms, 0, bytemuck::bytes_of(&uniforms));

        // Each shape's instances, then each model's, in one buffer each, ordered for the outline.
        let batches = batches(&scene.instances, gpu.models.len());
        for (slot, batch) in gpu.instances.iter_mut().zip(&batches.shapes) {
            fill_instances(&mut ctx, slot, &batch.data);
        }
        for (model, batch) in gpu.models.iter_mut().zip(&batches.models) {
            fill_instances(&mut ctx, &mut model.instances, &batch.data);
        }

        let clear = clear_color(scene.background, self.over_frame, needs_encoding);
        {
            let mut pass = ctx.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gfg_scene_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: picture.render_view(),
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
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
            for ((mesh, inst), batch) in gpu.meshes.iter().zip(&gpu.instances).zip(&batches.shapes)
            {
                let (Some(inst), n) = (inst, batch.count()) else {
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
            if batches.models.iter().any(|b| b.count() > 0) {
                pass.set_pipeline(gpu.model_pipeline.pipeline());
                pass.set_bind_group(0, &gpu.bind_group, &[]);
                for (model, batch) in gpu.models.iter().zip(&batches.models) {
                    if model.additive.is_none() {
                        model.draw(&mut pass, batch.count());
                    }
                }
                for (model, batch) in gpu.models.iter().zip(&batches.models) {
                    if let Some(pipeline) = &model.additive {
                        if batch.count() > 0 {
                            pass.set_pipeline(pipeline);
                            model.draw(&mut pass, batch.count());
                        }
                    }
                }
            }
            if self.style.outline().is_some() {
                // The hulls: instances that keep their winding, then those that mirror it.
                for mirrored in [false, true] {
                    let shapes = batches.shapes.iter().map(|b| b.outline_range(mirrored));
                    let models = batches.models.iter().map(|b| b.outline_range(mirrored));
                    if shapes.chain(models).all(|r| r.is_empty()) {
                        continue;
                    }
                    pass.set_pipeline(gpu.outline.pipeline(mirrored));
                    pass.set_bind_group(0, &gpu.bind_group, &[]);
                    for ((mesh, inst), batch) in
                        gpu.meshes.iter().zip(&gpu.instances).zip(&batches.shapes)
                    {
                        let (Some(inst), range) = (inst, batch.outline_range(mirrored)) else {
                            continue;
                        };
                        if range.is_empty() {
                            continue;
                        }
                        pass.set_vertex_buffer(0, mesh.hull.slice(..));
                        pass.set_vertex_buffer(
                            1,
                            inst.buffer
                                .slice(..u64::from(batch.count()) * INSTANCE_BYTES),
                        );
                        pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint16);
                        pass.draw_indexed(0..mesh.count, 0, range);
                    }
                    for (model, batch) in gpu.models.iter().zip(&batches.models) {
                        model.draw_outline(&mut pass, batch.count(), batch.outline_range(mirrored));
                    }
                }
            }
        }
        picture.blit_downsample_in(&mut ctx, scale);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn over_a_frame_nothing_but_the_instances_is_drawn() {
        let gray = Vec3::splat(0.5);
        let own = clear_color(gray, false, false);
        assert_eq!((own.r, own.a), (0.5, 1.0));
        assert_eq!(clear_color(gray, true, false), wgpu::Color::TRANSPARENT);
    }
}
