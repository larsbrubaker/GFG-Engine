//! The one error of the animation runtime: a refusal in plain words. A skeleton refused when it
//! is made (`skeleton.rs`), a clip refused when it is bound (`clip.rs`) and a pose that does not
//! fit its skeleton (`pose.rs`) all say which bone, which clip and what is wrong, so a developer
//! reading it knows which file to open.

use std::fmt;

/// Why a skeleton, a clip or a pose was refused, in words that name the bone and the clip.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AnimError(pub String);

impl fmt::Display for AnimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AnimError {}
