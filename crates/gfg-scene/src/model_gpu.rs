//! The GPU side of models, for `renderer`: the model pipeline (`model.wgsl`), and each `Model`
//! uploaded once (`GpuModel::upload`): its parts' vertex and 16-bit index buffers, its pictures
//! as textures with their mip chains (`Texture::mip_chain`), and a material bind group per part.
//! A part with no texture of a kind binds a one-pixel default instead (white base, a flat normal,
//! white ORM so the factors stand alone, white emissive so the factor stands alone), so the
//! shader never branches on a texture. Every instance of a model is one instanced draw per part,
//! from the model's own instance buffer, in the same `InstanceData` layout the shapes use; each
//! part also keeps its hull (positions and outline normals) for the outline pass, which draws
//! the outlined instances' range again per part (`draw_outline`, with `outline.rs`'s pipelines).
//!
//! The budget against WebGL2: 12 vertex attributes of 16 (position, normal, uv, tangent; a
//! model matrix, a normal matrix and a colour per instance), two vertex buffers, two uniform
//! buffers (the scene's, shared with the shapes, and the part's material) of 12, four sampled
//! textures of 16 with one sampler, two bind groups of 4, 16-bit indices, and textures at most
//! 2048 a side. No storage buffers and no compute.

use std::collections::BTreeMap;

use bytemuck::{Pod, Zeroable};

use crate::batch::INSTANCE_BYTES;
use crate::model::{Material, Model};
use crate::outline::upload_hull;
use crate::renderer::{shader_source, InstanceBuffer, DEPTH_FORMAT};
use crate::texture::Texture;

/// The shader's body; the uniforms and style go in front (`renderer::shader_source`).
const MODEL_WGSL: &str = include_str!("model.wgsl");
pub(crate) const DEFAULT_LIGHTING: &str = include_str!("model_light.wgsl");

fn model_shader(lighting: &str) -> String {
    // Custom lighting may also supply a lens for the projected position.
    // Lighting still receives the true world position and normal.
    let position = if lighting.contains("fn model_vertex(") {
        ""
    } else {
        "fn model_vertex(v: VIn, vertex: VOut) -> VOut { return vertex; }"
    };
    format!("{MODEL_WGSL}\n{position}\n{lighting}")
}

/// A part's material as the shader's `M` holds it: 12 floats, 48 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct MaterialData {
    base: [f32; 4],
    emissive: [f32; 4],
    /// Roughness, metallic, occlusion strength, normal scale.
    surface: [f32; 4],
}

impl MaterialData {
    fn of(m: &Material) -> MaterialData {
        MaterialData {
            base: m.base_color,
            emissive: [m.emissive[0], m.emissive[1], m.emissive[2], 0.0],
            surface: [
                m.roughness,
                m.metallic,
                m.occlusion_strength,
                m.normal_scale,
            ],
        }
    }
}

/// Which default a missing texture of a kind binds.
#[derive(Clone, Copy)]
enum Kind {
    Base,
    Normal,
    Orm,
    Emissive,
}

impl Kind {
    /// Base colour and glow are sRGB-encoded colour; the rest is data.
    fn colour(self) -> bool {
        matches!(self, Kind::Base | Kind::Emissive)
    }

    fn default_pixel(self) -> [u8; 4] {
        match self {
            Kind::Normal => [128, 128, 255, 255],
            _ => [255; 4],
        }
    }
}

/// The model pipeline and what every model's parts share.
pub(crate) struct ModelPipeline {
    pipeline: wgpu::RenderPipeline,
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    material_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// One pixel per `Kind`, in `Kind` order.
    defaults: [wgpu::TextureView; 4],
}

struct GpuPart {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    bind_group: wgpu::BindGroup,
    /// Positions and outline normals, for the outline pass.
    hull: wgpu::Buffer,
}

/// A model on the GPU, and the buffer its instances are written to each frame.
pub(crate) struct GpuModel {
    pub(crate) additive: Option<wgpu::RenderPipeline>,
    parts: Vec<GpuPart>,
    pub(crate) instances: Option<InstanceBuffer>,
}

fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &Texture,
    colour: bool,
) -> wgpu::TextureView {
    let chain = texture.mip_chain(colour);
    let format = if colour {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    };
    let gpu = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("gfg_scene_model_texture"),
        size: wgpu::Extent3d {
            width: texture.width,
            height: texture.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: chain.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, picture) in chain.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &gpu,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &picture.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(picture.width * 4),
                rows_per_image: Some(picture.height),
            },
            wgpu::Extent3d {
                width: picture.width,
                height: picture.height,
                depth_or_array_layers: 1,
            },
        );
    }
    gpu.create_view(&wgpu::TextureViewDescriptor::default())
}

impl ModelPipeline {
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        scene_layout: &wgpu::BindGroupLayout,
        lighting: &str,
    ) -> ModelPipeline {
        let source = shader_source(&model_shader(lighting));
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gfg_scene_model"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gfg_scene_material_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(1),
                texture_entry(2),
                texture_entry(3),
                texture_entry(4),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layouts: Vec<Option<&wgpu::BindGroupLayout>> =
            vec![Some(scene_layout), Some(&material_layout)];
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("gfg_scene_model_layout"),
            bind_group_layouts: &layouts,
            immediate_size: 0,
        });
        let pipeline = Self::create_pipeline(device, &shader, &layout, format, None);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("gfg_scene_model_sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let defaults = [Kind::Base, Kind::Normal, Kind::Orm, Kind::Emissive].map(|kind| {
            upload_texture(
                device,
                queue,
                &Texture::solid(kind.default_pixel()),
                kind.colour(),
            )
        });
        ModelPipeline {
            shader,
            layout,
            format,
            pipeline,
            material_layout,
            sampler,
            defaults,
        }
    }

    fn create_pipeline(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        layout: &wgpu::PipelineLayout,
        format: wgpu::TextureFormat,
        additive: Option<&str>,
    ) -> wgpu::RenderPipeline {
        let vertex_attrs = [
            (wgpu::VertexFormat::Float32x3, 0),
            (wgpu::VertexFormat::Float32x3, 12),
            (wgpu::VertexFormat::Float32x2, 24),
            (wgpu::VertexFormat::Float32x4, 32),
        ]
        .iter()
        .enumerate()
        .map(|(i, &(format, offset))| wgpu::VertexAttribute {
            format,
            offset,
            shader_location: i as u32,
        })
        .collect::<Vec<_>>();
        // Model matrix (four columns), normal matrix (three), colour and glow: as the shapes'.
        let instance_attrs: Vec<wgpu::VertexAttribute> = (0..8u32)
            .map(|i| wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: u64::from(i) * 16,
                shader_location: 4 + i,
            })
            .collect();
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gfg_scene_model_pipeline"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<crate::model::ModelVertex>() as u64,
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
                module: shader,
                entry_point: Some(additive.unwrap_or("fs_main")),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // Light adds to the premultiplied surface without covering
                    // the background or writing depth over another glow.
                    blend: additive.map(|_| wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent::REPLACE,
                    }),
                    write_mask: if additive.is_some() {
                        wgpu::ColorWrites::COLOR
                    } else {
                        wgpu::ColorWrites::ALL
                    },
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                // As the shapes: a mirrored instance turns its winding over.
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(additive.is_none()),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    }

    pub(crate) fn pipeline(&self) -> &wgpu::RenderPipeline {
        &self.pipeline
    }
}

impl GpuModel {
    /// `model`'s parts, pictures and materials on the GPU.
    pub(crate) fn upload(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        shared: &ModelPipeline,
        model: &Model,
        additive: Option<&str>,
    ) -> GpuModel {
        // Each picture once per way it is read (a picture read as both colour and data, which
        // no sensible file does, is uploaded twice).
        let mut views: BTreeMap<(usize, bool), wgpu::TextureView> = BTreeMap::new();
        let parts = model
            .parts
            .iter()
            .filter(|part| !part.indices.is_empty())
            .map(|part| {
                let m = &part.material;
                let mut view_of = |texture: Option<usize>, kind: Kind| -> wgpu::TextureView {
                    let picture = texture.and_then(|i| model.textures.get(i).map(|t| (i, t)));
                    match picture {
                        Some((i, t)) => views
                            .entry((i, kind.colour()))
                            .or_insert_with(|| upload_texture(device, queue, t, kind.colour()))
                            .clone(),
                        None => shared.defaults[kind as usize].clone(),
                    }
                };
                let base = view_of(m.base_color_texture, Kind::Base);
                let normal = view_of(m.normal_texture, Kind::Normal);
                let orm = view_of(m.orm_texture, Kind::Orm);
                let emissive = view_of(m.emissive_texture, Kind::Emissive);
                let material = agg_gui_wgpu::create_buffer_filled(
                    device,
                    queue,
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("gfg_scene_material"),
                        contents: bytemuck::bytes_of(&MaterialData::of(m)),
                        usage: wgpu::BufferUsages::UNIFORM,
                    },
                );
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("gfg_scene_material_bg"),
                    layout: &shared.material_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: material.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&base),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&normal),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&orm),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(&emissive),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::Sampler(&shared.sampler),
                        },
                    ],
                });
                let vertices = agg_gui_wgpu::create_buffer_filled(
                    device,
                    queue,
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("gfg_scene_model_vertices"),
                        contents: bytemuck::cast_slice(&part.vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    },
                );
                // Index buffers must be a multiple of 4 bytes long.
                let mut idx = part.indices.clone();
                if idx.len() % 2 == 1 {
                    idx.push(0);
                }
                let indices = agg_gui_wgpu::create_buffer_filled(
                    device,
                    queue,
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("gfg_scene_model_indices"),
                        contents: bytemuck::cast_slice(&idx),
                        usage: wgpu::BufferUsages::INDEX,
                    },
                );
                let positions: Vec<[f32; 3]> = part.vertices.iter().map(|v| v.position).collect();
                let normals: Vec<[f32; 3]> = part.vertices.iter().map(|v| v.normal).collect();
                GpuPart {
                    vertices,
                    indices,
                    count: part.indices.len() as u32,
                    bind_group,
                    hull: upload_hull(device, queue, &positions, &normals),
                }
            })
            .collect();
        GpuModel {
            additive: additive.map(|entry| {
                ModelPipeline::create_pipeline(
                    device,
                    &shared.shader,
                    &shared.layout,
                    shared.format,
                    Some(entry),
                )
            }),
            parts,
            instances: None,
        }
    }

    /// Draws `count` instances from this model's instance buffer, one draw per part. The
    /// model pipeline and the scene's bind group must already be set.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, count: u32) {
        let Some(inst) = self.instances.as_ref() else {
            return;
        };
        if count == 0 {
            return;
        }
        pass.set_vertex_buffer(1, inst.buffer.slice(..u64::from(count) * INSTANCE_BYTES));
        for part in &self.parts {
            pass.set_bind_group(1, &part.bind_group, &[]);
            pass.set_vertex_buffer(0, part.vertices.slice(..));
            pass.set_index_buffer(part.indices.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(0..part.count, 0, 0..count);
        }
    }

    /// Draws the hulls of instances `range` of the `count` in this model's instance buffer, one
    /// draw per part. An outline pipeline and the scene's bind group must already be set.
    pub(crate) fn draw_outline(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        count: u32,
        range: std::ops::Range<u32>,
    ) {
        let Some(inst) = self.instances.as_ref() else {
            return;
        };
        if range.is_empty() || range.end > count {
            return;
        }
        pass.set_vertex_buffer(1, inst.buffer.slice(..u64::from(count) * INSTANCE_BYTES));
        for part in &self.parts {
            pass.set_vertex_buffer(0, part.hull.slice(..));
            pass.set_index_buffer(part.indices.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(0..part.count, 0, range.clone());
        }
    }
}

/// Every shader, without a GPU: each (with the uniforms and the style's shading in front)
/// parses and validates, and each entry point translates to GLSL ES 3.0, what WebGL2 runs,
/// within its limits.
#[cfg(test)]
mod tests {
    use naga::back::glsl;

    use super::{model_shader, DEFAULT_LIGHTING};
    use crate::outline::OUTLINE_WGSL;
    use crate::renderer::{shader_source, SHAPE_SHADER};

    fn to_webgl2(body: &str, attributes: usize) {
        let source = shader_source(body);
        let module = naga::front::wgsl::parse_str(&source).expect("the shader parses");
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("the shader validates");
        for (stage, entry_point) in [
            (naga::ShaderStage::Vertex, "vs_main"),
            (naga::ShaderStage::Fragment, "fs_main"),
        ] {
            let mut out = String::new();
            let options = glsl::Options {
                version: glsl::Version::new_gles(300),
                ..glsl::Options::default()
            };
            let pipeline = glsl::PipelineOptions {
                shader_stage: stage,
                entry_point: entry_point.to_string(),
                multiview: None,
            };
            let mut writer = glsl::Writer::new(
                &mut out,
                &module,
                &info,
                &options,
                &pipeline,
                naga::proc::BoundsCheckPolicies::default(),
            )
            .expect("a GLSL ES 3.0 writer");
            writer.write().expect("the entry point translates");
            assert!(out.contains("#version 300 es"), "{out}");
        }
        // Vertex attributes: WebGL2 promises 16.
        let vertex = module
            .entry_points
            .iter()
            .find(|e| e.stage == naga::ShaderStage::Vertex)
            .expect("a vertex entry point");
        let located = |ty: naga::Handle<naga::Type>| match &module.types[ty].inner {
            naga::TypeInner::Struct { members, .. } => members
                .iter()
                .filter(|m| matches!(m.binding, Some(naga::Binding::Location { .. })))
                .count(),
            _ => 0,
        };
        let inputs: usize = vertex
            .function
            .arguments
            .iter()
            .map(|a| located(a.ty))
            .sum();
        assert_eq!(inputs, attributes, "vertex attributes");
        assert!(inputs <= 16);
    }

    #[test]
    fn the_shape_shader_compiles_for_webgl2() {
        to_webgl2(SHAPE_SHADER, 10);
    }

    #[test]
    fn the_model_shader_compiles_for_webgl2() {
        to_webgl2(&model_shader(DEFAULT_LIGHTING), 12);
    }

    #[test]
    fn the_outline_shader_compiles_for_webgl2() {
        to_webgl2(OUTLINE_WGSL, 9);
    }
}
