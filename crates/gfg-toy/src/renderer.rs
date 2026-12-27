//! `ToyRenderer`: the GPU side (see the crate header for the steps of a frame). It is an agg-gui
//! custom renderer: `paint_toys` queues it from a widget's paint, and it draws into its own
//! picture, which agg-gui copies into the frame. Everything on the GPU is remade when the device
//! changes, from the meshes kept here.

use std::cell::RefCell;
use std::rc::Rc;

use agg_gui::draw_ctx::DrawCtx;
use agg_gui::geometry::Rect;
use agg_gui_wgpu::{SsaaFramebuffer, WgpuCustomRender, WgpuCustomRenderCtx, WgpuGfxCtx};
use glam::{Mat4, Vec3, Vec4};

use crate::gpu::{gather, uniforms, upload, Draw, Gpu, GpuMesh, Instance, INSTANCE};
use crate::mesh::Mesh;
use crate::scene::{Lights, MeshId, View, MOST_BALLS};

/// Draws `View`s.
#[derive(Default)]
pub struct ToyRenderer {
    /// By their numbers; one that was removed leaves its place for the next.
    meshes: Vec<Option<Mesh>>,
    views: Vec<View>,
    lights: Vec<Lights>,
    gpu: Option<Gpu>,
}

impl ToyRenderer {
    pub fn new() -> ToyRenderer {
        ToyRenderer::default()
    }

    /// Takes a mesh to draw wherever a `Part` names the answer. Once each, not per frame.
    pub fn add(&mut self, mesh: Mesh) -> MeshId {
        let free = self.meshes.iter().position(Option::is_none);
        let at = free.unwrap_or(self.meshes.len());
        if at == self.meshes.len() {
            self.meshes.push(None);
        }
        self.meshes[at] = Some(mesh);
        MeshId(at)
    }

    /// Lets a mesh go, here and on the GPU: for a game whose places come and go. No `Part` may
    /// name it afterwards; its number is the next mesh's.
    pub fn remove(&mut self, mesh: MeshId) {
        if let Some(own) = self.meshes.get_mut(mesh.0) {
            *own = None;
        }
        let gpu = self.gpu.as_mut();
        if let Some(own) = gpu.and_then(|g| g.meshes.get_mut(mesh.0)) {
            *own = None;
        }
    }

    /// Bytes of meshes kept, which is also what they take on the GPU.
    pub fn mesh_bytes(&self) -> usize {
        self.meshes.iter().flatten().map(Mesh::bytes).sum()
    }

    /// What the next frame draws.
    pub fn set_views(&mut self, views: Vec<View>) {
        self.views = views;
    }

    /// The coloured lights of the next frames, one for each view in the same order; a view
    /// without one has none.
    pub fn set_lights(&mut self, lights: Vec<Lights>) {
        self.lights = lights;
    }
}

/// Queues `renderer` to draw over a widget `width` by `height` (its own units) from the widget's
/// paint. False when the frame is not a wgpu one, and nothing is drawn.
pub fn paint_toys(
    ctx: &mut dyn DrawCtx,
    renderer: &Rc<RefCell<ToyRenderer>>,
    width: f64,
    height: f64,
) -> bool {
    let t = ctx.transform();
    let (mut a, mut b) = ((0.0, 0.0), (width, height));
    t.transform(&mut a.0, &mut a.1);
    t.transform(&mut b.0, &mut b.1);
    let screen = Rect::new(
        a.0.min(b.0),
        a.1.min(b.1),
        (b.0 - a.0).abs(),
        (b.1 - a.1).abs(),
    );
    let Some(gfx) = ctx
        .as_any_mut()
        .and_then(|any| any.downcast_mut::<WgpuGfxCtx>())
    else {
        return false;
    };
    let shared: agg_gui_wgpu::SharedCustomRenderer = renderer.clone();
    gfx.push_custom_render(shared, screen);
    true
}

/// A view's draws: its parts, its floor, its marbles, its lettering.
struct Plan {
    parts: Vec<Draw>,
    floor: u32,
    balls: (u32, u32),
    glows: (u32, u32),
    letters: Vec<Draw>,
    /// Pixels in the picture: x, y, wide, high.
    area: [f32; 4],
}

fn draw_mesh(
    pass: &mut wgpu::RenderPass<'_>,
    mesh: &GpuMesh,
    instances: &wgpu::Buffer,
    (from, to): (u32, u32),
) {
    if mesh.count == 0 {
        // Nothing in it, and an empty buffer cannot be bound: a place without any of something.
        return;
    }
    // Bound from the first instance on: WebGL2 has no first-instance in a draw.
    pass.set_vertex_buffer(0, mesh.vertices.slice(..));
    pass.set_vertex_buffer(1, instances.slice(u64::from(from) * INSTANCE..));
    pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
    pass.draw_indexed(0..mesh.count, 0, 0..to - from);
}

impl WgpuCustomRender for ToyRenderer {
    fn render(&mut self, mut ctx: WgpuCustomRenderCtx<'_>) {
        let r = ctx.screen_rect;
        let (w, h) = (r.width.round() as u32, r.height.round() as u32);
        if self.views.is_empty() || w == 0 || h == 0 {
            return;
        }
        let stale = self.gpu.as_ref().is_none_or(|g| {
            g.generation != ctx.device_generation || g.format != ctx.surface_format
        });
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
        gpu.meshes.resize_with(self.meshes.len(), || None);
        for (own, mesh) in gpu.meshes.iter_mut().zip(&self.meshes) {
            if let (None, Some(mesh)) = (&own, mesh) {
                *own = Some(upload(ctx.device, ctx.queue, mesh));
            }
        }
        while gpu.views.len() < self.views.len() {
            let view = gpu.view(ctx.device);
            gpu.views.push(view);
        }
        gpu.fit(ctx.device, (w, h));
        let out = gpu.out.get_or_insert_with(|| {
            SsaaFramebuffer::new(ctx.device, w, h, ctx.surface_format, false)
        });
        out.ensure_size(ctx.device, w, h);

        let encode = !ctx.surface_format.is_srgb();
        let mut all: Vec<Instance> = Vec::new();
        let mut plans = Vec::new();
        let dark = Lights::default();
        for (i, (view, slot)) in self.views.iter().zip(&gpu.views).enumerate() {
            let lights = self.lights.get(i).unwrap_or(&dark);
            let (toy, [x, y, wide, high]) = (&view.toy, view.place);
            let area = [x * w as f32, y * h as f32, wide * w as f32, high * h as f32];
            let aspect = area[2] / area[3].max(1.0);
            let u = uniforms(toy, lights, view.place, aspect, encode);
            ctx.queue
                .write_buffer(&slot.uniforms[0], 0, bytemuck::bytes_of(&u));
            let parts = gather(&toy.parts, gpu.meshes.len(), &mut all);
            let floor = all.len() as u32;
            let under = Vec3::new(toy.focus.x, toy.focus.y, toy.floor);
            let wide =
                Mat4::from_translation(under) * Mat4::from_scale(Vec3::new(400.0, 400.0, 1.0));
            all.push(Instance {
                place: wide.to_cols_array(),
                tint: toy.background.extend(0.0).to_array(),
            });
            let from = all.len() as u32;
            for (i, b) in toy.balls.iter().take(MOST_BALLS).enumerate() {
                let place = Mat4::from_cols(
                    (b.turn * Vec3::X).extend(i as f32),
                    (b.turn * Vec3::Y).extend(b.pattern),
                    (b.turn * Vec3::Z).extend(0.0),
                    b.at.extend(b.r),
                );
                all.push(Instance {
                    place: place.to_cols_array(),
                    tint: b.color.extend(b.glow).to_array(),
                });
            }
            let balls = (from, all.len() as u32);
            all.extend(lights.glows.iter().map(|g| {
                let ends = Mat4::from_cols(
                    g.from.extend(g.size),
                    g.to.extend(0.0),
                    Vec4::ZERO,
                    Vec4::ZERO,
                );
                Instance {
                    place: ends.to_cols_array(),
                    tint: g.color.extend(0.0).to_array(),
                }
            }));
            let glows = (balls.1, all.len() as u32);
            let letters = toy.overlay.as_ref().map_or_else(Vec::new, |o| {
                let mut u = u;
                u.view_proj = o.camera.view_proj(aspect).to_cols_array();
                u.eye = o.camera.eye.extend(f32::from(encode)).to_array();
                // Lit over the reader's left shoulder, whatever the course's sun does.
                let toward = (o.camera.eye - o.camera.target).normalize_or(Vec3::Z);
                let side = o.camera_up().cross(toward).normalize_or(Vec3::X);
                let sun = (toward * 1.0 - side * 0.55 + o.camera_up() * 0.85).normalize();
                u.sun_dir = sun.extend(0.0).to_array();
                ctx.queue
                    .write_buffer(&slot.uniforms[1], 0, bytemuck::bytes_of(&u));
                gather(&o.parts, gpu.meshes.len(), &mut all)
            });
            plans.push(Plan {
                parts,
                floor,
                balls,
                glows,
                letters,
                area,
            });
        }

        let bytes = all.len() as u64 * INSTANCE;
        if gpu.instances.as_ref().is_none_or(|(_, room)| *room < bytes) {
            let room = bytes.next_power_of_two();
            let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gfg_toy_instances"),
                size: room,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            if let Some((old, _)) = gpu.instances.replace((buffer, room)) {
                ctx.retire_buffer(old);
            }
        }
        let (Some((instances, _)), Some(picture)) = (&gpu.instances, &gpu.picture) else {
            return;
        };
        ctx.queue
            .write_buffer(instances, 0, bytemuck::cast_slice(&all));

        for (plan, slot) in plans.iter().zip(&gpu.views) {
            for (map, pipeline) in [
                (&slot.sun_map, &gpu.pipelines.sun),
                (&slot.sky_map, &gpu.pipelines.sky),
            ] {
                let mut pass = ctx.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("gfg_toy_map"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(depth(map, true, true)),
                    ..Default::default()
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &slot.plain, &[]);
                for d in &plan.parts {
                    if let Some(mesh) = &gpu.meshes[d.mesh] {
                        draw_mesh(&mut pass, mesh, instances, (d.from, d.to));
                    }
                }
            }
        }
        // Beyond the floor's far edge.
        let back = self.views[0].toy.background;
        let channel = |c: f32| {
            f64::from(if encode {
                c.max(0.0).powf(1.0 / 2.2)
            } else {
                c
            })
        };
        let beyond = wgpu::Color {
            r: channel(back.x),
            g: channel(back.y),
            b: channel(back.z),
            a: 1.0,
        };
        {
            let mut pass = ctx.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gfg_toy_solid"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &picture.color,
                    resolve_target: Some(&picture.behind),
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(beyond),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(depth(&picture.depth, true, true)),
                ..Default::default()
            });
            pass.set_pipeline(&gpu.pipelines.solid);
            for (plan, slot) in plans.iter().zip(&gpu.views) {
                aim(&mut pass, plan.area, (w, h), (0.1, 1.0));
                pass.set_bind_group(0, &slot.full[0], &[]);
                for d in &plan.parts {
                    if let Some(mesh) = &gpu.meshes[d.mesh] {
                        draw_mesh(&mut pass, mesh, instances, (d.from, d.to));
                    }
                }
                draw_mesh(
                    &mut pass,
                    &gpu.floor,
                    instances,
                    (plan.floor, plan.floor + 1),
                );
            }
        }
        {
            let mut pass = ctx.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gfg_toy_glass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &picture.color,
                    resolve_target: Some(out.render_view()),
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(depth(&picture.depth, false, false)),
                ..Default::default()
            });
            for (plan, slot) in plans.iter().zip(&gpu.views) {
                if plan.balls.0 < plan.balls.1 {
                    aim(&mut pass, plan.area, (w, h), (0.1, 1.0));
                    pass.set_pipeline(&gpu.pipelines.glass);
                    pass.set_bind_group(0, &slot.full[0], &[]);
                    pass.set_bind_group(1, &picture.behind_group, &[]);
                    draw_mesh(&mut pass, &gpu.ball, instances, plan.balls);
                }
                if plan.glows.0 < plan.glows.1 {
                    aim(&mut pass, plan.area, (w, h), (0.1, 1.0));
                    pass.set_pipeline(&gpu.pipelines.glow);
                    pass.set_bind_group(0, &slot.full[0], &[]);
                    draw_mesh(&mut pass, &gpu.floor, instances, plan.glows);
                }
                if !plan.letters.is_empty() {
                    aim(&mut pass, plan.area, (w, h), (0.0, 0.1));
                    pass.set_pipeline(&gpu.pipelines.solid);
                    pass.set_bind_group(0, &slot.full[1], &[]);
                    for d in &plan.letters {
                        if let Some(mesh) = &gpu.meshes[d.mesh] {
                            draw_mesh(&mut pass, mesh, instances, (d.from, d.to));
                        }
                    }
                }
            }
        }
        out.blit_downsample_in(&mut ctx, 1);
    }
}

fn depth(
    view: &wgpu::TextureView,
    clear: bool,
    keep: bool,
) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations {
            load: if clear {
                wgpu::LoadOp::Clear(1.0)
            } else {
                wgpu::LoadOp::Load
            },
            store: if keep {
                wgpu::StoreOp::Store
            } else {
                wgpu::StoreOp::Discard
            },
        }),
        stencil_ops: None,
    }
}

/// Draws into `area` of a picture, at depths `near` to `far`.
fn aim(
    pass: &mut wgpu::RenderPass<'_>,
    [x, y, wide, high]: [f32; 4],
    (w, h): (u32, u32),
    (near, far): (f32, f32),
) {
    pass.set_viewport(x, y, wide, high, near, far);
    let (x0, y0) = ((x.round() as u32).min(w - 1), (y.round() as u32).min(h - 1));
    let (x1, y1) = (
        ((x + wide).round() as u32).min(w),
        ((y + high).round() as u32).min(h),
    );
    pass.set_scissor_rect(x0, y0, (x1 - x0).max(1), (y1 - y0).max(1));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Material;

    #[test]
    fn a_removed_mesh_gives_its_memory_and_place_back() {
        let ball = || Mesh::sphere((Material::Wood, Vec3::ONE));
        let mut renderer = ToyRenderer::new();
        let (first, second) = (renderer.add(ball()), renderer.add(ball()));
        let both = renderer.mesh_bytes();
        renderer.remove(first);
        assert_eq!(renderer.mesh_bytes(), both / 2);
        assert_eq!(renderer.add(ball()), first);
        assert_ne!(first, second);
        assert_eq!(renderer.mesh_bytes(), both);
    }
}
