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
    assert!(Meta::parse("Id=test\nFormat=3\n").is_err());
    assert!(Meta::parse("Id=test\nFormat=99\n").is_err());
    let mut edited = meta;
    edited.name = "é".repeat(64);
    assert!(edited.ini().is_err());
    edited.name = "x\nAuthor=second".into();
    assert!(edited.ini().is_err());
    Ok(())
}

#[test]
fn format2_gameplay_round_trip() -> Res<()> {
    let input = "\
[mod]
format=2
id=super-pack
name=Super Pack
version=2.0.0

[superform]
enabled=1
requireclear=0
ringcost=75
ringdrainframes=90
speedmult=150
jumpmult=130
allowbosses=FALSE
invincible=TRUE
trigger=LR

[Moveset]
AirBoost=true
HomingRush=0
Stomp=1

[qol]
SpecialStageRetry=TRUE

[physics]
TopSpeedMult=120
AccelMult=85
JumpMult=110
";
    let meta = Meta::parse(input)?;
    assert!(meta.gameplay.is_active());
    assert!(meta.gameplay.super_enabled);
    assert!(!meta.gameplay.super_require_clear);
    assert_eq!(meta.gameplay.super_ring_cost, 75);
    assert_eq!(meta.gameplay.super_ring_drain, 90);
    assert_eq!(meta.gameplay.super_speed_mult, 150);
    assert_eq!(meta.gameplay.super_jump_mult, 130);
    assert!(!meta.gameplay.super_allow_bosses);
    assert!(meta.gameplay.super_invincible);
    assert_eq!(meta.gameplay.super_trigger, "lr");
    assert!(meta.gameplay.air_boost);
    assert!(!meta.gameplay.homing_rush);
    assert!(meta.gameplay.stomp);
    assert!(meta.gameplay.special_stage_retry);
    assert_eq!(meta.gameplay.phys_top_mult, 120);
    assert_eq!(meta.gameplay.phys_accel_mult, 85);
    assert_eq!(meta.gameplay.phys_jump_mult, 110);

    let ini = meta.ini()?;
    assert!(ini.starts_with("[Mod]\nFormat=2\nId=super-pack\n"));
    assert!(ini.contains("Enabled=true\n"));
    assert!(ini.contains("RequireClear=false\n"));
    assert!(ini.contains("Trigger=lr\n"));
    assert!(ini.contains("HomingRush=false\n"));
    let reparsed = Meta::parse(&ini)?;
    assert_eq!(reparsed.gameplay, meta.gameplay);

    // Turning off all gameplay rules downgrades serialization back to Format 1.
    let mut cleared = meta;
    cleared.gameplay = Gameplay::default();
    let plain_ini = cleared.ini()?;
    assert!(plain_ini.starts_with("[Mod]\nFormat=1\n"));
    assert!(!plain_ini.contains("[SuperForm]"));
    Ok(())
}

#[test]
fn format2_validation_and_rejections() -> Res<()> {
    // Format 1 (explicit or omitted) rejects gameplay sections.
    for header in ["[Mod]\nFormat=1\nId=bad\n", "[Mod]\nId=bad\n"] {
        assert!(Meta::parse(&format!("{header}[Moveset]\nStomp=true\n")).is_err());
        assert!(Meta::parse(&format!("{header}[SuperForm]\nEnabled=true\n")).is_err());
        assert!(Meta::parse(&format!("{header}[QoL]\nSpecialStageRetry=true\n")).is_err());
        assert!(Meta::parse(&format!("{header}[Physics]\nTopSpeedMult=120\n")).is_err());
    }

    let base = "[Mod]\nFormat=2\nId=test\n";
    for bad in [
        "[Unknown]\nFoo=1\n",
        "[SuperForm]\nNope=true\n",
        "[Moveset]\nStomp=true\nStomp=false\n",
        "[Moveset]\nStomp=yes\n",
        "[SuperForm]\nEnabled=2\n",
        "[SuperForm]\nTrigger=both\n",
        "[SuperForm]\nRingCost=0\n",
        "[SuperForm]\nRingCost=1000\n",
        "[SuperForm]\nRingCost=+50\n",
        "[SuperForm]\nRingDrainFrames=14\n",
        "[SuperForm]\nRingDrainFrames=601\n",
        "[SuperForm]\nSpeedMult=99\n",
        "[SuperForm]\nSpeedMult=201\n",
        "[SuperForm]\nJumpMult=99\n",
        "[SuperForm]\nJumpMult=161\n",
        "[Physics]\nTopSpeedMult=49\n",
        "[Physics]\nAccelMult=201\n",
        "[Physics]\nJumpMult=49\n",
    ] {
        assert!(Meta::parse(&format!("{base}{bad}")).is_err(), "{bad}");
    }

    // Empty Format 2 mods without disc files or active gameplay rules are rejected.
    let scratch = Scratch::new()?;
    let missing_disc = scratch.0.join("empty-no-disc");
    put(
        &missing_disc.join("mod.ini"),
        b"[Mod]\nFormat=2\nId=empty\nName=Empty\nVersion=1.0\n",
    )?;
    assert!(Project::load(&missing_disc).is_err());

    let inactive_super = scratch.0.join("inactive-super");
    put(
        &inactive_super.join("mod.ini"),
        b"[Mod]\nFormat=2\nId=empty\nName=Empty\nVersion=1.0\n[SuperForm]\nEnabled=false\n",
    )?;
    assert!(Project::load(&inactive_super).is_err());

    let empty_disc = scratch.0.join("empty-disc");
    put(
        &empty_disc.join("mod.ini"),
        b"[Mod]\nFormat=2\nId=empty\nName=Empty\nVersion=1.0\n",
    )?;
    fs::create_dir(empty_disc.join("disc"))?;
    let loaded = Project::load(&empty_disc)?;
    assert!(loaded.validate().is_err());
    Ok(())
}

#[test]
fn format2_gameplay_only_zip() -> Res<()> {
    let scratch = Scratch::new()?;
    let root = scratch.0.join("gameplay-only");
    let meta = Meta {
        id: "stomp-only".into(),
        name: "Stomp Only".into(),
        version: "1.0.0".into(),
        gameplay: Gameplay {
            stomp: true,
            ..Gameplay::default()
        },
        ..Meta::default()
    };
    let ini = meta.ini()?;
    assert!(ini.contains("Format=2\n"));
    put(&root.join("mod.ini"), ini.as_bytes())?;
    assert!(!root.join("disc").exists());

    let project = Project::load(&root)?;
    assert!(project.files.is_empty());
    project.validate()?;

    let out = scratch.0.join("stomp-only.zip");
    project.zip(&out)?;
    let data = fs::read(out)?;
    let word = |i: usize| u16::from_le_bytes(data[i..i + 2].try_into().unwrap()) as usize;
    let dword = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) as usize;
    let end = data.len() - 22;
    assert_eq!(&data[end..end + 4], b"PK\x05\x06");
    assert_eq!(word(end + 10), 1);
    let central = dword(end + 16);
    assert_eq!(&data[central..central + 4], b"PK\x01\x02");
    assert_eq!(dword(central + 42), 0);
    assert_eq!(&data[0..4], b"PK\x03\x04");
    assert_eq!(dword(14), crc32fast::hash(ini.as_bytes()) as usize);
    assert_eq!(dword(18), ini.len());
    assert_eq!(word(26), "mod.ini".len());
    assert_eq!(&data[30..30 + "mod.ini".len()], b"mod.ini");
    let start = 30 + "mod.ini".len() + word(28);
    assert_eq!(&data[start..start + ini.len()], ini.as_bytes());
    assert_eq!(start + ini.len(), central);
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
