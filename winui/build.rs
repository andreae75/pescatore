//! Mette l'icona dentro il programma. `pescatore.ico` è ricavata da
//! `data/icons/pescatore.svg` (16–256 pixel). Copia anche gli script Python di supporto.

fn main() {
    println!("cargo:rerun-if-changed=pescatore.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // Debug: write all env vars to a temp file (Cargo may suppress eprintln)
    let mut dbg = String::new();
    for (k, v) in std::env::vars() {
        if k.starts_with("CARGO") || k == "OUT_DIR" || k == "TARGET" {
            dbg.push_str(&format!("  {}={}\n", k, v));
        }
    }
    let debug_path = r#"C:\Users\andre\AppData\Local\Temp\build_rs_debug.txt"#;
    std::fs::write(debug_path, format!("=== build.rs run ===\n{}\n", dbg)).ok();

    // Copia gli script Python di estrazione CDN accanto all'eseguibile.
    // OUT_DIR → …/target/release/build/pescatore-winui-xxx/out
    // .parent() due volte → target/release/
    let out_dir = std::env::var("OUT_DIR").unwrap();
    dbg.push_str(&format!("\nOUT_DIR={}\n", out_dir));
    // OUT_DIR → …/target/release/build/pescatore-winui-xxx/out
    // .ancestors(): out(0) → hash(1) → pkg(2) → build(3) → release(4)
    let exe_dir = std::path::Path::new(&out_dir)
        .ancestors()
        .nth(4);
    dbg.push_str(&format!("exe_dir (nth 4) = {:?}", exe_dir.as_ref().map(|p| format!("{}", p.display()))));
    // .ancestors(): out(0) → hash(1) → pkg(2) → build(3) → release(4)
    let exe_dir = exe_dir.expect("impossibile risalire alla directory di output");
    let dest_dir = exe_dir.join("resources");
    std::fs::create_dir_all(&dest_dir).ok();

    // Da winui/ a nucleo/resources/njavtv_extract.py (workspace root/nucleo/)
    // CARGO_MANIFEST_DIR for winui crate = workspace_root/winui
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    dbg.push_str(&format!("\nCARGO_MANIFEST_DIR={}\n", manifest));
    let src_script = std::path::Path::new(&manifest)
        .parent()
        .map(|p| {
            let joined = p.join("nucleo/resources/njavtv_extract.py");
            dbg.push_str(&format!("src candidate={}, exists={}\n", joined.display(), joined.exists()));
            joined
        })
        .filter(|p| p.exists());

    if let Some(src) = src_script {
        dbg.push_str(&format!("\nCopying {} -> {}\n", src.display(), dest_dir.join("njavtv_extract.py").display()));
        match std::fs::copy(&src, dest_dir.join("njavtv_extract.py")) {
            Ok(n) => dbg.push_str(&format!("Copied {} bytes\n", n)),
            Err(e) => dbg.push_str(&format!("COPY FAILED: {}\n", e)),
        }
    } else {
        dbg.push_str("\nERROR: src_script not found!\n");
    }

    // Append debug to file (don't overwrite - append across builds)
    std::fs::write(debug_path, format!("=== build.rs run ===\n{}\n", dbg)).ok();

    let mut risorse = winresource::WindowsResource::new();
    risorse.set_icon("pescatore.ico");
    // Il nome che Windows mostra in "Apri con" e in Gestione attività.
    risorse.set("FileDescription", "Pescatore");
    risorse.set("ProductName", "Pescatore");
    risorse
        .compile()
        .expect("impossibile aggiungere l'icona al programma");
}
