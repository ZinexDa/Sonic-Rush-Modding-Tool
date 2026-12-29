use super::*;
use std::env;
use std::time::{SystemTime, UNIX_EPOCH};

const TEST_NAME: &str = "blender::tests::install_and_convert";
const ISOLATED: &str = "RUSH_BLENDER_TEST_PROFILE";

fn fixture(key: &str) -> Res<PathBuf> {
    let file = PathBuf::from(
        env::var_os(key).ok_or_else(|| format!("Set {key} to an absolute file path."))?,
    );
    if !file.is_absolute() || !file.is_file() {
        return Err(format!("Expected a regular file with an absolute path for {key}.").into());
    }
    Ok(file)
}

fn assert_same_rig(template: &[u8], model: &[u8]) {
    fn word(data: &[u8], at: usize) -> usize {
        u16::from_le_bytes(data[at..at + 2].try_into().unwrap()) as usize
    }
    fn offset(data: &[u8], at: usize) -> usize {
        u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize
    }
    assert_eq!(&model[..4], b"DCM1");
    assert_eq!(word(model, 4), 2);
    assert_eq!(offset(model, 8), model.len());
    let joints = word(template, 32);
    assert_eq!(word(model, 32), joints);
    for (at, bytes) in [(52, 64 * joints), (56, 2 * joints)] {
        let a = offset(template, at);
        let b = offset(model, at);
        assert_eq!(&template[a..a + bytes], &model[b..b + bytes]);
    }
    let palettes = word(model, 34);
    let vertices = offset(model, 48);
    assert!((1..=256).contains(&palettes));
    assert!((3..=65535).contains(&vertices));
    assert_eq!(vertices, 3 * offset(model, 44));
    let start = offset(model, 88);
    for vertex in model[start..start + vertices * 32].chunks_exact(32) {
        assert!(usize::from(vertex[26]) < palettes);
    }
}

fn check_child(root: &Path) -> Res<()> {
    // No installer call before the real Blender process has confirmed both
    // of its user paths point to this test's newly created scratch directory.
    assert_eq!(root.parent(), Some(env::temp_dir().as_path()));
    assert!(root
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("rush-blender-test-"));
    let exe = if env::var_os("RUSH_BLENDER_EXE").is_some() {
        fixture("RUSH_BLENDER_EXE")?
    } else {
        detect().ok_or("Set RUSH_BLENDER_EXE to the Blender executable.")?
    };
    let source = fixture("RUSH_BLENDER_SOURCE")?;
    let template = fs::read(fixture("RUSH_BLENDER_TEMPLATE")?)?;
    let map = env::var_os("RUSH_BLENDER_MAP")
        .map(|_| fixture("RUSH_BLENDER_MAP"))
        .transpose()?;
    let preflight = Command::new(&exe)
        .args([
            "--background",
            "--factory-startup",
            "--disable-autoexec",
            "--python-exit-code",
            "1",
            "--python-expr",
        ])
        .arg(
            r#"import bpy, os
from pathlib import Path
root = Path(os.environ["RUSH_BLENDER_TEST_PROFILE"])
for kind in ("SCRIPTS", "CONFIG"):
    folder = Path(bpy.utils.user_resource(kind, create=True))
    if not folder.samefile(root / kind.lower()):
        raise RuntimeError("Blender did not select the isolated test profile.")
print("RUSH_PROFILE_CONFIRMED")
"#,
        )
        .output()?;
    assert!(
        preflight.status.success()
            && String::from_utf8_lossy(&preflight.stdout)
                .lines()
                .any(|s| s == "RUSH_PROFILE_CONFIRMED"),
        "Isolated Blender profile was not confirmed: {preflight:?}"
    );

    let addon = root.join("scripts/addons/sonic_rush.py");
    fs::create_dir_all(addon.parent().unwrap())?;
    fs::write(&addon, b"# unrelated add-on")?;
    assert!(run(&exe, None).is_err());
    assert_eq!(fs::read(&addon)?, b"# unrelated add-on");
    fs::remove_file(&addon)?;
    assert!(run(&exe, None)?.is_empty());
    assert!(fs::read(&addon)? == include_bytes!("../../blender/sonic_rush.py").as_slice());
    let model = run(
        &exe,
        Some(Conversion {
            source: &source,
            template: &template,
            map: map.as_deref(),
            fit: "auto",
            size: 256,
        }),
    )?;
    assert_same_rig(&template, &model);
    println!(
        "Verified isolated add-on install, collision handling and conversion ({} bytes).",
        model.len()
    );
    Ok(())
}

#[test]
#[ignore = "Requires Blender, RUSH_BLENDER_SOURCE and RUSH_BLENDER_TEMPLATE. RUSH_BLENDER_MAP and RUSH_BLENDER_EXE are optional."]
fn install_and_convert() -> Res<()> {
    if let Some(root) = env::var_os(ISOLATED) {
        return check_child(&PathBuf::from(root));
    }

    // Process-local environment keeps all other Rust tests and the user's
    // regular Blender profile independent of this test's user directories.
    let root = env::temp_dir().join(format!(
        "rush-blender-test-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    fs::create_dir(&root)?;
    let status = (|| -> Res<_> {
        fs::create_dir(root.join("scripts"))?;
        fs::create_dir(root.join("config"))?;
        Ok(Command::new(env::current_exe()?)
            .args([
                TEST_NAME,
                "--exact",
                "--ignored",
                "--test-threads=1",
                "--nocapture",
            ])
            .env(ISOLATED, &root)
            .env("BLENDER_USER_RESOURCES", &root)
            .env("BLENDER_USER_SCRIPTS", root.join("scripts"))
            .env("BLENDER_USER_CONFIG", root.join("config"))
            .status()?)
    })();
    fs::remove_dir_all(&root)?;
    assert!(status?.success(), "Blender integration test failed.");
    Ok(())
}
