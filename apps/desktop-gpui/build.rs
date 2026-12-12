use std::{env, fs, path::PathBuf};
fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=windows.rc");
    println!("cargo:rerun-if-changed=../desktop/icon.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let version = env!("CARGO_PKG_VERSION");
        let file = out.join("dorham.rc");
        let numbers = format!(
            "{},{},{},0",
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR"),
            env!("CARGO_PKG_VERSION_PATCH")
        );
        let resource = include_str!("windows.rc")
            .replace("@VERSION@", version)
            .replace("@VERSION_NUMBERS@", &numbers)
            .replace(
                "@FLAGS@",
                if env!("CARGO_PKG_VERSION_PRE").is_empty() {
                    "0x0L"
                } else {
                    "0x2L"
                },
            )
            .replace(
                "@ICON@",
                &PathBuf::from("../desktop/icon.ico")
                    .canonicalize()
                    .unwrap()
                    .to_string_lossy()
                    .trim_start_matches(r"\\?\")
                    .replace('\\', "/"),
            );
        fs::write(&file, resource).unwrap();
        embed_resource::compile_for(&file, ["dorham-native"], embed_resource::NONE)
            .manifest_required()
            .expect("Windows resource compiler (rc.exe)");
    }
    let root = PathBuf::from("../web/public/emojis");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut sprites = vec![];
    for theme in fs::read_dir(root).unwrap().flatten() {
        if !theme.file_type().unwrap().is_dir() {
            continue;
        }
        for entry in fs::read_dir(theme.path()).unwrap().flatten() {
            if entry.path().extension().is_some_and(|s| s == "svg") {
                let path = entry.path().canonicalize().unwrap();
                let key = format!(
                    "./emojis/{}/{}",
                    theme.file_name().to_string_lossy(),
                    entry.file_name().to_string_lossy()
                );
                sprites.push(format!("{key:?} => Some(include_bytes!({path:?})),"));
            }
        }
    }
    sprites.sort();
    let out = out.join("emojis.rs");
    fs::write(
        out,
        format!(
            "fn source(src:&str)->Option<&'static [u8]>{{match src{{{}_=>None}}}}",
            sprites.join("\n")
        ),
    )
    .unwrap();
}
