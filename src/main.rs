use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use guppty::ExecutionEngine;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const EMBEDDED_MAGIC: &[u8] = b"\nGUPPTY_EMBEDDED_PROGRAM_V1\n";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    project: ProjectManifest,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectManifest {
    name: String,
    entry: PathBuf,
}

struct LoadedManifest {
    path: PathBuf,
    project: ProjectManifest,
}

fn main() {
    if let Some((filename, source)) = embedded_program() {
        run_source(&filename, &source, false, false);
        return;
    }

    let args: Vec<String> = env::args().skip(1).collect();
    if let Err(message) = dispatch(&args) {
        eprintln!("{message}");
        std::process::exit(1);
    }
}

fn dispatch(args: &[String]) -> Result<(), String> {
    let Some(command) = args.first().map(String::as_str) else {
        print_help();
        return Err("Run `guppty help` to see what you can do.".to_string());
    };

    match command {
        "help" | "--help" | "-h" if args.len() == 1 => {
            print_help();
            Ok(())
        }
        "version" | "--version" | "-V" if args.len() == 1 => {
            println!("guppty {VERSION}");
            Ok(())
        }
        "new" if args.len() <= 2 => create_project(args.get(1).map(String::as_str)),
        "new" => Err("Usage: guppty new <project-name>".to_string()),
        "init" if args.len() == 1 => init_project(Path::new("."), None),
        "init" => Err("Usage: guppty init".to_string()),
        "run" => {
            let (requested, use_interpreter, instrument) = parse_source_args(&args[1..], true)?;
            let path = resolve_source(requested.as_deref())?;
            run_file(&path, use_interpreter, instrument);
            Ok(())
        }
        "check" => {
            let (requested, _, _) = parse_source_args(&args[1..], false)?;
            let path = resolve_source(requested.as_deref())?;
            let source = read_source(&path)?;
            compile_source(&path.display().to_string(), &source);
            println!("✓ {} is ready", path.display());
            Ok(())
        }
        "build" => build_project(args),
        "debug" => {
            let (requested, commands) = parse_debug_args(&args[1..])?;
            let path = resolve_source(requested.as_deref())?;
            debug_file(&path, commands.as_deref())?;
            Ok(())
        }
        option if option.starts_with('-') => Err(format!("Unknown option: {option}")),
        filename => {
            let path = PathBuf::from(filename);
            let (extra_path, use_interpreter, instrument) = parse_source_args(&args[1..], true)?;
            if let Some(extra) = extra_path {
                return Err(format!("Unexpected argument: {extra}"));
            }
            run_file(&path, use_interpreter, instrument);
            Ok(())
        }
    }
}

fn print_help() {
    println!(
        "Guppty {VERSION} — make and run .gup programs\n\n\
Usage:\n  \
  guppty new <name>       Create a fresh Guppty project\n  \
  guppty init             Create a project in this folder\n  \
  guppty run [file.gup]   Run a project or source file\n  \
  guppty debug [file.gup] Debug a program with breakpoints and stepping\n  \
  guppty check [file.gup] Check a program without running it\n  \
  guppty build [file.gup] Build a standalone executable\n  \
  guppty <file.gup>       Run a source file directly\n  \
  guppty version          Show the installed version\n\n\
Options:\n  \
  --interp                Use the tree-walking interpreter\n  \
  --instrument, --stats   Print phase duration and telemetry metrics\n  \
  -o, --output <path>     Choose the build output path\n  \
  -c, --commands <cmds>   Pass debugger commands (semicolon-separated)"
    );
}

fn create_project(name: Option<&str>) -> Result<(), String> {
    let name = name.ok_or_else(|| "Usage: guppty new <project-name>".to_string())?;
    validate_project_name(name)?;
    let root = PathBuf::from(name);
    if root.exists() {
        return Err(format!("A file or folder named '{name}' already exists."));
    }
    init_project(&root, Some(name))?;
    println!("\nNext steps:\n  cd {name}\n  guppty run\n  guppty build");
    Ok(())
}

fn init_project(root: &Path, supplied_name: Option<&str>) -> Result<(), String> {
    let inferred_name = root
        .canonicalize()
        .ok()
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "my-guppty-program".to_string());
    let name = supplied_name.unwrap_or(&inferred_name);
    validate_project_name(name)?;

    let manifest = root.join("guppty.toml");
    let source = root.join("src/main.gup");
    if manifest.exists() || source.exists() {
        return Err("This folder already contains a Guppty project.".to_string());
    }

    fs::create_dir_all(root.join("src"))
        .map_err(|error| format!("Could not create the project: {error}"))?;
    fs::write(
        &manifest,
        format!("[project]\nname = \"{name}\"\nentry = \"src/main.gup\"\n"),
    )
    .map_err(|error| format!("Could not write {}: {error}", manifest.display()))?;
    fs::write(
        &source,
        format!("// Welcome to {name}!\nmessage = \"Hello from {name}!\"\nout(message)\n"),
    )
    .map_err(|error| format!("Could not write {}: {error}", source.display()))?;
    fs::write(root.join(".gitignore"), "build/\n")
        .map_err(|error| format!("Could not write .gitignore: {error}"))?;

    println!("✓ Created {name}");
    println!("  {}", manifest.display());
    println!("  {}", source.display());
    Ok(())
}

fn validate_project_name(name: &str) -> Result<(), String> {
    let valid = !name.is_empty()
        && !name.starts_with(['-', '.'])
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'));
    if valid {
        Ok(())
    } else {
        Err("Project names may contain letters, numbers, dashes, and underscores.".to_string())
    }
}

fn build_project(args: &[String]) -> Result<(), String> {
    let mut requested_source: Option<&str> = None;
    let mut output: Option<PathBuf> = None;
    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "-o" | "--output" => {
                index += 1;
                let path = args
                    .get(index)
                    .ok_or_else(|| "--output needs a path".to_string())?;
                output = Some(PathBuf::from(path));
            }
            option if option.starts_with('-') => return Err(format!("Unknown option: {option}")),
            source if requested_source.is_none() => requested_source = Some(source),
            extra => return Err(format!("Unexpected argument: {extra}")),
        }
        index += 1;
    }

    let source_path = resolve_source(requested_source)?;
    let source = read_source(&source_path)?;
    compile_source(&source_path.display().to_string(), &source);

    let output_path = output.unwrap_or_else(|| default_build_path(&source_path));
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
    }

    let current_exe = env::current_exe()
        .map_err(|error| format!("Could not locate the Guppty executable: {error}"))?;
    fs::copy(&current_exe, &output_path)
        .map_err(|error| format!("Could not create {}: {error}", output_path.display()))?;
    let mut artifact = OpenOptions::new()
        .append(true)
        .open(&output_path)
        .map_err(|error| format!("Could not finish {}: {error}", output_path.display()))?;
    artifact
        .write_all(source.as_bytes())
        .and_then(|_| artifact.write_all(&(source.len() as u64).to_le_bytes()))
        .and_then(|_| artifact.write_all(EMBEDDED_MAGIC))
        .map_err(|error| format!("Could not finish {}: {error}", output_path.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&output_path, fs::Permissions::from_mode(0o755))
            .map_err(|error| format!("Could not make the build executable: {error}"))?;
    }

    println!("✓ Built {}", output_path.display());
    println!("  Run it with: {}", display_executable_path(&output_path));
    Ok(())
}

fn default_build_path(source: &Path) -> PathBuf {
    let stem = source
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("program");
    let project_name = project_name_from_manifest().unwrap_or_else(|| stem.to_string());
    let extension = if cfg!(windows) { ".exe" } else { "" };
    PathBuf::from(format!("build/{project_name}{extension}"))
}

fn project_name_from_manifest() -> Option<String> {
    load_project_manifest()
        .ok()
        .map(|manifest| manifest.project.name)
}

fn resolve_source(requested: Option<&str>) -> Result<PathBuf, String> {
    if let Some(path) = requested {
        return Ok(PathBuf::from(path));
    }
    let manifest = load_project_manifest()?;
    let root = manifest
        .path
        .parent()
        .expect("a manifest path always has a parent");
    Ok(root.join(manifest.project.entry))
}

fn load_project_manifest() -> Result<LoadedManifest, String> {
    let start =
        env::current_dir().map_err(|error| format!("Could not read this folder: {error}"))?;
    let path = start
        .ancestors()
        .map(|folder| folder.join("guppty.toml"))
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| {
            "No guppty.toml was found here or in a parent folder. Run `guppty new <name>` first."
                .to_string()
        })?;
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let manifest: Manifest = toml::from_str(&text).map_err(|error| {
        format!(
            "{} has a project setting I cannot use: {error}",
            path.display()
        )
    })?;

    validate_project_name(&manifest.project.name)
        .map_err(|error| format!("{}: project.name: {error}", path.display()))?;
    if manifest
        .project
        .entry
        .extension()
        .and_then(|value| value.to_str())
        != Some("gup")
    {
        return Err(format!(
            "{}: project.entry must point to a .gup file.",
            path.display()
        ));
    }
    if manifest.project.entry.is_absolute() {
        return Err(format!(
            "{}: project.entry must stay inside the project and be a relative path.",
            path.display()
        ));
    }

    Ok(LoadedManifest {
        path,
        project: manifest.project,
    })
}

fn parse_source_args(
    args: &[String],
    allow_interpreter: bool,
) -> Result<(Option<String>, bool, bool), String> {
    let mut source = None;
    let mut use_interpreter = false;
    let mut instrument = false;
    let mut options_ended = false;

    for argument in args {
        match argument.as_str() {
            "--" if !options_ended => options_ended = true,
            "--interp" if !options_ended && allow_interpreter && !use_interpreter => {
                use_interpreter = true;
            }
            "--interp" if !options_ended && !allow_interpreter => {
                return Err(
                    "The check command does not run a backend, so --interp is not valid."
                        .to_string(),
                );
            }
            "--instrument" | "--stats" if !options_ended => {
                instrument = true;
            }
            option if !options_ended && option.starts_with('-') => {
                return Err(format!("Unknown option: {option}"));
            }
            value if source.is_none() => source = Some(value.to_string()),
            extra => return Err(format!("Unexpected argument: {extra}")),
        }
    }

    Ok((source, use_interpreter, instrument))
}

fn parse_debug_args(args: &[String]) -> Result<(Option<String>, Option<String>), String> {
    let mut source = None;
    let mut commands = None;
    let mut options_ended = false;
    let mut index = 0;

    while index < args.len() {
        let argument = &args[index];
        match argument.as_str() {
            "--" if !options_ended => {
                options_ended = true;
                index += 1;
            }
            "-c" | "--commands" if !options_ended => {
                if commands.is_some() {
                    return Err("Repeated --commands option is not allowed.".to_string());
                }
                index += 1;
                if index >= args.len() {
                    return Err("Option --commands requires an argument.".to_string());
                }
                commands = Some(args[index].clone());
                index += 1;
            }
            option if !options_ended && option.starts_with('-') => {
                return Err(format!("Unknown option: {option}"));
            }
            value if source.is_none() => {
                source = Some(value.to_string());
                index += 1;
            }
            extra => return Err(format!("Unexpected argument: {extra}")),
        }
    }

    Ok((source, commands))
}

fn display_executable_path(path: &Path) -> String {
    if path.components().count() == 2 && !path.is_absolute() {
        format!("./{}", path.display())
    } else {
        path.display().to_string()
    }
}

fn read_source(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| {
        format!(
            "Oops! I couldn't read the file '{}': {error}",
            path.display()
        )
    })
}

fn run_file(path: &Path, use_interpreter: bool, instrument: bool) {
    let source = read_source(path).unwrap_or_else(|message| exit_with_message(message));
    run_source(
        &path.display().to_string(),
        &source,
        use_interpreter,
        instrument,
    );
}

fn debug_file(path: &Path, commands: Option<&str>) -> Result<(), String> {
    let source = read_source(path)?;
    debug_source(&path.display().to_string(), &source, commands);
    Ok(())
}

fn debug_source(filename: &str, source: &str, commands: Option<&str>) {
    let tokens = guppty::lex(source).unwrap_or_else(|error| {
        exit_with_message(error.render(filename, source));
    });
    let program = guppty::parse(tokens).unwrap_or_else(|error| {
        exit_with_message(error.render(filename, source));
    });
    let script = guppty::compile(&program).unwrap_or_else(|error| {
        exit_with_message(error.render(filename, source));
    });

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let is_interactive = commands.is_none();
    let mut dbg = guppty::debugger::Debugger::new(
        filename.to_string(),
        source.to_string(),
        stdin.lock(),
        stdout.lock(),
        is_interactive,
    );

    if let Some(cmds) = commands {
        dbg.queue_commands(cmds);
    }

    if is_interactive {
        println!("Guppty Debugger (guppty-debug) v{VERSION}");
        println!("Debugging {filename}");
        println!("Type 'help' for commands, 'continue' to run, 'step' to step.\n");
    }

    if let Err(error) = guppty::vm::run_with_debugger(script, &mut dbg) {
        exit_with_message(error.render(filename, source));
    }
}

fn compile_source(filename: &str, source: &str) {
    guppty::check(source).unwrap_or_else(|error| {
        exit_with_message(error.render(filename, source));
    });
}

fn run_source(filename: &str, source: &str, use_interpreter: bool, instrument: bool) {
    if instrument {
        let engine = if use_interpreter {
            ExecutionEngine::Interpreter
        } else {
            ExecutionEngine::Vm
        };
        match guppty::execute_instrumented(source, engine) {
            Ok(stats) => {
                eprintln!(
                    "[Guppty Telemetry v{}] Lex: {:?} ({} tokens) | Parse: {:?} ({} stmts) | Compile: {:?} ({} bytes) | Exec: {:?} | Total: {:?}",
                    stats.compiler_version,
                    stats.lex_duration,
                    stats.token_count,
                    stats.parse_duration,
                    stats.ast_statement_count,
                    stats.compile_duration.unwrap_or_default(),
                    stats.bytecode_bytes.unwrap_or_default(),
                    stats.execute_duration,
                    stats.total_duration,
                );
            }
            Err(error) => {
                exit_with_message(error.render(filename, source));
            }
        }
    } else {
        let tokens = guppty::lex(source).unwrap_or_else(|error| {
            exit_with_message(error.render(filename, source));
        });
        let program = guppty::parse(tokens).unwrap_or_else(|error| {
            exit_with_message(error.render(filename, source));
        });

        if use_interpreter {
            guppty::interpret(program).unwrap_or_else(|error| {
                exit_with_message(error.render(filename, source));
            });
        } else {
            let script = guppty::compile(&program).unwrap_or_else(|error| {
                exit_with_message(error.render(filename, source));
            });
            guppty::run_vm(script).unwrap_or_else(|error| {
                exit_with_message(error.render(filename, source));
            });
        }
    }
}

fn embedded_program() -> Option<(String, String)> {
    let executable = env::current_exe().ok()?;
    let bytes = fs::read(executable).ok()?;
    if !bytes.ends_with(EMBEDDED_MAGIC) || bytes.len() < EMBEDDED_MAGIC.len() + 8 {
        return None;
    }
    let length_end = bytes.len() - EMBEDDED_MAGIC.len();
    let length_start = length_end - 8;
    let length = u64::from_le_bytes(bytes[length_start..length_end].try_into().ok()?) as usize;
    let source_start = length_start.checked_sub(length)?;
    let source = String::from_utf8(bytes[source_start..length_start].to_vec()).ok()?;
    Some(("<built Guppty program>".to_string(), source))
}

fn exit_with_message(message: String) -> ! {
    eprintln!("{message}");
    std::process::exit(1);
}
