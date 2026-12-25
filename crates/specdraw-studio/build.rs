//! Build script for `specdraw-studio`.
//!
//! Embeds the multi-resolution Windows application icon (`app-icon.ico`) and
//! version metadata into `specdraw-studio.exe` on Windows hosts. macOS and
//! Linux builds remain zero-dependency no-ops.

fn main() {
  println!("cargo:rerun-if-changed=assets/icons/app-icon.ico");

  #[cfg(windows)]
  {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
      let mut res = tauri_winres::WindowsResource::new();
      res
        .set_icon("assets/icons/app-icon.ico")
        .set("ProductName", "SpecDraw Studio")
        .set(
          "FileDescription",
          "SpecDraw — Declarative Engineering Diagram Studio",
        );
      if let Err(err) = res.compile() {
        panic!("failed to compile Windows icon resource: {err}");
      }
    }
  }
}
