fn main() {
    // Version and manifest are parts of a Windows program only.
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    println!("cargo:rerun-if-changed=hook.manifest");
    println!("cargo:rerun-if-changed=sky.manifest");
    let folder = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let hook = versioned_rc("hook.rc", "skylight-hook", "skylight-hook.exe", "Skylight helper", if msvc { "" } else { "hook.manifest" });
    let sky = versioned_rc("sky.rc", "sky", "sky.exe", "Skylight command", if msvc { "" } else { "sky.manifest" });
    embed_resource::compile_for(&hook, ["skylight-hook"], embed_resource::NONE).manifest_optional().unwrap();
    embed_resource::compile_for(&sky, ["sky"], embed_resource::NONE).manifest_optional().unwrap();
    if msvc {
        println!("cargo:rustc-link-arg-bin=skylight-hook=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bin=skylight-hook=/MANIFESTINPUT:{folder}\\hook.manifest");
        println!("cargo:rustc-link-arg-bin=sky=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bin=sky=/MANIFESTINPUT:{folder}\\sky.manifest");
    }
}

/// Version text Windows shows for one program. Without it an unsigned program
/// looks unfinished. Other linkers also read the manifest from this script.
fn versioned_rc(script: &str, name: &str, file: &str, description: &str, manifest: &str) -> std::path::PathBuf {
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    // rc.exe and windres want four numbers. A suffix such as -beta or +build is not one.
    let core = version.split(['-', '+']).next().unwrap_or("0");
    let mut numbers: Vec<&str> = core.split('.').collect();
    numbers.resize(4, "0");
    let numbers: Vec<String> = numbers.into_iter().map(|part| {
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() { "0".into() } else { digits }
    }).collect();
    let folder = std::env::var("CARGO_MANIFEST_DIR").unwrap().replace('\\', "/");
    let manifest_line = if manifest.is_empty() {
        String::new()
    } else {
        format!("1 24 \"{folder}/{manifest}\"\n")
    };
    let text = format!(
        "{manifest_line}\
1 VERSIONINFO\n\
FILEVERSION {0},{1},{2},{3}\n\
PRODUCTVERSION {0},{1},{2},{3}\n\
FILEOS 0x40004\n\
FILETYPE 0x1\n\
BEGIN\n\
  BLOCK \"StringFileInfo\"\n\
  BEGIN\n\
    BLOCK \"040904b0\"\n\
    BEGIN\n\
      VALUE \"CompanyName\", \"COPPSARY\"\n\
      VALUE \"FileDescription\", \"{description}\"\n\
      VALUE \"FileVersion\", \"{core}\"\n\
      VALUE \"InternalName\", \"{name}\"\n\
      VALUE \"LegalCopyright\", \"Copyright (c) 2026 The Skylight authors\"\n\
      VALUE \"OriginalFilename\", \"{file}\"\n\
      VALUE \"ProductName\", \"Skylight\"\n\
      VALUE \"ProductVersion\", \"{core}\"\n\
    END\n\
  END\n\
  BLOCK \"VarFileInfo\"\n\
  BEGIN\n\
    VALUE \"Translation\", 0x409, 1200\n\
  END\n\
END\n",
        numbers[0], numbers[1], numbers[2], numbers[3]
    );
    let dest = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join(script);
    std::fs::write(&dest, text).unwrap();
    dest
}
