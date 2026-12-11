use std::env;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::PathBuf;

use flate2::Compression;
use flate2::write::ZlibEncoder;

fn main() {
    println!("cargo:rerun-if-changed=resources/app.rc");
    println!("cargo:rerun-if-changed=assets/app-icon.ico");
    println!("cargo:rerun-if-changed=native/pdfium.dll");

    embed_resource::compile("resources/app.rc", embed_resource::NONE)
        .manifest_optional()
        .unwrap();

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let src_dll = PathBuf::from("native/pdfium.dll");
    let dst_zlib = out_dir.join("pdfium.dll.zlib");

    let mut input = BufReader::new(File::open(&src_dll).expect("failed to open native/pdfium.dll"));
    let output = File::create(&dst_zlib).expect("failed to create pdfium.dll.zlib");
    let mut encoder = ZlibEncoder::new(BufWriter::new(output), Compression::default());
    std::io::copy(&mut input, &mut encoder).expect("failed to compress pdfium.dll");
    encoder.finish().expect("failed to finish zlib stream");
}
