// A generated character: a recipe with a `character` block is a whole figure, baked not as an
// item but as a game body. Meshy is asked for it in an A pose (`meshy_concept.rs`), and `meshy
// bake` runs `bake_character.py` in place of `bake_meshy.py` (`meshy_bake.rs`): the reduced
// sculpt is skinned to the skeleton of a body the game already has, brought to that body's rest
// and written with its nodes, skin and clips, so the character walks by them.
//
// The recipe's `longest_side_m` is the character's height, from the soles to the top of whatever
// it wears on its head: a standing figure's longest side. The block names the body whose
// skeleton it takes (`assets/meshes/body_<body>.glb`, an input of the bake's record) and, where
// what it wears hides what the rig measures, the measure itself: how far its trunk stands
// forward of the body's, and the height its shins are read at. The output is named for the item,
// `body_<item>.glb`, since the character is a body of its own.
//
// Its clothes are part of it, so what a worn piece must hide is named in `regions`: a hood, cut
// at a height and kept off the face (`blender/character_regions.py`). The bake gives each face
// its region (`_REGION`), and the body's file lists `rest` and then these names.
//
// A character looked at closely needs more texture and bytes than an item in a hand, so the
// game's checkout gives characters their own defaults in `art/character.json`
// (`CharacterSettings`; a file apart from `art/bridge.json`, which other bakes record as an
// input), and a recipe's `texture_px` may be 2048 (`CHARACTER_TEXTURE_SIDES`).
//
// The body's clips are copied into the character, so a body whose origin record gives a licence
// not ours is refused: the character's record has no place for another's terms.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::bake_record::AUTHORED_LICENSE;
use crate::meshy_recipe::{item_problem, MeshyRecipe};
use crate::origin::sidecar_path;
use crate::{ArtError, Result};

/// The bake script's name in this crate's `blender/` folder.
pub const CHARACTER_SCRIPT: &str = "bake_character.py";

/// Where a game's checkout keeps what a character is baked with.
pub const SETTINGS_PATH: &str = "art/character.json";

/// The one `format` of `SETTINGS_PATH` this tool reads.
pub const SETTINGS_FORMAT: u32 = 1;

/// The first region of a character with regions: the faces none of its own takes.
pub const REST_REGION: &str = "rest";

/// The pose Meshy is asked to build a character in, the one the rig is fitted to.
pub const POSE_MODE: &str = "a-pose";

/// The texture sides a character may be baked at.
pub const CHARACTER_TEXTURE_SIDES: [u32; 3] = [512, 1024, 2048];

/// The heights a shin may be read at, in metres: above the foot, below the knee.
pub const SHIN_RANGE_M: (f64, f64) = (0.05, 0.4);

/// The farthest a trunk may stand from the body's, either way, in metres.
pub const DEPTH_MAX_M: f64 = 0.3;

/// A part of the character a worn piece may hide, in its rest (metres, Z up, front +Y).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    /// What the body's file and an item's `covers` call it: lowercase letters, digits and `_`.
    pub name: String,
    /// The height its faces stand at or over.
    pub above_m: f64,
    /// What stays in sight: the faces inside this ellipsoid are not the region's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<Keep>,
}

/// An ellipsoid of the character that a region leaves out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keep {
    /// Its centre.
    pub at: [f64; 3],
    /// Its radii across, forward and up.
    pub radii: [f64; 3],
}

/// The recipe's `character` block, in the key order it is written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Character {
    /// The body whose skeleton, skin and clips the character takes: `human_heavy`.
    pub body: String,
    /// How far the trunk stands forward of the body's, for one whose cloak hides its waist;
    /// absent, measured there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_m: Option<f64>,
    /// The height the shins are read at, for one whose hem hangs lower; absent, the script's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shin_m: Option<f64>,
    /// The parts a worn piece may hide; empty for one nothing covers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<Region>,
}

impl Region {
    /// What makes the region unusable, if anything.
    fn problem(&self) -> Option<String> {
        let name = &self.name;
        if item_problem(name).is_some() || name == REST_REGION {
            return Some(format!(
                "character.regions `{name}` must be a name of lowercase letters, digits and `_`, \
                 and not `{REST_REGION}`, which is what no region takes"
            ));
        }
        if !(self.above_m.is_finite() && self.above_m > 0.0) {
            return Some(format!(
                "character.regions {name}: above_m {} must be a height above the ground",
                self.above_m
            ));
        }
        let keep = self.keep.as_ref()?;
        let fair = keep.at.iter().all(|v| v.is_finite())
            && keep.radii.iter().all(|r| r.is_finite() && *r > 0.0);
        (!fair).then(|| {
            format!("character.regions {name}: keep needs a finite `at` and `radii` above 0")
        })
    }
}

/// What a character is baked with in place of an item's settings: `SETTINGS_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterSettings {
    /// The file's format, `SETTINGS_FORMAT`.
    pub format: u32,
    /// The texture side a character's recipe without `texture_px` is baked at.
    pub texture_px: u32,
    /// The most bytes a baked character's `.glb` may be, its clips included.
    pub budget_bytes: u64,
}

/// Why `px` cannot be a character's texture side, if it cannot.
pub fn character_texture_problem(px: u32) -> Option<String> {
    (!CHARACTER_TEXTURE_SIDES.contains(&px))
        .then(|| format!("{px} must be 512, 1024 or 2048 for a character"))
}

impl CharacterSettings {
    /// Loads and checks the settings of the checkout rooted at `root`.
    pub fn load(root: &Path) -> Result<CharacterSettings> {
        let path = root.join(SETTINGS_PATH);
        let text = fs::read_to_string(&path).map_err(|e| {
            ArtError::new(format!(
                "could not read a character's settings {}: {e}. A character's bake needs its \
                 format, texture_px and budget_bytes",
                path.display()
            ))
        })?;
        let settings: CharacterSettings = serde_json::from_str(&text)
            .map_err(|e| ArtError::new(format!("{}: {e}", path.display())))?;
        match settings.problem() {
            Some(why) => Err(ArtError::new(format!("{}: {why}", path.display()))),
            None => Ok(settings),
        }
    }

    /// What makes the settings unusable, if anything.
    pub fn problem(&self) -> Option<String> {
        if self.format != SETTINGS_FORMAT {
            return Some(format!(
                "format {} is not the one this tool reads, {SETTINGS_FORMAT}",
                self.format
            ));
        }
        if let Some(why) = character_texture_problem(self.texture_px) {
            return Some(format!("texture_px {why}"));
        }
        (self.budget_bytes == 0).then(|| "budget_bytes must be above 0".to_string())
    }
}

impl Character {
    /// What makes the block unusable, if anything.
    pub fn problem(&self) -> Option<String> {
        if item_problem(&self.body).is_some() {
            return Some(format!(
                "character.body `{}` must be a body's id, lowercase letters, digits and `_`, \
                 like human_heavy",
                self.body
            ));
        }
        if let Some(depth) = self
            .depth_m
            .filter(|d| !(-DEPTH_MAX_M..=DEPTH_MAX_M).contains(d))
        {
            return Some(format!(
                "character.depth_m {depth} must be within {DEPTH_MAX_M} m of the body's trunk"
            ));
        }
        if let Some(why) = self.regions.iter().find_map(Region::problem) {
            return Some(why);
        }
        for (at, region) in self.regions.iter().enumerate() {
            if self.regions[..at].iter().any(|r| r.name == region.name) {
                return Some(format!("character.regions names `{}` twice", region.name));
            }
        }
        let (low, high) = SHIN_RANGE_M;
        self.shin_m
            .filter(|s| !(low..=high).contains(s))
            .map(|shin| {
                format!(
                    "character.shin_m {shin} must be from {low} to {high}: above the foot and \
                     below the knee"
                )
            })
    }

    /// The mesh of the body whose skeleton the character takes.
    pub fn body_glb(&self, root: &Path) -> PathBuf {
        root.join(format!("assets/meshes/body_{}.glb", self.body))
    }
}

/// The bake script, `CHARACTER_SCRIPT` in this crate's `blender/` folder.
pub fn character_script() -> PathBuf {
    crate::scripts_dir().join(CHARACTER_SCRIPT)
}

/// Refuses a bake of the character `item` that cannot be made: one asked onto a body with
/// `--body` (its recipe names its skeleton), an output not named for it (`body_<item>.glb`), and
/// a body that is not here, has no origin record or whose record gives a licence not ours.
pub fn character_problem(
    root: &Path,
    item: &str,
    character: &Character,
    body: Option<&str>,
    out: Option<&Path>,
) -> Result<()> {
    if body.is_some() {
        return Err(ArtError::new(format!(
            "--body places an item on a body, and {item} is a character: its recipe's \
             character.body ({}) is the skeleton it takes. Leave --body out",
            character.body
        )));
    }
    let wanted = format!("body_{item}.glb");
    let named = out.and_then(|o| o.file_name()).map(|n| n.to_string_lossy());
    if named.as_deref() != Some(wanted.as_str()) {
        return Err(ArtError::new(format!(
            "--out must name the file {wanted}: a character is a body of its own, named for it"
        )));
    }
    let glb = character.body_glb(root);
    if !glb.is_file() {
        return Err(ArtError::new(format!(
            "no body at {}: {item}'s recipe takes its skeleton from character.body",
            glb.display()
        )));
    }
    let record = sidecar_path(&glb);
    let license = std::fs::read_to_string(&record)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value["license"].as_str().map(str::to_string));
    match license.as_deref() {
        Some(license) if license.starts_with(AUTHORED_LICENSE) => Ok(()),
        Some(license) => Err(ArtError::new(format!(
            "{} is under {license}: a character copies its body's skeleton and clips, so its \
             body must be ours",
            glb.display()
        ))),
        None => Err(ArtError::new(format!(
            "{} says no licence for the body {item} copies its skeleton and clips from",
            record.display()
        ))),
    }
}

/// The arguments `bake_character.py` takes besides the files, the texture side and the reach of
/// its rays, which every bake is given (`meshy_bake::bake`).
pub fn script_args(
    root: &Path,
    item: &str,
    recipe: &MeshyRecipe,
    character: &Character,
) -> Result<Vec<String>> {
    let mut args = vec![
        "--name".to_string(),
        format!("body_{item}.body"),
        "--body".to_string(),
        character.body_glb(root).display().to_string(),
        "--height".to_string(),
        recipe.longest_side_m.to_string(),
    ];
    for (name, value) in [("--depth", character.depth_m), ("--shin", character.shin_m)] {
        if let Some(value) = value {
            args.extend([name.to_string(), value.to_string()]);
        }
    }
    if !character.regions.is_empty() {
        let regions = serde_json::to_string(&character.regions)
            .map_err(|e| ArtError::new(format!("could not encode the regions: {e}")))?;
        args.extend(["--regions".to_string(), regions]);
    }
    Ok(args)
}
