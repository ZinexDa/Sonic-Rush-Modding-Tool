use super::*;
use std::{
    env,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

// Never write to a launcher profile or a source disc, even for the manual test.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Res<Self> {
        let root = env::temp_dir().join(format!(
            "rush-tool-test-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        fs::create_dir(&root)?;
        Ok(Self(root))
    }

    fn project(&self) -> Res<Project> {
        let root = self.0.join("Test project");
        let meta = Meta {
            id: "test-stage".into(),
            name: "Stage test".into(),
            version: "1.0".into(),
            ..Meta::default()
        };
        put(&root.join("mod.ini"), meta.ini()?.as_bytes())?;
        put(&root.join("disc/debug/start.txt"), b"0\n")?;
        put(&root.join("disc/debug/chara.txt"), b"1\n")?;
        put(&root.join("notes.txt"), b"Private project notes")?;
        Project::load(&root)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn metadata_round_trip_and_limits() -> Res<()> {
    let meta = Meta::parse(
        "\u{feff}[Mod]\r\n; comment\r\nFormat=1\r\nID=level-2\r\nName=Étape\r\nDescription=A=B\r\n",
    )?;
    let ini = meta.ini()?;
    assert!(ini.starts_with("[Mod]\nFormat=1\nId=level-2\nName=Étape\n"));
    assert_eq!(Meta::parse(&ini)?.description, "A=B");
    for extra in ["ID=second", "Other=value", "[Other]", "bad line"] {
        assert!(Meta::parse(&format!("{ini}{extra}\n")).is_err(), "{extra}");
    }
    for id in [
        "../bad",
        "Upper",
        ".hidden",
        "enabled.txt",
        "nul",
        "com1.dat",
    ] {
        assert!(Meta::parse(&format!("Id={id}\n")).is_err(), "{id}");
    }
    assert!(Meta::parse("Id=test\nFormat=2\n").is_err());
    let mut edited = meta;
    edited.name = "é".repeat(64);
    assert!(edited.ini().is_err());
    edited.name = "x\nAuthor=second".into();
    assert!(edited.ini().is_err());
    Ok(())
}

#[test]
fn resource_paths_and_selector_bytes() -> Res<()> {
    for path in [
        "player/son.dcm",
        "sprites/ring/atlas0.argb1555",
        "debug/start.txt",
    ] {
        check_path(path)?;
    }
    for path in [
        "../player/son.dcm",
        "player/../son.dcm",
        "/player/son.dcm",
        "player//son.dcm",
        "player/CON.bin",
        "player/x:stream.bin",
        "player\\son.dcm",
        "player/code.exe",
        "disc/player/son.dcm",
        "debug/other.txt",
        "data.pak",
    ] {
        assert!(check_path(path).is_err(), "{path}");
    }
    verify("debug/start.txt", b"25\r\n")?;
    verify("debug/chara.txt", b"1\n")?;
    for invalid in ["26\n", "-1\n", "1", "1\n2\n", " 1\n", "\n"] {
        assert!(verify("debug/start.txt", invalid.as_bytes()).is_err());
    }
    assert!(verify("debug/chara.txt", b"2\n").is_err());
    verify("player/physics.bin", &[0; 96])?;
    assert!(verify("player/physics.bin", &[0; 95]).is_err());
    assert!(verify("player/trig.bin", &[0; 96]).is_err());
    Ok(())
}

#[test]
fn spak_index_lookup_loose_precedence_and_truncation() -> Res<()> {
    let scratch = Scratch::new()?;
    let root = &scratch.0;
    let pak = root.join("data.pak");
    // One 64-byte directory record, two sorted 12-byte records and five data bytes.
    let mut data = b"SPAK\x01\0\0\0\x02\0\0\0\x01\0\0\0sprites/".to_vec();
    data.resize(80, 0);
    for word in [0x7b0ebf2cu32, 104, 2, 0x8f85d5fc, 106, 3] {
        data.extend(word.to_le_bytes());
    }
    data.extend(b"12abc");
    put(&pak, &data)?;
    assert_eq!(base(root, "sprites/fixture2.bin")?, b"12");
    assert_eq!(base(root, "sprites/fixture.bin")?, b"abc");
    assert!(base(root, "sprites/missing.bin").is_err());
    put(&root.join("sprites/fixture2.bin"), b"loose")?;
    assert_eq!(base(root, "sprites/fixture2.bin")?, b"loose");
    data.pop();
    put(&pak, &data)?;
    assert!(base(root, "sprites/fixture.bin").is_err());
    put(&pak, b"SPAK")?;
    assert!(base(root, "sprites/fixture.bin").is_err());
    Ok(())
}

#[test]
fn zip_contains_only_sorted_project_resources_and_metadata() -> Res<()> {
    let scratch = Scratch::new()?;
    let project = scratch.project()?;
    let out = scratch.0.join("mod.zip");
    project.zip(&out)?;
    let data = fs::read(out)?;
    let ini = project.meta.ini()?;
    let expected: [(&str, &[u8]); 3] = [
        ("mod.ini", ini.as_bytes()),
        ("disc/debug/chara.txt", b"1\n"),
        ("disc/debug/start.txt", b"0\n"),
    ];
    let word = |i: usize| u16::from_le_bytes(data[i..i + 2].try_into().unwrap()) as usize;
    let dword = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) as usize;
    let end = data.len() - 22;
    assert_eq!(&data[end..end + 4], b"PK\x05\x06");
    assert_eq!(word(end + 10), expected.len());
    let mut central = dword(end + 16);
    let mut local = 0;
    for (name, bytes) in expected {
        assert_eq!(&data[central..central + 4], b"PK\x01\x02");
        assert_eq!(dword(central + 42), local);
        assert_eq!(&data[local..local + 4], b"PK\x03\x04");
        assert_eq!(word(local + 8), 0, "ZIP method must be stored");
        assert_eq!(dword(local + 14), crc32fast::hash(bytes) as usize);
        assert_eq!(dword(local + 18), bytes.len());
        assert_eq!(word(local + 26), name.len());
        assert_eq!(
            &data[central + 46..central + 46 + name.len()],
            name.as_bytes()
        );
        assert_eq!(&data[local + 30..local + 30 + name.len()], name.as_bytes());
        let start = local + 30 + name.len() + word(local + 28);
        assert_eq!(&data[start..start + bytes.len()], bytes);
        local = start + bytes.len();
        central += 46 + word(central + 28) + word(central + 30) + word(central + 32);
    }
    assert_eq!(local, dword(end + 16));
    assert_eq!(central, end);
    Ok(())
}

#[test]
fn changed_resource_cannot_replace_existing_zip() -> Res<()> {
    let scratch = Scratch::new()?;
    let project = scratch.project()?;
    let out = scratch.0.join("mod.zip");
    project.zip(&out)?;
    let before = fs::read(&out)?;
    put(&project.root.join("disc/debug/start.txt"), b"12\n")?;
    assert!(project.zip(&out).is_err());
    assert_eq!(fs::read(&out)?, before);
    assert_eq!(
        fs::read_dir(&scratch.0)?.count(),
        2,
        "temporary file leaked"
    );
    Ok(())
}

#[test]
#[ignore = "Set RUSH_TEST_DISC and RUSH_TEST_MOD_CLI to local paths"]
fn real_disc_zip_install() -> Res<()> {
    let disc = PathBuf::from(env::var_os("RUSH_TEST_DISC").ok_or("Set RUSH_TEST_DISC")?);
    let cli =
        std::path::absolute(env::var_os("RUSH_TEST_MOD_CLI").ok_or("Set RUSH_TEST_MOD_CLI")?)?;
    // Check both loose files and the packed index. Only our selector fixtures
    // go into the ZIP, never the user's disc data.
    verify("player/physics.bin", &base(&disc, "player/physics.bin")?)?;
    assert!(base(&disc, "objects/objdata.bin")?.starts_with(b"ROBJ"));
    let scratch = Scratch::new()?;
    let project = scratch.project()?;
    project.zip(&scratch.0.join("Test stage.zip"))?;
    let run = |args: &[&str]| -> Res<String> {
        let output = Command::new(&cli)
            .current_dir(&scratch.0)
            .args(["--mods", "isolated-mods"])
            .args(args)
            .output()?;
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(String::from_utf8(output.stdout)?)
    };
    run(&["install", "Test stage.zip"])?;
    let list: Vec<serde_json::Value> = serde_json::from_str(&run(&["list-json"])?)?;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["id"], project.meta.id);
    assert_eq!(list[0]["files"], 2);
    assert_eq!(list[0]["managed"], true);
    assert_eq!(list[0]["enabled"], false);
    assert_eq!(list[0]["error"], "");
    run(&["enable", &project.meta.id])?;
    for asset in &project.files {
        let path = run(&["resolve", &format!("/cd/{}", asset.path)])?;
        let installed = scratch.0.join(path.trim());
        assert_eq!(
            fs::read(installed)?,
            fs::read(project.root.join("disc").join(&asset.path))?
        );
    }
    run(&["remove", &project.meta.id])?;
    assert_eq!(run(&["list-json"])?.trim(), "[]");
    Ok(())
}
