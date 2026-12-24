use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use specdraw_core::ir::{Document, ThemePreset};
use specdraw_core::render::Engine;

fn main() -> Result<(), Box<dyn std::error::Error>> {
  let args: Vec<String> = env::args().collect();
  if args.len() < 3 {
    eprintln!("Usage: render_preview <input.specdraw.yaml> <out_dir>");
    std::process::exit(1);
  }
  let input = PathBuf::from(&args[1]);
  let out_dir = PathBuf::from(&args[2]);
  fs::create_dir_all(&out_dir)?;

  let raw = fs::read_to_string(&input)?;
  let doc = Document::parse(&raw)?;
  let mut engine = Engine::bundled();

  for (suffix, preset) in [
    ("light", ThemePreset::EditorialLight),
    ("dark", ThemePreset::EditorialDark),
  ] {
    let mut themed = doc.clone();
    themed.theme.preset = preset;
    let t0 = Instant::now();
    let rendered = engine.render(&themed)?;
    let svg_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    let (png, pdf) = engine.export_png_and_pdf(&rendered, 2.0)?;
    let export_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let stem = format!("{}.{suffix}", themed.meta.slug);
    fs::write(out_dir.join(format!("{stem}.svg")), &rendered.svg)?;
    fs::write(out_dir.join(format!("{stem}.png")), &png)?;
    fs::write(out_dir.join(format!("{stem}.pdf")), &pdf)?;

    println!(
      "{stem}: {}x{} | ok={} (err={}, warn={}, crossings={:?}) | svg={:.2}ms png+pdf={:.2}ms | png={}B pdf={}B",
      rendered.width,
      rendered.height,
      rendered.report.ok,
      rendered.report.error_count,
      rendered.report.warning_count,
      rendered.report.metrics.crossings,
      svg_ms,
      export_ms,
      png.len(),
      pdf.len(),
    );
    for d in &rendered.report.diagnostics {
      println!(
        "  [{:?}] {:?} ({:?}): {}",
        d.severity, d.code, d.target_id, d.message
      );
    }
  }

  Ok(())
}
