fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=assets/app.rc");
    embed_resource::compile(versioned(), embed_resource::NONE).manifest_optional().unwrap();
    let folder = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{folder}\\app.manifest");
}

/// The icon, and the version Windows shows for the file. An unsigned program without
/// one looks unfinished.
fn versioned() -> std::path::PathBuf {
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let core = version.split(['-', '+']).next().unwrap();
    let numbers = format!("{},0", core.replace('.', ","));
    let folder = std::env::var("CARGO_MANIFEST_DIR").unwrap().replace('\\', "/");
    let icon = std::fs::read_to_string("assets/app.rc").unwrap().replace("app.ico", &format!("{folder}/assets/app.ico"));
    let text = format!(
        r#"{icon}
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "COPPSARY"
      VALUE "FileDescription", "Skylight Dock"
      VALUE "FileVersion", "{core}"
      VALUE "InternalName", "skylight-dock"
      VALUE "LegalCopyright", "Copyright (c) 2026 The Skylight authors"
      VALUE "OriginalFilename", "skylight-dock.exe"
      VALUE "ProductName", "Skylight"
      VALUE "ProductVersion", "{core}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let file = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("app.rc");
    std::fs::write(&file, text).unwrap();
    file
}
