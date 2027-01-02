use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
pub type Res<T> = Result<T, Box<dyn std::error::Error>>;
pub const LIMIT: u64 = 128 << 20;
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(default)]
pub struct Gameplay {
    pub super_enabled: bool,
    pub super_require_clear: bool,
    pub super_ring_cost: u16,
    pub super_ring_drain: u16,
    pub super_speed_mult: u16,
    pub super_jump_mult: u16,
    pub super_allow_bosses: bool,
    pub super_invincible: bool,
    pub super_trigger: String,
    pub air_boost: bool,
    pub homing_rush: bool,
    pub stomp: bool,
    pub special_stage_retry: bool,
    pub phys_top_mult: u16,
    pub phys_accel_mult: u16,
    pub phys_jump_mult: u16,
}

impl Default for Gameplay {
    fn default() -> Self {
        Self {
            super_enabled: false,
            super_require_clear: true,
            super_ring_cost: 50,
            super_ring_drain: 60,
            super_speed_mult: 135,
            super_jump_mult: 115,
            super_allow_bosses: true,
            super_invincible: true,
            super_trigger: "any".into(),
            air_boost: false,
            homing_rush: false,
            stomp: false,
            special_stage_retry: false,
            phys_top_mult: 100,
            phys_accel_mult: 100,
            phys_jump_mult: 100,
        }
    }
}

fn check_range(name: &str, value: u16, min: u16, max: u16) -> Res<()> {
    if !(min..=max).contains(&value) {
        return Err(format!("{name} must be between {min} and {max}.").into());
    }
    Ok(())
}

fn parse_bool(key: &str, value: &str) -> Res<bool> {
    match value.to_ascii_lowercase().as_str() {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => Err(format!("Invalid boolean for {key}: {value}").into()),
    }
}

fn parse_int(key: &str, value: &str, min: u16, max: u16) -> Res<u16> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("Invalid integer for {key}: {value}").into());
    }
    let n = value
        .parse::<u16>()
        .map_err(|_| format!("Invalid integer for {key}: {value}"))?;
    check_range(key, n, min, max)?;
    Ok(n)
}

impl Gameplay {
    pub fn is_active(&self) -> bool {
        self.super_enabled
            || self.air_boost
            || self.homing_rush
            || self.stomp
            || self.special_stage_retry
            || self.phys_top_mult != 100
            || self.phys_accel_mult != 100
            || self.phys_jump_mult != 100
    }

    pub fn validate(&self) -> Res<()> {
        check_range("RingCost", self.super_ring_cost, 1, 999)?;
        check_range("RingDrainFrames", self.super_ring_drain, 15, 600)?;
        check_range("SuperForm SpeedMult", self.super_speed_mult, 100, 200)?;
        check_range("SuperForm JumpMult", self.super_jump_mult, 100, 160)?;
        if !matches!(
            self.super_trigger.to_ascii_lowercase().as_str(),
            "any" | "select" | "lr"
        ) {
            return Err("SuperForm Trigger must be any, select, or lr.".into());
        }
        check_range("TopSpeedMult", self.phys_top_mult, 50, 200)?;
        check_range("AccelMult", self.phys_accel_mult, 50, 200)?;
        check_range("Physics JumpMult", self.phys_jump_mult, 50, 200)?;
        Ok(())
    }
}

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
pub struct Meta {
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub description: String,
    #[serde(default)]
    pub gameplay: Gameplay,
}
#[derive(Serialize)]
pub struct Asset {
    pub path: String,
    pub size: u64,
}
#[derive(Serialize)]
pub struct Project {
    pub root: PathBuf,
    pub meta: Meta,
    pub files: Vec<Asset>,
}

fn safe_segment(s: &str) -> bool {
    let base = s.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let device = matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        base.strip_prefix(prefix)
            .is_some_and(|t| t.chars().count() == 1 && "0123456789¹²³".contains(t))
    });
    !s.is_empty()
        && s.len() <= 255
        && !s.ends_with(['.', ' '])
        && !device
        && !s
            .chars()
            .any(|c| c.is_control() || "<>:\"\\|?*/".contains(c))
}

pub fn check_path(path: &str) -> Res<()> {
    if path.len() + 5 >= 512 || path.split('/').count() > 31 || !path.split('/').all(safe_segment) {
        return Err(format!("Unsafe disc path: {path}").into());
    }
    let key = path.to_ascii_lowercase();
    if matches!(key.as_str(), "debug/start.txt" | "debug/chara.txt") {
        return Ok(());
    }
    let group = key
        .split_once('/')
        .ok_or("Use a path such as player/son.dcm.")?
        .0;
    let ext = key
        .rsplit_once('.')
        .ok_or("The resource needs an extension.")?
        .1;
    if !"boss cutscene demo menus models music objects player sound special sprites stages ui vs zonefx".split_whitespace().any(|s|s==group)
    || !"ama argb1555 bac bbg bin bpd bpl btk csi csp csr dca dcc dcm dcp dct dcv df hbx lyr mnbg nsbma nsbmd nsbta nsbtp pt4 rte sld srb ssd sst txt wav".split_whitespace().any(|s|s==ext) {
        return Err(format!("Unsupported resource in format 1: {path}").into())
    }
    Ok(())
}

pub fn plain(path: &Path) -> Res<()> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if m.file_attributes() & 0x400 != 0 {
                    return Err("Links and junctions are not allowed.".into());
                }
            }
            if !(m.is_file() || m.is_dir()) {
                return Err("Expected a regular file or directory.".into());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
pub fn asset(root: &Path, path: &str) -> Res<PathBuf> {
    check_path(path)?;
    let mut out = root.to_owned();
    plain(&out)?;
    for part in path.split('/') {
        out.push(part);
        plain(&out)?;
    }
    Ok(out)
}
pub fn read(path: &Path, max: u64) -> Res<Vec<u8>> {
    plain(path)?;
    let mut data = Vec::new();
    let file = File::open(path)?;
    if file.metadata()?.len() > max {
        return Err("File exceeds size limit.".into());
    }
    file.take(max + 1).read_to_end(&mut data)?;
    if data.len() as u64 > max {
        return Err("File exceeds size limit.".into());
    }
    Ok(data)
}

pub fn atomic(path: &Path, write: impl FnOnce(&mut File) -> Res<()>) -> Res<()> {
    plain(path)?;
    let parent = path.parent().ok_or("Choose a local destination.")?;
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(
        ".rush-{}-{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    let mut file = File::create_new(&tmp)?;
    let result = (|| {
        write(&mut file)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
pub fn put(path: &Path, data: &[u8]) -> Res<()> {
    atomic(path, |f| Ok(f.write_all(data)?))
}

impl Meta {
    pub fn ini(&self) -> Res<String> {
        let id = &self.id;
        if !safe_segment(id)
            || id == "enabled.txt"
            || id.len() > 63
            || !id.bytes().enumerate().all(|(i, b)| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || i > 0 && b"._-".contains(&b)
            })
        {
            return Err("Choose a safe ID with 1–63 lowercase letters, digits, dots, dashes or underscores. Start with a letter or digit.".into());
        }
        self.gameplay.validate()?;
        let g = &self.gameplay;
        let format = if g.is_active() { 2 } else { 1 };
        let mut result = format!("[Mod]\nFormat={format}\nId={id}\n");
        for (k, v, limit) in [
            ("Name", &self.name, 127),
            ("Author", &self.author, 127),
            ("Version", &self.version, 63),
            ("Description", &self.description, 511),
        ] {
            if v.len() > limit || v.chars().any(char::is_control) {
                return Err(format!("{k} must be one line of at most {limit} UTF-8 bytes.").into());
            }
            result.push_str(&format!("{k}={}\n", v.trim()))
        }
        if g.super_enabled {
            result.push_str(&format!(
                "\n[SuperForm]\nEnabled=true\nRequireClear={}\nRingCost={}\nRingDrainFrames={}\nSpeedMult={}\nJumpMult={}\nAllowBosses={}\nInvincible={}\nTrigger={}\n",
                g.super_require_clear,
                g.super_ring_cost,
                g.super_ring_drain,
                g.super_speed_mult,
                g.super_jump_mult,
                g.super_allow_bosses,
                g.super_invincible,
                g.super_trigger.to_ascii_lowercase(),
            ));
        }
        if g.air_boost || g.homing_rush || g.stomp {
            result.push_str(&format!(
                "\n[Moveset]\nAirBoost={}\nHomingRush={}\nStomp={}\n",
                g.air_boost, g.homing_rush, g.stomp,
            ));
        }
        if g.special_stage_retry {
            result.push_str(&format!(
                "\n[QoL]\nSpecialStageRetry={}\n",
                g.special_stage_retry,
            ));
        }
        if g.phys_top_mult != 100 || g.phys_accel_mult != 100 || g.phys_jump_mult != 100 {
            result.push_str(&format!(
                "\n[Physics]\nTopSpeedMult={}\nAccelMult={}\nJumpMult={}\n",
                g.phys_top_mult, g.phys_accel_mult, g.phys_jump_mult,
            ));
        }
        Ok(result)
    }
    fn parse(text: &str) -> Res<Self> {
        let mut m = HashMap::new();
        let mut seen = HashSet::new();
        let mut section = "mod".to_owned();
        let mut has_gameplay_section = false;
        let mut gameplay = Gameplay::default();
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if line.is_empty() || line.starts_with([';', '#']) {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                let sec = line[1..line.len() - 1].trim().to_ascii_lowercase();
                if !matches!(
                    sec.as_str(),
                    "mod" | "superform" | "moveset" | "qol" | "physics"
                ) {
                    return Err(format!("Unknown section: {line}").into());
                }
                if sec != "mod" {
                    has_gameplay_section = true;
                }
                section = sec;
                continue;
            }
            let (key, v) = line.split_once('=').ok_or("Invalid mod.ini line.")?;
            let k = key.trim().to_ascii_lowercase();
            let val = v.trim();
            if !seen.insert((section.clone(), k.clone())) {
                return Err(format!("Unexpected or repeated field: {key}").into());
            }
            match section.as_str() {
                "mod" => {
                    if !matches!(
                        k.as_str(),
                        "format" | "id" | "name" | "version" | "description" | "author"
                    ) {
                        return Err(format!("Unexpected or repeated field: {key}").into());
                    }
                    m.insert(k, val.to_owned());
                }
                "superform" => match k.as_str() {
                    "enabled" => gameplay.super_enabled = parse_bool(key.trim(), val)?,
                    "requireclear" => gameplay.super_require_clear = parse_bool(key.trim(), val)?,
                    "ringcost" => gameplay.super_ring_cost = parse_int(key.trim(), val, 1, 999)?,
                    "ringdrainframes" => {
                        gameplay.super_ring_drain = parse_int(key.trim(), val, 15, 600)?
                    }
                    "speedmult" => {
                        gameplay.super_speed_mult = parse_int(key.trim(), val, 100, 200)?
                    }
                    "jumpmult" => gameplay.super_jump_mult = parse_int(key.trim(), val, 100, 160)?,
                    "allowbosses" => gameplay.super_allow_bosses = parse_bool(key.trim(), val)?,
                    "invincible" => gameplay.super_invincible = parse_bool(key.trim(), val)?,
                    "trigger" => {
                        let t = val.to_ascii_lowercase();
                        if !matches!(t.as_str(), "any" | "select" | "lr") {
                            return Err(format!("Invalid SuperForm Trigger: {val}").into());
                        }
                        gameplay.super_trigger = t;
                    }
                    _ => return Err(format!("Unexpected field in [SuperForm]: {key}").into()),
                },
                "moveset" => match k.as_str() {
                    "airboost" => gameplay.air_boost = parse_bool(key.trim(), val)?,
                    "homingrush" => gameplay.homing_rush = parse_bool(key.trim(), val)?,
                    "stomp" => gameplay.stomp = parse_bool(key.trim(), val)?,
                    _ => return Err(format!("Unexpected field in [Moveset]: {key}").into()),
                },
                "qol" => match k.as_str() {
                    "specialstageretry" => {
                        gameplay.special_stage_retry = parse_bool(key.trim(), val)?
                    }
                    _ => return Err(format!("Unexpected field in [QoL]: {key}").into()),
                },
                "physics" => match k.as_str() {
                    "topspeedmult" => gameplay.phys_top_mult = parse_int(key.trim(), val, 50, 200)?,
                    "accelmult" => gameplay.phys_accel_mult = parse_int(key.trim(), val, 50, 200)?,
                    "jumpmult" => gameplay.phys_jump_mult = parse_int(key.trim(), val, 50, 200)?,
                    _ => return Err(format!("Unexpected field in [Physics]: {key}").into()),
                },
                _ => unreachable!(),
            }
        }
        let format = match m.get("format").map(String::as_str).unwrap_or("") {
            "" | "1" => 1,
            "2" => 2,
            _ => return Err("Unsupported mod format.".into()),
        };
        if format == 1 && has_gameplay_section {
            return Err("Gameplay sections require Format=2.".into());
        }
        let mut get = |k: &str| m.remove(k).unwrap_or_default();
        let meta = Self {
            id: get("id"),
            name: get("name"),
            author: get("author"),
            version: get("version"),
            description: get("description"),
            gameplay,
        };
        meta.ini()?;
        Ok(meta)
    }
}
fn walk(root: &Path, dir: &Path, files: &mut Vec<Asset>, count: &mut usize) -> Res<()> {
    plain(dir)?;
    for entry in fs::read_dir(dir)? {
        *count += 1;
        if *count > 8190 {
            return Err("Project has too many files or folders.".into());
        }
        let path = entry?.path();
        plain(&path)?;
        let rel = path.strip_prefix(root)?;
        if rel.components().count() > 31 {
            return Err("Directory nesting exceeds package limit.".into());
        }
        if path.is_dir() {
            walk(root, &path, files, count)?;
            continue;
        }
        let path_str = rel
            .to_str()
            .ok_or("Use UTF-8 filenames.")?
            .replace(std::path::MAIN_SEPARATOR, "/");
        check_path(&path_str)?;
        files.push(Asset {
            path: path_str,
            size: fs::metadata(path)?.len(),
        });
    }
    Ok(())
}
pub fn verify(key: &str, data: &[u8]) -> Res<()> {
    if data.len() as u64 > LIMIT {
        return Err("Individual assets must be at most 128 MiB.".into());
    }
    let k = key.to_ascii_lowercase();
    if k == "player/trig.bin" && data.len() != 16642
        || k == "player/physics.bin" && data.len() != 96
    {
        return Err(format!("Incorrect size for {key}.").into());
    }
    if k == "debug/start.txt" || k == "debug/chara.txt" {
        let v = std::str::from_utf8(data)?
            .strip_suffix('\n')
            .ok_or("Selectors must end with a newline.")?;
        let v = v.strip_suffix('\r').unwrap_or(v);
        if v.len() > 2
            || !v.bytes().all(|b| b.is_ascii_digit())
            || v.parse::<u8>()? > if k == "debug/start.txt" { 25 } else { 1 }
        {
            return Err("Invalid debug selector.".into());
        }
    }
    Ok(())
}
impl Project {
    pub fn load(root: &Path) -> Res<Self> {
        plain(root)?;
        let meta = Meta::parse(std::str::from_utf8(&read(&root.join("mod.ini"), 8192)?)?)?;
        let disc = root.join("disc");
        plain(&disc)?;
        let mut files = vec![];
        if disc.is_dir() {
            walk(&disc, &disc, &mut files, &mut 0)?;
            files.sort_by(|a, b| a.path.cmp(&b.path));
        } else if disc.exists() {
            return Err("disc must be a directory.".into());
        } else if !meta.gameplay.is_active() {
            return Err("Add a disc/ folder or enable at least one gameplay option.".into());
        }
        Ok(Self {
            root: root.to_owned(),
            meta,
            files,
        })
    }
    pub fn validate(&self) -> Res<u64> {
        if self.files.is_empty() && !self.meta.gameplay.is_active() {
            return Err("Add at least one resource to disc/ or enable a gameplay option.".into());
        }
        let mut keys = HashSet::new();
        let mut size = self.meta.ini()?.len() as u64;
        for a in &self.files {
            if !keys.insert(a.path.to_ascii_lowercase()) {
                return Err(format!("Duplicate resource: {}", a.path).into());
            }
            if a.size > LIMIT {
                return Err(format!("{} exceeds 128 MiB.", a.path).into());
            }
            size += a.size;
            if size > 512 << 20 {
                return Err("Packages must be at most 512 MiB.".into());
            }
            let lower = a.path.to_ascii_lowercase();
            if lower.starts_with("debug/")
                || matches!(lower.as_str(), "player/trig.bin" | "player/physics.bin")
            {
                verify(
                    &lower,
                    &read(&asset(&self.root.join("disc"), &a.path)?, 16642)?,
                )?;
            }
        }
        Ok(size)
    }
    pub fn zip(&self, out: &Path) -> Res<()> {
        self.validate()?;
        atomic(out, |f| {
            let mut central = Vec::new();
            let mut add = |name: &str, data: &[u8]| -> Res<()> {
                let mut header = Vec::new();
                for word in [20u16, 0x800, 0, 0, 33] {
                    header.extend(word.to_le_bytes())
                }
                for n in [crc32fast::hash(data), data.len() as u32, data.len() as u32] {
                    header.extend(n.to_le_bytes())
                }
                header.extend((name.len() as u16).to_le_bytes());
                header.extend([0, 0]);
                central.extend(b"PK\x01\x02\x14\x00");
                central.extend(&header);
                central.extend([0; 10]);
                central.extend((f.stream_position()? as u32).to_le_bytes());
                central.extend(name.as_bytes());
                f.write_all(b"PK\x03\x04")?;
                f.write_all(&header)?;
                f.write_all(name.as_bytes())?;
                f.write_all(data)?;
                Ok(())
            };
            add("mod.ini", self.meta.ini()?.as_bytes())?;
            for a in &self.files {
                let data = read(&asset(&self.root.join("disc"), &a.path)?, LIMIT)?;
                if data.len() as u64 != a.size {
                    return Err("A file changed. Retry the export.".into());
                }
                verify(&a.path, &data)?;
                add(&format!("disc/{}", a.path), &data)?;
            }
            let offset = f.stream_position()? as u32;
            f.write_all(&central)?;
            f.write_all(b"PK\x05\x06\0\0\0\0")?;
            let count = (self.files.len() + 1) as u16;
            for _ in 0..2 {
                f.write_all(&count.to_le_bytes())?
            }
            f.write_all(&(central.len() as u32).to_le_bytes())?;
            f.write_all(&offset.to_le_bytes())?;
            f.write_all(&[0, 0])?;
            Ok(())
        })
    }
}

// SPAK v1 stores FNV-1a keys for case-sensitive disc paths. Never unpack
// the user's base game into the project or include it in the output ZIP.
pub fn base(root: &Path, key: &str) -> Res<Vec<u8>> {
    let path = asset(root, key)?;
    if path.is_file() {
        return read(&path, LIMIT);
    }
    let pak = root.join("data.pak");
    plain(&pak)?;
    let mut f = File::open(pak).map_err(|_| format!("Missing {key} and data.pak."))?;
    let mut h = [0; 16];
    f.read_exact(&mut h)?;
    let word = |b: &[u8]| u32::from_le_bytes(b[..4].try_into().unwrap());
    let (mut lo, mut hi, dirs) = (0u32, word(&h[8..]), word(&h[12..]));
    if &h[..4] != b"SPAK" || word(&h[4..]) != 1 || dirs > 64 || hi > 1_000_000 {
        return Err("Invalid SPAK index.".into());
    }
    let hash = key.bytes().fold(0x811c9dc5u32, |h, b| {
        (h ^ b as u32).wrapping_mul(0x01000193)
    });
    while lo < hi {
        let mid = (lo + hi) / 2;
        f.seek(SeekFrom::Start(16 + dirs as u64 * 64 + mid as u64 * 12))?;
        let mut b = [0; 12];
        f.read_exact(&mut b)?;
        let k = word(&b);
        if k == hash {
            let (off, n) = (word(&b[4..]) as u64, word(&b[8..]) as u64);
            if n > LIMIT || off + n > f.metadata()?.len() {
                return Err("Invalid SPAK entry.".into());
            }
            f.seek(SeekFrom::Start(off))?;
            let mut data = vec![0; n as usize];
            f.read_exact(&mut data)?;
            return Ok(data);
        }
        if k < hash {
            lo = mid + 1
        } else {
            hi = mid
        }
    }
    Err(format!("{key} is not present in this disc.").into())
}

#[cfg(test)]
#[path = "project_tests.rs"]
mod tests;
