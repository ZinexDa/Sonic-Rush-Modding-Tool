use super::project::{self, Res, LIMIT};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub fn detect() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("ProgramFiles")?).join("Blender Foundation");
    let mut candidates: Vec<_> = fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|d| d.path().join("blender.exe"))
        .filter(|f| f.is_file())
        .collect();
    candidates.sort();
    candidates.pop()
}

struct Job(PathBuf);
impl Drop for Job {
    fn drop(&mut self) {
        for name in ["sonic_rush.py", "template.dcm", "result.dcm"] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}
pub struct Conversion<'a> {
    pub source: &'a Path,
    pub template: &'a [u8],
    pub map: Option<&'a Path>,
    pub fit: &'a str,
    pub size: u32,
}

pub fn run(exe: &Path, task: Option<Conversion>) -> Res<Vec<u8>> {
    Ok(run_report(exe, task)?.0)
}
pub fn run_report(exe: &Path, task: Option<Conversion>) -> Res<(Vec<u8>, Value)> {
    let dir = std::env::temp_dir().join(format!(
        "rush-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&dir)?;
    let job = Job(dir);
    let script = job.0.join("sonic_rush.py");
    project::put(&script, include_bytes!("../../blender/sonic_rush.py"))?;
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.current_dir(&job.0)
        .args([
            "--background",
            "--factory-startup",
            "--disable-autoexec",
            "--python-exit-code",
            "1",
            "--python",
        ])
        .arg(script)
        .arg("--");
    let output = job.0.join("result.dcm");
    let conversion = task.is_some();
    if let Some(c) = task {
        if !matches!(c.fit, "auto" | "exact") || !matches!(c.size, 0 | 64 | 128 | 256 | 512) {
            return Err("Invalid conversion settings.".into());
        }
        let template = job.0.join("template.dcm");
        project::put(&template, c.template)?;
        cmd.arg("--input")
            .arg(c.source)
            .arg("--template")
            .arg(template)
            .arg("--output")
            .arg(&output)
            .args(["--fit", c.fit, "--texture-size", &c.size.to_string()]);
        if let Some(map) = c.map {
            cmd.arg("--map").arg(map);
        }
    } else {
        cmd.arg("--install");
    }
    let result = cmd.output()?;
    let text = String::from_utf8_lossy(&result.stdout);
    let summary = text
        .lines()
        .rev()
        .find_map(|s| s.strip_prefix("RUSH_RESULT "))
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    if !result.status.success() || summary.as_ref().and_then(|j| j["ok"].as_bool()) != Some(true) {
        return Err(summary.as_ref().and_then(|j|j["error"].as_str()).unwrap_or("Blender could not finish. Check the executable, model and template. Blender 4.2 or newer is required.").to_owned().into());
    }
    let data = if conversion {
        project::read(&output, LIMIT)?
    } else {
        vec![]
    };
    Ok((data, summary.ok_or("Missing conversion result.")?))
}

#[cfg(test)]
#[path = "blender_tests.rs"]
mod tests;
