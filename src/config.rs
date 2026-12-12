use anyhow::{Context, Result, bail, ensure};
use std::{
    env,
    ffi::{CStr, CString, c_char},
    path::{Path, PathBuf},
};

#[repr(C)]
struct Raw {
    border: i64,
    background: i64,
    width: i64,
    size: i64,
    weight: i64,
    threshold: i64,
    title: i64,
    instructions: i64,
    dimensions: i64,
    family: [c_char; 256],
}
unsafe extern "C" {
    fn picker_config(
        path: *const c_char,
        out: *mut Raw,
        error: *mut c_char,
        capacity: usize,
    ) -> i32;
}

#[derive(Debug, PartialEq)]
pub struct Config {
    pub border: [f64; 4],
    pub background: [f64; 4],
    pub width: f64,
    pub family: String,
    pub size: f32,
    pub weight: u16,
    pub threshold: i32,
    pub title: bool,
    pub instructions: bool,
    pub dimensions: bool,
}
fn color(raw: i64) -> Result<[f64; 4]> {
    let [a, r, g, b] = u32::try_from(raw)
        .context("color must be a 32-bit ARGB value")?
        .to_be_bytes();
    Ok([r, g, b, a].map(|v| f64::from(v) / 255.))
}
fn boolean(name: &str, value: i64) -> Result<bool> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => bail!("{name} must be true or false"),
    }
}
impl Config {
    pub fn load() -> Result<Self> {
        let root = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .context("no configuration directory")?;
        let path = root.join("hypr/hypr-share-picker.conf");
        Self::parse(path.try_exists()?.then_some(&path)).with_context(|| path.display().to_string())
    }
    fn parse(path: Option<&Path>) -> Result<Self> {
        let path = CString::new(path.unwrap_or(Path::new("")).as_os_str().as_encoded_bytes())?;
        let mut raw = std::mem::MaybeUninit::<Raw>::zeroed();
        let mut error = [0 as c_char; 2048];
        // SAFETY: the C++ shim uses the same repr(C) fields, initializes all
        // values on success and copies both strings with NUL termination.
        let raw = unsafe {
            if picker_config(
                path.as_ptr(),
                raw.as_mut_ptr(),
                error.as_mut_ptr(),
                error.len(),
            ) != 0
            {
                bail!("{}", CStr::from_ptr(error.as_ptr()).to_string_lossy());
            }
            raw.assume_init()
        };
        ensure!((0..=32).contains(&raw.width), "border_width must be 0–32");
        ensure!((8..=28).contains(&raw.size), "font_size must be 8–28");
        ensure!(
            (1..=128).contains(&raw.threshold),
            "drag_threshold must be 1–128"
        );
        ensure!(
            (100..=900).contains(&raw.weight) && raw.weight % 100 == 0,
            "font_weight must be a multiple of 100 from 100 to 900"
        );
        // SAFETY: family is a NUL-terminated copy in raw, not a C++ pointer.
        let family = unsafe { CStr::from_ptr(raw.family.as_ptr()) }
            .to_str()?
            .to_owned();
        Ok(Self {
            border: color(raw.border)?,
            background: color(raw.background)?,
            width: raw.width as f64,
            family,
            size: raw.size as f32,
            weight: raw.weight as u16,
            threshold: raw.threshold as i32,
            title: boolean("show_window_title", raw.title)?,
            instructions: boolean("show_instructions", raw.instructions)?,
            dimensions: boolean("show_dimensions", raw.dimensions)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn example_matches_defaults() -> Result<()> {
        let defaults = Config::parse(None)?;
        assert_eq!(
            defaults,
            Config::parse(Some(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("hypr-share-picker.conf")
                    .as_path()
            ))?
        );
        assert_eq!(defaults.threshold, 6);
        Ok(())
    }
    #[test]
    fn variables_sources_and_validation() -> Result<()> {
        let dir = env::temp_dir().join(format!("hypr-share-picker-test-{}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let path = dir.join("picker.conf");
        std::fs::write(dir.join("colors.conf"), "$accent = rgba(01020304)\n")?;
        std::fs::write(
            &path,
            "source = colors.conf\nappearance {\n border_color = $accent\n font_family = Noto Sans\n}\nselection {\n drag_threshold = 12\n}\nlabels {\n show_instructions = false\n}\n",
        )?;
        let cfg = Config::parse(Some(&path))?;
        assert_eq!(cfg.border, color(0x04010203)?);
        assert_eq!(cfg.family, "Noto Sans");
        assert_eq!(cfg.threshold, 12);
        assert!(!cfg.instructions);
        for invalid in [
            "source = picker.conf",
            "source = missing.conf",
            "selection:drag_threshold = 0",
            "labels:unknown = true",
        ] {
            std::fs::write(&path, invalid)?;
            assert!(Config::parse(Some(&path)).is_err(), "{invalid}");
        }
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
