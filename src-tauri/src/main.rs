#![cfg_attr(windows, windows_subsystem = "windows")]
mod blender;
mod project;

use project::{Meta, Project, Res, LIMIT};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};
use tauri::{Manager, State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

const DOCS: &str =
    "https://github.com/ZinexDa/Sonic-Rush-Modding-Tool/blob/main/docs/USER_GUIDE.md";
#[derive(Serialize, Deserialize, Default)]
struct Config {
    disc: Option<PathBuf>,
    blender: Option<PathBuf>,
}
#[derive(Default)]
struct Session {
    project: Option<PathBuf>,
    config: Config,
    picked: HashSet<PathBuf>,
    settings: PathBuf,
}
#[derive(Serialize)]
struct Snapshot {
    report: Option<serde_json::Value>,
    project: Option<Project>,
    disc: Option<PathBuf>,
    blender: Option<PathBuf>,
    docs: &'static str,
}
type Store<'a> = State<'a, Mutex<Session>>;
type Reply<T> = Result<T, String>;
fn with<T>(state: Store<'_>, run: impl FnOnce(&mut Session) -> Res<T>) -> Reply<T> {
    let mut s = state
        .try_lock()
        .map_err(|_| "Please wait for the current operation.")?;
    run(&mut s).map_err(|e| e.to_string())
}

fn pick(w: &WebviewWindow, title: &str, extensions: Option<&[&str]>) -> Res<Option<PathBuf>> {
    let dialog = w.dialog().file().set_parent(w).set_title(title);
    let choice = match extensions {
        None => dialog.blocking_pick_folder(),
        Some([]) => dialog.blocking_pick_file(),
        Some(ext) => dialog.add_filter(title, ext).blocking_pick_file(),
    };
    Ok(choice.map(|f| f.into_path()).transpose()?)
}
fn confirm(w: &WebviewWindow, message: String) -> Res<()> {
    if w.dialog()
        .message(message)
        .parent(w)
        .title("Sonic Rush Modding Tool")
        .buttons(MessageDialogButtons::OkCancel)
        .blocking_show()
    {
        Ok(())
    } else {
        Err("Cancelled.".into())
    }
}
fn save(w: &WebviewWindow, suggested: &str, ext: &str) -> Res<Option<PathBuf>> {
    let Some(file) = w
        .dialog()
        .file()
        .set_parent(w)
        .set_file_name(suggested)
        .add_filter(ext.to_uppercase(), &[ext])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let mut path = file.into_path()?;
    if path.extension().is_none() {
        path.set_extension(ext);
    }
    if !path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case(ext))
    {
        return Err(format!("Choose a .{ext} file.").into());
    }
    Ok(Some(path))
}
impl Session {
    fn snapshot(&self) -> Res<Snapshot> {
        Ok(Snapshot {
            report: None,
            project: self.project.as_deref().map(Project::load).transpose()?,
            disc: self.config.disc.clone(),
            blender: self.config.blender.clone(),
            docs: DOCS,
        })
    }
    fn root(&self) -> Res<&Path> {
        self.project
            .as_deref()
            .ok_or_else(|| "Open a project first.".into())
    }
    fn disc(&self) -> Res<&Path> {
        self.config
            .disc
            .as_deref()
            .ok_or_else(|| "Choose your imported disc folder.".into())
    }
    fn selected(&self, path: &str) -> Res<&Path> {
        self.picked
            .get(Path::new(path))
            .map(PathBuf::as_path)
            .ok_or_else(|| "Choose a local source file first.".into())
    }
    fn dest(&self, path: &str) -> Res<PathBuf> {
        project::asset(&self.root()?.join("disc"), path)
    }
    fn target(&self, w: &WebviewWindow, path: &str) -> Res<PathBuf> {
        let out = self.dest(path)?;
        if out.exists() {
            confirm(w, format!("Replace disc/{path} in this project?"))?;
        }
        Ok(out)
    }
    fn persist(&self) -> Res<Snapshot> {
        project::put(&self.settings, &serde_json::to_vec(&self.config)?)?;
        self.snapshot()
    }
}
#[tauri::command(async)]
fn status(state: Store<'_>) -> Reply<Snapshot> {
    with(state, |s| s.snapshot())
}

#[tauri::command(async)]
fn create_project(window: WebviewWindow, state: Store<'_>, meta: Meta) -> Reply<Snapshot> {
    with(state, |s| {
        let ini = meta.ini()?;
        if let Some(parent) = pick(&window, "Choose a parent folder", None)? {
            let root = parent.join(&meta.id);
            if root.exists() {
                return Err(
                    "A folder with this ID already exists. Choose a different parent or ID.".into(),
                );
            }
            fs::create_dir(&root)?;
            fs::create_dir(root.join("disc"))?;
            project::put(&root.join("mod.ini"), ini.as_bytes())?;
            s.project = Some(root);
        }
        s.snapshot()
    })
}
#[tauri::command(async)]
fn open_project(window: WebviewWindow, state: Store<'_>) -> Reply<Snapshot> {
    with(state, |s| {
        if let Some(root) = pick(&window, "Open a folder containing mod.ini", None)? {
            if root.join(".sr-installed").exists() {
                return Err(
                    "Choose a working copy outside the launcher's managed mods folder.".into(),
                );
            }
            Project::load(&root)?;
            s.project = Some(root);
        }
        s.snapshot()
    })
}
#[tauri::command(async)]
fn save_project(state: Store<'_>, meta: Meta) -> Reply<Snapshot> {
    with(state, |s| {
        project::put(&s.root()?.join("mod.ini"), meta.ini()?.as_bytes())?;
        s.snapshot()
    })
}
#[tauri::command(async)]
fn set_disc(window: WebviewWindow, state: Store<'_>) -> Reply<Snapshot> {
    with(state, |s| {
        if let Some(root) = pick(&window, "Choose the port's converted disc folder", None)? {
            if !root.join("data.pak").is_file() && !root.join("player/son.dcm").is_file() {
                return Err(
                    "Choose the converted disc directory containing player/son.dcm or data.pak."
                        .into(),
                );
            }
            s.config.disc = Some(root);
        }
        s.persist()
    })
}
#[tauri::command(async)]
fn set_blender(window: WebviewWindow, state: Store<'_>) -> Reply<Snapshot> {
    with(state, |s| {
        if let Some(file) = pick(&window, "Choose Blender", Some(&["exe"]))? {
            if !file
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("blender.exe"))
            {
                return Err("Choose blender.exe.".into());
            }
            s.config.blender = Some(file);
        }
        s.persist()
    })
}
#[tauri::command(async)]
fn install_addon(window: WebviewWindow, state: Store<'_>) -> Reply<Option<String>> {
    with(state, |s| {
        let Some(exe) = s.config.blender.as_deref() else {
            return Ok(None);
        };
        confirm(
            &window,
            format!(
                "Install or update Sonic Rush in your Blender user add-ons folder using {}?",
                exe.display()
            ),
        )?;
        blender::run(exe, None)?;
        Ok(Some("Restart Blender to load the new add-on.".into()))
    })
}
#[tauri::command(async)]
fn select_file(window: WebviewWindow, state: Store<'_>, kind: String) -> Reply<Option<PathBuf>> {
    with(state, |s| {
        let exts: &[&str] = match kind.as_str() {
            "model" => &["fbx", "gltf", "glb", "blend"],
            "dcm" => &["dcm"],
            "dca" => &["dca"],
            "map" => &["json"],
            "texture" | "palette" | "asset" => &[],
            _ => return Err("Unknown file kind.".into()),
        };
        let result = pick(&window, "Select source", Some(exts))?;
        if let Some(ref file) = result {
            s.picked.insert(file.clone());
        }
        Ok(result)
    })
}
#[tauri::command(async)]
fn read_file(state: Store<'_>, path: String) -> Reply<tauri::ipc::Response> {
    with(state, |s| {
        let data = if let Some(key) = path.strip_prefix("base:") {
            project::base(s.disc()?, key)?
        } else if Path::new(&path).is_absolute() {
            project::read(s.selected(&path)?, LIMIT)?
        } else {
            project::read(&s.dest(&path)?, LIMIT)?
        };
        Ok(tauri::ipc::Response::new(data))
    })
}
#[tauri::command(async)]
fn import_file(
    window: WebviewWindow,
    state: Store<'_>,
    source: String,
    target: String,
) -> Reply<Snapshot> {
    with(state, |s| {
        let data = if source.is_empty() {
            let Some(src) = pick(&window, "Add file", Some(&[]))? else {
                return s.snapshot();
            };
            project::read(&src, LIMIT)?
        } else {
            project::read(s.selected(&source)?, LIMIT)?
        };
        project::verify(&target, &data)?;
        project::put(&s.target(&window, &target)?, &data)?;
        s.snapshot()
    })
}
#[tauri::command(async)]
fn remove_file(window: WebviewWindow, state: Store<'_>, path: String) -> Reply<Snapshot> {
    with(state, |s| {
        let file = s.dest(&path)?;
        confirm(&window, format!("Delete disc/{path} from this project?"))?;
        fs::remove_file(file)?;
        s.snapshot()
    })
}
#[tauri::command(async)]
fn write_file(
    window: WebviewWindow,
    state: Store<'_>,
    request: tauri::ipc::Request<'_>,
) -> Reply<Snapshot> {
    with(state, |s| {
        let encoded = request
            .headers()
            .get("x-rush-path")
            .ok_or("Missing resource path.")?
            .to_str()?;
        let path = percent_encoding::percent_decode_str(encoded).decode_utf8()?;
        let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
            return Err("Expected binary data.".into());
        };
        project::verify(&path, bytes)?;
        project::put(&s.target(&window, &path)?, bytes)?;
        s.snapshot()
    })
}
#[tauri::command(async)]
fn export_png(window: WebviewWindow, name: String, bytes: Vec<u8>) -> Reply<Option<PathBuf>> {
    (|| -> Res<_> {
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.len() > 16 << 20 {
            return Err("Invalid PNG.".into());
        }
        let filename = Path::new(&name)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("texture.png");
        let out = save(&window, filename, "png")?;
        if let Some(ref path) = out {
            project::put(path, &bytes)?
        }
        Ok(out)
    })()
    .map_err(|e| e.to_string())
}
#[tauri::command(async)]
fn validate_project(state: Store<'_>) -> Reply<String> {
    with(state, |s| {
        let p = Project::load(s.root()?)?;
        let fmt = if p.meta.gameplay.is_active() { 2 } else { 1 };
        Ok(format!("Format {fmt} · {} files · {} bytes\nPackage paths and sizes passed. Test game behavior in the launcher.",p.files.len(),p.validate()?))
    })
}
#[tauri::command(async)]
fn build_zip(window: WebviewWindow, state: Store<'_>) -> Reply<Option<PathBuf>> {
    with(state, |s| {
        let p = Project::load(s.root()?)?;
        p.validate()?;
        let out = save(&window, &format!("{}.zip", p.meta.id), "zip")?;
        if let Some(ref path) = out {
            if path.starts_with(p.root.join("disc")) {
                return Err("Save the ZIP outside disc/.".into());
            }
            p.zip(path)?
        }
        Ok(out)
    })
}
#[tauri::command(async)]
fn convert_model(
    window: WebviewWindow,
    state: Store<'_>,
    source: String,
    target: String,
    fit: String,
    map: String,
    texture_size: u32,
) -> Reply<Snapshot> {
    with(state, |s| {
        let exe = s.config.blender.as_deref().ok_or("Choose Blender first.")?;
        if !target.to_ascii_lowercase().ends_with(".dcm") {
            return Err("Choose a DCM destination.".into());
        }
        let template = project::base(s.disc()?, &target)?;
        let file = s.target(&window, &target)?;
        let (model, report) = blender::run_report(
            exe,
            Some(blender::Conversion {
                source: s.selected(&source)?,
                template: &template,
                map: if map.is_empty() {
                    None
                } else {
                    Some(s.selected(&map)?)
                },
                fit: &fit,
                size: texture_size,
            }),
        )?;
        project::put(&file, &model)?;
        let mut snapshot = s.snapshot()?;
        snapshot.report = Some(report);
        Ok(snapshot)
    })
}
fn open(path: &Path) -> Res<()> {
    #[cfg(windows)]
    let program = "explorer.exe";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let program = "xdg-open";
    Command::new(program).arg(path).spawn()?;
    Ok(())
}
#[tauri::command(async)]
fn open_docs() -> Reply<()> {
    open(Path::new(DOCS)).map_err(|e| e.to_string())
}
#[tauri::command(async)]
fn show_project(state: Store<'_>) -> Reply<()> {
    with(state, |s| open(s.root()?))
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let settings = app.path().app_config_dir()?.join("tool.json");
            let mut config: Config = fs::read(&settings)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            if config.blender.as_ref().is_none_or(|p| !p.is_file()) {
                config.blender = blender::detect()
            }
            app.manage(Mutex::new(Session {
                config,
                settings,
                ..Default::default()
            }));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            status,
            create_project,
            open_project,
            save_project,
            set_disc,
            set_blender,
            install_addon,
            select_file,
            import_file,
            remove_file,
            read_file,
            write_file,
            validate_project,
            build_zip,
            convert_model,
            export_png,
            open_docs,
            show_project
        ])
        .run(tauri::generate_context!())
        .expect("start Sonic Rush Modding Tool");
}
