//! A frame's instances sorted into draws, on the CPU, for `renderer`: one `Batch` per shape and
//! per model, each its instances as the instance buffer holds them (`InstanceData`), ordered so
//! that every draw is one contiguous range. The main pass draws a batch's whole buffer in one
//! instanced draw. The outline pass (`outline.rs`) draws only the outlined instances, which come
//! first: those whose matrix keeps the winding, then those that mirror it (a negative scale on
//! one axis turns a mesh's faces over, so its hull needs the other face culled), then the
//! instances that opted out (`Instance::outline` false), drawn by the main pass alone. So the
//! outline costs one instanced draw per mesh (two where some instances mirror), never a state
//! change per instance. Within each group the scene's order is kept.

use bytemuck::{Pod, Zeroable};
use glam::Mat3;

use crate::scene::{Drawn, Instance};
use crate::shape::Shape;

/// One instance as the vertex buffer holds it: 32 floats, 128 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct InstanceData {
    pub(crate) model: [f32; 16],
    pub(crate) normal: [f32; 12],
    pub(crate) color: [f32; 4],
}

pub(crate) const INSTANCE_BYTES: u64 = std::mem::size_of::<InstanceData>() as u64;

impl InstanceData {
    pub(crate) fn of(i: &Instance) -> InstanceData {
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

/// One mesh's instances for a frame (see the module header).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Batch {
    /// Outlined and keeping the winding, then outlined and mirroring, then not outlined.
    pub(crate) data: Vec<InstanceData>,
    /// How many lead `data` outlined and keeping the winding.
    pub(crate) outlined: u32,
    /// How many follow them outlined and mirroring.
    pub(crate) mirrored: u32,
}

impl Batch {
    /// How many instances the main pass draws: all of them.
    pub(crate) fn count(&self) -> u32 {
        self.data.len() as u32
    }

    /// The instance range the outline draws with the front faces culled (`mirrored` false) or,
    /// for mirroring instances, the back faces.
    pub(crate) fn outline_range(&self, mirrored: bool) -> std::ops::Range<u32> {
        if mirrored {
            self.outlined..self.outlined + self.mirrored
        } else {
            0..self.outlined
        }
    }
}

/// A frame's batches: one per shape in `Shape::ALL` order, one per model by `ModelId`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Batches {
    pub(crate) shapes: Vec<Batch>,
    pub(crate) models: Vec<Batch>,
}

/// Which group an instance goes in: 0 outlined, 1 outlined and mirroring, 2 not outlined.
fn group(i: &Instance) -> usize {
    if !i.outline {
        2
    } else if Mat3::from_mat4(i.model).determinant() < 0.0 {
        1
    } else {
        0
    }
}

/// `instances` sorted into batches for `models` models; an instance naming a model past them
/// draws nothing.
pub(crate) fn batches(instances: &[Instance], models: usize) -> Batches {
    let mut shapes: Vec<[Vec<InstanceData>; 3]> = vec![Default::default(); Shape::ALL.len()];
    let mut by_model: Vec<[Vec<InstanceData>; 3]> = vec![Default::default(); models];
    for i in instances {
        let groups = match i.drawn {
            Drawn::Shape(shape) => shapes.get_mut(shape.index()),
            Drawn::Model(id) => by_model.get_mut(id.0 as usize),
        };
        if let Some(groups) = groups {
            groups[group(i)].push(InstanceData::of(i));
        }
    }
    let join = |[outlined, mirrored, plain]: [Vec<InstanceData>; 3]| Batch {
        outlined: outlined.len() as u32,
        mirrored: mirrored.len() as u32,
        data: [outlined, mirrored, plain].concat(),
    };
    Batches {
        shapes: shapes.into_iter().map(join).collect(),
        models: by_model.into_iter().map(join).collect(),
    }
}

/// Batching without a GPU: every instance is drawn by the main pass, only the outlined ones by
/// the outline pass, mirroring ones in their own range, and the scene's order kept in each.
#[cfg(test)]
mod tests {
    use glam::{Mat4, Vec3};

    use super::*;
    use crate::scene::ModelId;

    fn at(x: f32) -> Mat4 {
        Mat4::from_translation(Vec3::new(x, 0.0, 0.0))
    }

    fn x_of(d: &InstanceData) -> f32 {
        d.model[12]
    }

    #[test]
    fn an_instance_that_opts_out_is_drawn_but_not_outlined() {
        let scene = [
            Instance::new(Shape::Box, at(1.0), Vec3::ONE).without_outline(),
            Instance::new(Shape::Box, at(2.0), Vec3::ONE),
            Instance::new(Shape::Sphere, at(3.0), Vec3::ONE).without_outline(),
            Instance::new(Shape::Box, at(4.0), Vec3::ONE),
        ];
        let b = batches(&scene, 0);
        let boxes = &b.shapes[Shape::Box.index()];
        assert_eq!(boxes.count(), 3, "the main pass draws all three boxes");
        assert_eq!(boxes.outline_range(false), 0..2);
        assert_eq!(boxes.outline_range(true), 2..2);
        let outlined: Vec<f32> = boxes.data[..2].iter().map(x_of).collect();
        assert_eq!(outlined, [2.0, 4.0], "the outlined boxes, in scene order");
        assert_eq!(x_of(&boxes.data[2]), 1.0, "the opted-out box comes last");
        let spheres = &b.shapes[Shape::Sphere.index()];
        assert_eq!((spheres.count(), spheres.outline_range(false)), (1, 0..0));
        assert_eq!(b.shapes[Shape::HexPrism.index()].count(), 0);
    }

    #[test]
    fn mirroring_instances_take_their_own_outline_range() {
        let flip = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let scene = [
            Instance::of_model(ModelId(1), at(1.0) * flip),
            Instance::of_model(ModelId(1), at(2.0)).without_outline(),
            Instance::of_model(ModelId(1), at(3.0)),
            Instance::of_model(ModelId(0), at(4.0)),
            Instance::of_model(ModelId(7), at(5.0)),
        ];
        let b = batches(&scene, 2);
        assert_eq!(
            b.models.len(),
            2,
            "a model the renderer lacks draws nothing"
        );
        let one = &b.models[1];
        assert_eq!(one.count(), 3);
        assert_eq!(one.outline_range(false), 0..1);
        assert_eq!(one.outline_range(true), 1..2);
        let order: Vec<f32> = one.data.iter().map(x_of).collect();
        assert_eq!(order, [3.0, 1.0, 2.0]);
        assert_eq!(b.models[0].outline_range(false), 0..1);
    }
}
