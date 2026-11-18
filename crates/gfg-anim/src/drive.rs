//! Driven bones: near bones whose turn is worked out from the bones they follow, never keyed
//! (Docs/Technical/SKELETONS.md, "One skeleton, in layers"). A limb's twist bone takes a share of
//! the twist of a joint it turns with, about the limb's own axis: the wrist end of the forearm
//! follows half the hand's roll, the shoulder end of the upper arm turns back against the upper
//! arm's own roll. A twist may take shares of several joints' rolls, as a wrist taking most of
//! the hand's and turning back against a little of the forearm's own. Clips key far bones only
//! (`skeleton.rs`), so without a driver a twist bone rests and the skin it holds wrings like a
//! candy wrapper.
//!
//! A `Twist` names its bones; `Drivers::bind` resolves the names against one `Skeleton`, as
//! `Clip::bind` resolves a clip's tracks (`clip.rs`), and checks each twist's shape once, so
//! `Drivers::drive` walks indices with nothing left to fail. A driven bone `B` hangs under a
//! parent `P`; it follows (`TwistSource`) the twist of `P` itself (to counter-turn `P`'s own
//! roll), of a child of `P` (to follow the next joint's roll), or of several of these, each bone
//! once with its own share; the limb's axis is the rest translation, in `P`'s frame, of the child
//! of `P` the limb runs to (`along`), not any bone's own +Y, which a hand's roll at rest need not
//! line up with.
//!
//! The twist of a followed bone's turn is read in `P`'s frame: for `P` itself, `d = rest⁻¹·q`
//! (its turn from rest within its own frame); for a child of `P`, `e = q·rest⁻¹` (its turn from
//! rest within `P`'s frame). Of that turn `(v, w)`, with `p = v·axis`, the quaternion is put in
//! the `w ≥ 0` half (at `w == 0`, `-0.0` included, the one with `p ≥ 0`), and the twist is
//! `θ = 2·atan2(p, w)`, in [−180°, 180°]: a quaternion and its negation read alike, and a turn
//! that is all swing (a half turn about an axis square across the limb included) reads 0, never
//! NaN. Near a half-turn swing the twist is barely defined (a half turn just off square reads
//! any twist at all), so a limb swung close to a half turn from rest can flip its twist bone.
//! A roll past a half turn reads the short way round (a 190° roll reads −170°), so the twist
//! bone takes its share of the short way and flips over as the roll passes 180°. The driven
//! bone's turn is `φ = Σ shareₖ·θₖ`, summed over its sources in their bones' skeleton order
//! (`bind` sorts them, so the order a `Twist` lists them in changes no bit) and starting from
//! the first product, never from `0.0`, so a twist with one source turns by exactly `share·θ`,
//! the sign of a zero included. The driven bone is set to its rest placement turned by
//! `R(axis, φ)` in `P`'s frame: its rotation and its translation (so its length is kept) turned,
//! its scale its rest's.
//!
//! No driver follows a driven bone (`Drivers::bind` refuses it), so every driver reads bones
//! that only the pose set, and the order drivers apply in (the driven bones' skeleton order),
//! last on the finished local pose and before the pose's matrices, changes nothing. Every
//! driven bone is near, so a far pose (`Skeleton::far_len` bones) has none of them and is left
//! untouched, and on a whole pose no far bone's placement or matrix changes by a bit. f32, std
//! `atan2` and `sin_cos`, no `mul_add`.

use glam::{Quat, Vec3};

use crate::error::AnimError;
use crate::pose::Pose;
use crate::skeleton::{Skeleton, Transform};

/// The shortest rest translation, in metres, that still gives a limb an axis to twist about.
const AXIS_MIN: f32 = 1e-6;

/// One bone a twist follows, by name, and how much of its twist the driven bone takes.
#[derive(Clone, PartialEq, Debug)]
pub struct TwistSource {
    /// The followed bone: the driven bone's parent (to counter-turn the parent's own roll) or a
    /// child of that parent (to follow the next joint's roll).
    pub bone: String,
    /// How much of the followed twist the driven bone takes, in [-1, 1]: 0.5 half of it, -0.5
    /// half of it turned back.
    pub share: f32,
}

/// One driven bone, by names, as a body file gives it.
#[derive(Clone, PartialEq, Debug)]
pub struct Twist {
    /// The bone that is turned: a near bone with a parent.
    pub bone: String,
    /// The child of the driven bone's parent that the limb runs to: its rest translation in the
    /// parent's frame is the limb's axis.
    pub along: String,
    /// The bones whose twists it takes shares of, at least one, each bone once, in any order.
    pub follows: Vec<TwistSource>,
}

/// One followed bone of a bound twist, by index.
#[derive(Clone, PartialEq, Debug)]
struct BoundSource {
    followed: usize,
    /// Whether the followed bone is the driven bone's parent (`d = rest⁻¹·q`) or a child of it
    /// (`e = q·rest⁻¹`).
    follows_parent: bool,
    share: f32,
    /// The followed bone's rest rotation, the inverse of which the twist is read against.
    followed_rest_inverse: Quat,
}

/// A twist bound to one skeleton: everything by index, the axis worked out from the rest pose.
#[derive(Clone, PartialEq, Debug)]
struct Bound {
    bone: usize,
    /// The limb's axis in the parent's frame, unit length.
    axis: Vec3,
    /// The driven bone's rest placement.
    rest: Transform,
    /// At least one, in the followed bones' skeleton order, each bone once.
    sources: Vec<BoundSource>,
}

/// A bound twist's names, for its readings: the driven bone and its sources' bones, in the
/// sources' order.
#[derive(Clone, PartialEq, Debug)]
struct Names {
    bone: String,
    sources: Vec<String>,
}

/// A skeleton's twists, bound by `Drivers::bind`, in the driven bones' skeleton order.
#[derive(Clone, PartialEq, Debug)]
pub struct Drivers {
    skeleton: String,
    /// Every bone of the skeleton: the length of the pose `drive` turns.
    bones: usize,
    names: Vec<Names>,
    bound: Vec<Bound>,
}

/// What one followed bone reads in a pose, for the developer tools: the bone, the twist of its
/// turn about the limb (θ, in degrees) and the share of it the driven bone takes.
#[derive(Clone, PartialEq, Debug)]
pub struct SourceReading {
    pub bone: String,
    pub twist_degrees: f32,
    pub share: f32,
}

/// What one driven bone reads in a pose, for the developer tools: the bone, each bone it follows
/// in their skeleton order, and the driven bone's own turn about the limb from its rest (in
/// degrees; `Σ share·θ` once the pose is driven, read the short way round when that sum passes
/// 180° either way, as `bind` does not cap the shares' sum).
#[derive(Clone, PartialEq, Debug)]
pub struct DrivenReading {
    pub bone: String,
    pub sources: Vec<SourceReading>,
    pub turn_degrees: f32,
}

impl Drivers {
    /// `twists` resolved against `skeleton`, each limb's axis taken from its rest pose and each
    /// twist's sources sorted into their bones' skeleton order. Refuses, naming the skeleton,
    /// the driven bone and why: a bone the skeleton lacks; a driven bone that is a root (it has
    /// no limb to turn in) or far (clips and the far figure pose it); a twist that follows no
    /// bone; a followed bone that is the driven bone itself, another driven bone, neither its
    /// parent nor a child of its parent, or listed twice; an `along` that is not a child of the
    /// parent, or whose rest translation is too short to give an axis; a share that is not a
    /// number in [-1, 1]; a bone driven twice.
    pub fn bind(skeleton: &Skeleton, twists: &[Twist]) -> Result<Drivers, AnimError> {
        let joints = skeleton.joints();
        let mut bound: Vec<(Bound, Names)> = Vec::with_capacity(twists.len());
        for twist in twists {
            let at = || {
                format!(
                    "skeleton \"{}\", the twist of bone \"{}\"",
                    skeleton.name(),
                    twist.bone
                )
            };
            let refuse = |why: String| AnimError(format!("{}: {why}", at()));
            let find = |role: &str, name: &str| {
                skeleton.joint_index(name).ok_or_else(|| {
                    refuse(format!("its {role} \"{name}\" is no bone of the skeleton"))
                })
            };
            let bone = find("driven bone", &twist.bone)?;
            if twist.follows.is_empty() {
                return Err(refuse(
                    "it follows no bone: a twist follows at least one, its parent or a child of \
                     its parent"
                        .to_string(),
                ));
            }
            let mut followed = Vec::with_capacity(twist.follows.len());
            for source in &twist.follows {
                followed.push((find("followed bone", &source.bone)?, source));
            }
            let along = find("limb bone", &twist.along)?;
            let parent = match joints.get(bone).and_then(|joint| joint.parent) {
                Some(parent) => usize::from(parent),
                None => {
                    return Err(refuse(
                        "the driven bone is a root, with no limb to turn in".to_string(),
                    ))
                }
            };
            if bone < skeleton.far_len() {
                return Err(refuse(
                    "the driven bone is far, posed by clips and by a far figure: only a near \
                     bone is driven"
                        .to_string(),
                ));
            }
            let child_of_parent = |index: usize| {
                joints.get(index).and_then(|joint| joint.parent) == Some(parent as u16)
            };
            let parent_name = joints.get(parent).map_or("", |joint| joint.name.as_str());
            for &(index, source) in &followed {
                if index == bone {
                    return Err(refuse(
                        "it follows its own twist: a driven bone follows its parent or a child \
                         of its parent"
                            .to_string(),
                    ));
                }
                if let Some(other) = twists.iter().find(|other| other.bone == source.bone) {
                    return Err(refuse(format!(
                        "it follows \"{}\", which is itself driven: a driver follows bones the \
                         pose sets, never another driver's",
                        other.bone
                    )));
                }
                if index != parent && !child_of_parent(index) {
                    return Err(refuse(format!(
                        "it follows \"{}\", which is neither its parent \"{parent_name}\" nor a \
                         child of it",
                        source.bone
                    )));
                }
            }
            if !child_of_parent(along) {
                return Err(refuse(format!(
                    "its limb runs along \"{}\", which is not a child of its parent \
                     \"{parent_name}\"",
                    twist.along
                )));
            }
            let reach = joints
                .get(along)
                .map_or(Vec3::ZERO, |joint| joint.rest.translation);
            let length = reach.length();
            if !(length >= AXIS_MIN && length.is_finite()) {
                return Err(refuse(format!(
                    "its limb bone \"{}\" rests {length} m from \"{parent_name}\", too near to \
                     give the limb an axis",
                    twist.along
                )));
            }
            for &(_, source) in &followed {
                if !(source.share.is_finite() && (-1.0..=1.0).contains(&source.share)) {
                    return Err(refuse(format!(
                        "its share {} is not a number from -1 to 1 (its share of \"{}\")",
                        source.share, source.bone
                    )));
                }
            }
            // Stable, and any tie is a bone listed twice, refused next.
            followed.sort_by_key(|&(index, _)| index);
            if let Some(pair) = followed.windows(2).find(|pair| pair[0].0 == pair[1].0) {
                return Err(refuse(format!(
                    "it follows \"{}\" twice: list each bone it follows once, with its whole \
                     share",
                    pair[0].1.bone
                )));
            }
            if bound.iter().any(|(other, _)| other.bone == bone) {
                return Err(refuse(
                    "the bone is driven twice: one bone, one driver".to_string(),
                ));
            }
            let rest = joints
                .get(bone)
                .map_or(Transform::IDENTITY, |joint| joint.rest);
            let sources = (followed.iter())
                .map(|&(index, source)| BoundSource {
                    followed: index,
                    follows_parent: index == parent,
                    share: source.share,
                    followed_rest_inverse: joints
                        .get(index)
                        .map_or(Quat::IDENTITY, |joint| joint.rest.rotation)
                        .conjugate(),
                })
                .collect();
            let names = Names {
                bone: twist.bone.clone(),
                sources: followed.iter().map(|(_, s)| s.bone.clone()).collect(),
            };
            bound.push((
                Bound {
                    bone,
                    axis: reach / length,
                    rest,
                    sources,
                },
                names,
            ));
        }
        // Indices are unique (a bone driven twice is refused), so the order has no ties.
        bound.sort_by_key(|(bound, _)| bound.bone);
        let (bound, names) = bound.into_iter().unzip();
        Ok(Drivers {
            skeleton: skeleton.name().to_string(),
            bones: skeleton.len(),
            names,
            bound,
        })
    }

    /// The name of the skeleton these drivers were bound to.
    pub fn skeleton(&self) -> &str {
        &self.skeleton
    }

    /// How many bones are driven.
    pub fn len(&self) -> usize {
        self.bound.len()
    }

    /// Whether no bone is driven.
    pub fn is_empty(&self) -> bool {
        self.bound.is_empty()
    }

    /// Each driven bone of `pose` set to its rest turned by the sum of its shares of its
    /// followed bones' twists (the file header), in skeleton order. A pose that is not of every
    /// bone of the skeleton (a far pose, which has no driven bone) is left untouched; any other
    /// length is refused by whatever turns the pose into matrices next.
    pub fn drive(&self, pose: &mut Pose) {
        if pose.locals.len() != self.bones {
            return;
        }
        for bound in &self.bound {
            let Some(angle) = bound.turn_angle(&pose.locals) else {
                continue;
            };
            let (sin, cos) = (angle * 0.5).sin_cos();
            let axis = bound.axis;
            let turn = Quat::from_xyzw(axis.x * sin, axis.y * sin, axis.z * sin, cos);
            if let Some(local) = pose.locals.get_mut(bound.bone) {
                *local = Transform {
                    translation: turn * bound.rest.translation,
                    rotation: turn * bound.rest.rotation,
                    scale: bound.rest.scale,
                };
            }
        }
    }

    /// What each driven bone reads in `pose`, in skeleton order: each followed bone's twist and
    /// share, and the driven bone's own turn from rest, in degrees. Empty for a pose that is not
    /// of every bone (a far pose has no driven bone).
    pub fn read(&self, pose: &Pose) -> Vec<DrivenReading> {
        if pose.locals.len() != self.bones {
            return Vec::new();
        }
        let mut readings = Vec::with_capacity(self.bound.len());
        for (bound, names) in self.bound.iter().zip(&self.names) {
            let Some(driven) = pose.locals.get(bound.bone) else {
                continue;
            };
            let mut sources = Vec::with_capacity(bound.sources.len());
            for (source, name) in bound.sources.iter().zip(&names.sources) {
                let Some(followed) = pose.locals.get(source.followed) else {
                    continue;
                };
                sources.push(SourceReading {
                    bone: name.clone(),
                    twist_degrees: source.twist(followed.rotation, bound.axis).to_degrees(),
                    share: source.share,
                });
            }
            let own = twist_angle(
                driven.rotation * bound.rest.rotation.conjugate(),
                bound.axis,
            );
            readings.push(DrivenReading {
                bone: names.bone.clone(),
                sources,
                turn_degrees: own.to_degrees(),
            });
        }
        readings
    }
}

impl Bound {
    /// `Σ shareₖ·θₖ` over the sources, in their order, from the first product (the file
    /// header); None when a source's bone is not in `locals`, which `drive`'s length check
    /// rules out.
    fn turn_angle(&self, locals: &[Transform]) -> Option<f32> {
        let mut sum: Option<f32> = None;
        for source in &self.sources {
            let followed = locals.get(source.followed)?;
            let part = source.share * source.twist(followed.rotation, self.axis);
            sum = Some(match sum {
                Some(sum) => sum + part,
                None => part,
            });
        }
        sum
    }
}

impl BoundSource {
    /// The twist, in radians, about `axis` of the followed bone's `rotation`, its turn from rest
    /// read in the driven bone's parent's frame: `rest⁻¹·q` for the parent itself, `q·rest⁻¹`
    /// for a child of it.
    fn twist(&self, rotation: Quat, axis: Vec3) -> f32 {
        let turn = if self.follows_parent {
            self.followed_rest_inverse * rotation
        } else {
            rotation * self.followed_rest_inverse
        };
        twist_angle(turn, axis)
    }
}

/// The twist of `turn` about the unit `axis`, in radians in [−π, π] (the file header): the
/// quaternion put in the `w ≥ 0` half, ties at `w == 0` broken to `p ≥ 0`, then `2·atan2(p, w)`.
fn twist_angle(turn: Quat, axis: Vec3) -> f32 {
    let p = turn.x * axis.x + turn.y * axis.y + turn.z * axis.z;
    let w = turn.w;
    let flip = w < 0.0 || (w == 0.0 && p < 0.0);
    let (p, w) = if flip { (-p, -w) } else { (p, w) };
    // `abs` makes a `-0.0` a `+0.0`, so `atan2` never reads it as the far side of the circle;
    // adding `0.0` does the same for a `-0.0` angle.
    2.0 * p.atan2(w.abs()) + 0.0
}
