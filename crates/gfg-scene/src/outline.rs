//! The outline pass's GPU side, for `renderer`: two pipelines over `outline.wgsl`, one culling
//! front faces (an instance that keeps its mesh's winding) and one culling back faces (an
//! instance whose matrix mirrors it, which turns its faces over), and `upload_hull`, a mesh's
//! positions with its outline normals (`mesh_prep::outline_normals`) as the vertex buffer the
//! pass reads. The pass draws each outlined batch range (`batch::Batch::outline_range`) after
//! the main pass, into the same picture, testing and writing depth, so the pushed-out back
//! faces show only past the silhouette.
//!
//! One pipeline layout serves shapes and models alike: the scene's uniforms (group 0), a vertex
//! buffer of position and outline normal (24 bytes a corner), and the instance buffer in the
//! main pass's layout, of which the outline reads the model and normal matrices (seven
//! attributes; nine in all, under WebGL2's sixteen).

use crate::batch::INSTANCE_BYTES;
use crate::mesh_prep::outline_normals;
use crate::renderer::{shader_source, DEPTH_FORMAT};

/// The shader's body; the uniforms and style go in front (`renderer::shader_source`).
pub(crate) const OUTLINE_WGSL: &str = include_str!("outline.wgsl");

/// The outline pipelines.
pub(crate) struct OutlinePipelines {
    keeps_winding: wgpu::RenderPipeline,
    mirrors: wgpu::RenderPipeline,
}

impl OutlinePipelines {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        scene_layout: &wgpu::BindGroupLayout,
    ) -> OutlinePipelines {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gfg_scene_outline"),
            source: wgpu::ShaderSource::Wgsl(shader_source(OUTLINE_WGSL).into()),
        });
        let layouts: Vec<Option<&wgpu::BindGroupLayout>> = vec![Some(scene_layout)];
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("gfg_scene_outline_layout"),
            bind_group_layouts: &layouts,
            immediate_size: 0,
        });
        let vertex_attrs = [0u64, 12].map(|offset| wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset,
            shader_location: (offset / 12) as u32,
        });
        // The model matrix (four columns) and the normal matrix (three).
        let instance_attrs: Vec<wgpu::VertexAttribute> = (0..7u32)
            .map(|i| wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: u64::from(i) * 16,
                shader_location: 2 + i,
            })
            .collect();
        let pipeline = |cull: wgpu::Face, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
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
                    cull_mode: Some(cull),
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
            })
        };
        OutlinePipelines {
            keeps_winding: pipeline(wgpu::Face::Front, "gfg_scene_outline_pipeline"),
            mirrors: pipeline(wgpu::Face::Back, "gfg_scene_outline_mirrored_pipeline"),
        }
    }

    /// The pipeline for instances that mirror their mesh (`true`) or keep its winding.
    pub(crate) fn pipeline(&self, mirrored: bool) -> &wgpu::RenderPipeline {
        if mirrored {
            &self.mirrors
        } else {
            &self.keeps_winding
        }
    }
}

/// A mesh's hull for the outline pass: each corner's position and outline normal, interleaved.
pub(crate) fn upload_hull(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
) -> wgpu::Buffer {
    let interleaved: Vec<f32> = positions
        .iter()
        .zip(&outline_normals(positions, normals))
        .flat_map(|(p, n)| [p[0], p[1], p[2], n[0], n[1], n[2]])
        .collect();
    agg_gui_wgpu::create_buffer_filled(
        device,
        queue,
        &wgpu::util::BufferInitDescriptor {
            label: Some("gfg_scene_outline_vertices"),
            contents: bytemuck::cast_slice(&interleaved),
            usage: wgpu::BufferUsages::VERTEX,
        },
    )
}
