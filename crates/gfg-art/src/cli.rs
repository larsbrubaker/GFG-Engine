// The command line of `gfg-art`: parses the subcommand and its flags, fills what a flag leaves
// out from `art/bridge.json` (config.rs) and runs the job (openai.rs and origin.rs for `image`
// and `models`, reduce.rs for `reduce`; the meshy commands' flags are meshy_cli.rs's). `HELP`
// (help.rs) is the tool's usage documentation.
//
// A game's own art tool builds on this: it parses with `parse` (naming its own switches), and
// hands a command it does not know to `run_command`, which runs the engine's commands and says
// None for any other. What the process environment supplies (the working folder,
// `OPEN_AI_API_KEY`, `MESHY_API_KEY`, `BLENDER`) arrives as a `Context`, with the settings
// sections that are the game's own, so a test runs the same code with its own values and never
// reads the developer's.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::blender::BLENDER_VAR;
use crate::config::{default_config_path, tolerance_problem, BridgeConfig};
use crate::key::{env_file_to_read, find_root, resolve_key, KEY_VAR, MESHY_KEY_VAR};
use crate::meshy_cli;
use crate::openai::{self, ImageRequest};
use crate::origin::{
    sha256_hex, sidecar_path, write_generated_from, FileReport, Provenance, ReferencePicture,
};
use crate::reduce::{reduce_glb, ReduceRequest};
use crate::{ArtError, Result};

pub use crate::help::HELP;

/// What the process environment gives a run.
#[derive(Debug, Clone, Default)]
pub struct Context {
    /// The folder the tool runs in; the checkout's root is found from it.
    pub cwd: PathBuf,
    /// `OPEN_AI_API_KEY`, when set.
    pub key_from_env: Option<String>,
    /// `MESHY_API_KEY`, when set.
    pub meshy_key_from_env: Option<String>,
    /// `BLENDER`, when set.
    pub blender_from_env: Option<OsString>,
    /// The sections of the settings file that are the game's own (`BridgeConfig::parse_with`):
    /// none for `gfg-art` itself.
    pub game_sections: Vec<String>,
}

impl Context {
    /// The real process's environment.
    pub fn from_process() -> Result<Context> {
        Ok(Context {
            cwd: std::env::current_dir()
                .map_err(|e| ArtError::new(format!("could not read the working folder: {e}")))?,
            key_from_env: std::env::var(KEY_VAR).ok(),
            meshy_key_from_env: std::env::var(MESHY_KEY_VAR).ok(),
            blender_from_env: std::env::var_os(BLENDER_VAR),
            game_sections: Vec::new(),
        })
    }
}

/// Runs the tool on `args` (without the program name) in the real environment, printing to
/// stdout.
pub fn run(args: &[String]) -> Result<()> {
    let context = Context::from_process()?;
    run_in(args, &context, &mut std::io::stdout())
}

/// Flags every command takes.
#[derive(Debug, Default)]
pub struct Common {
    pub config: Option<PathBuf>,
    pub endpoint: Option<String>,
    pub env_file: Option<PathBuf>,
}

/// The flags of one command line, split into flags with values, switches and what follows `--`.
#[derive(Debug, Default)]
pub struct Parsed {
    values: Vec<(String, String)>,
    switches: Vec<String>,
    pub rest: Vec<String>,
}

/// The switches (flags with no value) the engine's commands take.
pub const SWITCHES: [&str; 3] = ["--transparent", "--help", "--resume"];

/// The command line `args` split into flags with values, the `switches` named (a flag with no
/// value) and what follows `--`.
pub fn parse(args: &[String], switches: &[&str]) -> Result<Parsed> {
    let mut parsed = Parsed::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--" {
            parsed.rest = iter.cloned().collect();
            break;
        }
        if switches.contains(&arg.as_str()) {
            parsed.switches.push(arg.clone());
        } else if arg.starts_with("--") {
            let value = iter
                .next()
                .ok_or_else(|| ArtError::new(format!("{arg} needs a value (see --help)")))?;
            parsed.values.push((arg.clone(), value.clone()));
        } else {
            return Err(ArtError::new(format!(
                "unexpected `{arg}`: flags take the form --name <value> (see --help)"
            )));
        }
    }
    Ok(parsed)
}

impl Parsed {
    pub fn take(&mut self, name: &str) -> Option<String> {
        let at = self.values.iter().position(|(n, _)| n == name)?;
        Some(self.values.remove(at).1)
    }

    pub fn switch(&mut self, name: &str) -> bool {
        let before = self.switches.len();
        self.switches.retain(|s| s != name);
        self.switches.len() != before
    }

    pub fn common(&mut self) -> Common {
        Common {
            config: self.take("--config").map(PathBuf::from),
            endpoint: self.take("--endpoint"),
            env_file: self.take("--env-file").map(PathBuf::from),
        }
    }

    /// Fails on any flag the command did not take, naming it.
    pub fn finish(&self, command: &str) -> Result<()> {
        let left: Vec<&str> = self
            .values
            .iter()
            .map(|(n, _)| n.as_str())
            .chain(self.switches.iter().map(String::as_str))
            .collect();
        if left.is_empty() {
            Ok(())
        } else {
            Err(ArtError::new(format!(
                "`{command}` does not take {} (see --help)",
                left.join(", ")
            )))
        }
    }
}

pub fn required(value: Option<String>, flag: &str, command: &str) -> Result<String> {
    value.ok_or_else(|| ArtError::new(format!("`{command}` needs {flag} (see --help)")))
}

/// A path relative to the working folder.
pub fn resolve(context: &Context, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        context.cwd.join(path)
    }
}

pub fn load_config(context: &Context, common: &Common) -> Result<BridgeConfig> {
    let path = match &common.config {
        Some(path) => resolve(context, path),
        None => {
            let root = find_root(&context.cwd).ok_or_else(|| {
                ArtError::new(
                    "not inside a checkout (no Cargo.toml with [workspace] above the working \
                     folder): run the tool in the repository or pass --config <path>",
                )
            })?;
            default_config_path(&root)
        }
    };
    let mut config = BridgeConfig::load_with(&path, &context.game_sections)?;
    if let Some(endpoint) = &common.endpoint {
        config.endpoint = endpoint.clone();
    }
    Ok(config)
}

pub fn key(context: &Context, common: &Common) -> Result<String> {
    let root = find_root(&context.cwd);
    let flag = common.env_file.as_ref().map(|p| resolve(context, p));
    let file = env_file_to_read(flag.as_deref(), root.as_deref());
    resolve_key(context.key_from_env.clone(), file.as_deref())
}

pub fn say(out: &mut dyn Write, line: &str) -> Result<()> {
    writeln!(out, "{line}").map_err(|e| ArtError::new(format!("could not print: {e}")))
}

/// The command `args` name and the flags after it: `meshy` names its own subcommand before its
/// flags (`meshy bake`).
pub fn split_command(args: &[String]) -> Option<(String, &[String])> {
    let (command, flags) = args.split_first()?;
    Some(match (command.as_str(), flags.split_first()) {
        ("meshy", Some((sub, rest))) if !sub.starts_with("--") => (format!("meshy {sub}"), rest),
        _ => (command.clone(), flags),
    })
}

/// The engine's commands, as `run_command` runs them.
pub const COMMANDS: [&str; 7] = [
    "image",
    "models",
    "reduce",
    "meshy generate",
    "meshy adopt",
    "meshy bake",
    "meshy check",
];

/// Runs the tool on `args` with what `context` gives it, printing to `out`.
pub fn run_in(args: &[String], context: &Context, out: &mut dyn Write) -> Result<()> {
    let Some((command, flags)) = split_command(args) else {
        return say(out, HELP);
    };
    let mut parsed = parse(flags, &SWITCHES)?;
    if command == "--help" || command == "help" || parsed.switch("--help") {
        return say(out, HELP);
    }
    run_command(&command, &mut parsed, context, out).unwrap_or_else(|| {
        Err(ArtError::new(format!(
            "unknown command `{command}`: the commands are image, models, reduce, meshy \
             generate, meshy adopt, meshy bake and meshy check (see --help)"
        )))
    })
}

/// Runs the engine's `command` with its `parsed` flags; None when `command` is not one of
/// `COMMANDS`, for a game's tool to run as its own.
pub fn run_command(
    command: &str,
    parsed: &mut Parsed,
    context: &Context,
    out: &mut dyn Write,
) -> Option<Result<()>> {
    Some(match command {
        "image" => image(parsed, context, out),
        "models" => models(parsed, context, out),
        "reduce" => reduce(parsed, context, out),
        "meshy generate" => meshy_cli::generate(parsed, context, out),
        "meshy adopt" => meshy_cli::adopt(parsed, context, out),
        "meshy bake" | "meshy check" => meshy_cli::blender(command, parsed, context, out),
        _ => return None,
    })
}

fn image(parsed: &mut Parsed, context: &Context, out: &mut dyn Write) -> Result<()> {
    let common = parsed.common();
    let prompt = required(parsed.take("--prompt"), "--prompt <text>", "image")?;
    let out_path = resolve(
        context,
        Path::new(&required(
            parsed.take("--out"),
            "--out <path.png>",
            "image",
        )?),
    );
    let size = parsed.take("--size");
    let quality = parsed.take("--quality");
    let model = parsed.take("--model");
    let transparent = parsed.switch("--transparent");
    let mut named = Vec::new();
    while let Some(path) = parsed.take("--reference") {
        named.push(resolve(context, Path::new(&path)));
    }
    parsed.finish("image")?;
    if !parsed.rest.is_empty() {
        return Err(ArtError::new("`image` takes nothing after `--`"));
    }
    let config = load_config(context, &common)?;
    let (references, pictures) = reference_pictures(context, &named)?;
    let request = ImageRequest {
        model: model.unwrap_or(config.model),
        prompt,
        size: size.unwrap_or(config.size),
        quality: quality.unwrap_or(config.quality),
        transparent,
        references: pictures,
    };
    let key = key(context, &common)?;
    let png = openai::generate_image(&config.endpoint, &key, &request)?;
    let asked = Provenance {
        model: &request.model,
        prompt: &request.prompt,
        size: &request.size,
        quality: &request.quality,
        transparent: request.transparent,
    };
    let report = write_generated_from(&out_path, &png, &asked, references)?;
    say(out, &report.line())?;
    say(out, &format!("{}", sidecar_path(&out_path).display()))
}

/// The pictures at `named` as an image's sidecar names them (from the checkout's root when they
/// are in it), and their bytes, refusing one that cannot be read or is not a PNG.
fn reference_pictures(
    context: &Context,
    named: &[PathBuf],
) -> Result<(Vec<ReferencePicture>, Vec<Vec<u8>>)> {
    if named.len() > openai::REFERENCES_MAX {
        return Err(ArtError::new(format!(
            "{} --reference pictures: the API takes at most {}",
            named.len(),
            openai::REFERENCES_MAX
        )));
    }
    let root = find_root(&context.cwd);
    let mut records = Vec::new();
    let mut pictures = Vec::new();
    for path in named {
        let bytes = std::fs::read(path).map_err(|e| {
            ArtError::new(format!(
                "could not read the --reference {}: {e}",
                path.display()
            ))
        })?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(ArtError::new(format!(
                "the --reference {} is not a PNG",
                path.display()
            )));
        }
        records.push(ReferencePicture {
            path: crate::bake_record::shown(path, root.as_deref()),
            sha256: sha256_hex(&bytes),
        });
        pictures.push(bytes);
    }
    Ok((records, pictures))
}

fn models(parsed: &mut Parsed, context: &Context, out: &mut dyn Write) -> Result<()> {
    let common = parsed.common();
    parsed.finish("models")?;
    let config = load_config(context, &common)?;
    let key = key(context, &common)?;
    let ids = openai::list_models(&config.endpoint, &key)?;
    for id in openai::image_models(&ids) {
        say(out, &id)?;
    }
    say(
        out,
        &format!(
            "({} model ids in all; the image models are listed above)",
            ids.len()
        ),
    )
}

fn reduce(parsed: &mut Parsed, context: &Context, out: &mut dyn Write) -> Result<()> {
    let started = std::time::Instant::now();
    let common = parsed.common();
    let source = required(parsed.take("--in"), "--in <full.glb>", "reduce")?;
    let target = required(parsed.take("--out"), "--out <small.glb>", "reduce")?;
    let triangles = required(parsed.take("--triangles"), "--triangles <N>", "reduce")?;
    let tolerance = parsed.take("--tolerance");
    parsed.finish("reduce")?;
    if !parsed.rest.is_empty() {
        return Err(ArtError::new("`reduce` takes nothing after `--`"));
    }
    let triangles: usize = triangles.parse().map_err(|_| {
        ArtError::new(format!(
            "--triangles {triangles} is not a whole number of triangles, like 3000"
        ))
    })?;
    let tolerance = match tolerance {
        Some(text) => {
            let percent: f64 = text.parse().map_err(|_| {
                ArtError::new(format!(
                    "--tolerance {text} is not a number of percent, like 3"
                ))
            })?;
            if let Some(why) = tolerance_problem(percent) {
                return Err(ArtError::new(format!("--tolerance {why}")));
            }
            percent
        }
        None => {
            load_config(context, &common)?
                .reduce
                .ok_or_else(|| {
                    ArtError::new(
                        "the bridge settings have no `reduce` section: add one with its \
                         tolerance, or pass --tolerance <percent>",
                    )
                })?
                .tolerance
        }
    };
    let source = resolve(context, Path::new(&source));
    let target = resolve(context, Path::new(&target));
    let bytes = std::fs::read(&source)
        .map_err(|e| ArtError::new(format!("could not read {}: {e}", source.display())))?;
    let name = source.display().to_string();
    let (glb, report) = reduce_glb(
        &bytes,
        &name,
        ReduceRequest {
            triangles,
            tolerance,
        },
    )?;
    std::fs::write(&target, &glb)
        .map_err(|e| ArtError::new(format!("could not write {}: {e}", target.display())))?;
    for line in report.lines() {
        say(out, &line)?;
    }
    let written = FileReport {
        path: target,
        bytes: glb.len() as u64,
        sha256: sha256_hex(&glb),
    };
    say(out, &written.line())?;
    say(
        out,
        &format!("seconds: {:.1}", started.elapsed().as_secs_f64()),
    )
}
