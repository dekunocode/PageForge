use std::env;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter};
use std::path::PathBuf;

use flate2::Compression;
use flate2::write::ZlibEncoder;

fn main() {
    println!("cargo:rerun-if-changed=resources/app.rc");
    println!("cargo:rerun-if-changed=assets/app-icon.ico");
    println!("cargo:rerun-if-changed=native/pdfium.dll");
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_OFFLINE");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));

    if env::var("CARGO_FEATURE_OFFLINE").is_ok() {
        let rc_src = fs::read_to_string("resources/app.rc").expect("failed to read resources/app.rc");
        let icon_abs = env::current_dir()
            .expect("failed to get current dir")
            .join("assets")
            .join("app-icon.ico");
        let icon_rc = icon_abs.to_string_lossy().replace('\\', "/");
        let rc_patched = rc_src
            .replace("../assets/app-icon.ico", &icon_rc)
            .replace(
                r#"VALUE "CompanyName", "deku""#,
                r#"VALUE "CompanyName", "Local Tools""#,
            )
            .replace(
                r#"VALUE "LegalCopyright", "Copyright (c) 2026 deku""#,
                r#"VALUE "LegalCopyright", "MIT License""#,
            );
        let rc_offline = out_dir.join("app-offline.rc");
        fs::write(&rc_offline, rc_patched).expect("failed to write offline app.rc");
        embed_resource::compile(&rc_offline, embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    } else {
        embed_resource::compile("resources/app.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }

    let src_dll = PathBuf::from("native/pdfium.dll");
    let dst_zlib = out_dir.join("pdfium.dll.zlib");

    let mut input = BufReader::new(File::open(&src_dll).expect("failed to open native/pdfium.dll"));
    let output = File::create(&dst_zlib).expect("failed to create pdfium.dll.zlib");
    let mut encoder = ZlibEncoder::new(BufWriter::new(output), Compression::default());
    std::io::copy(&mut input, &mut encoder).expect("failed to compress pdfium.dll");
    encoder.finish().expect("failed to finish zlib stream");
}
