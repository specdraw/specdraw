//! Native Desktop Studio binary entrypoint for `specdraw`.

use std::path::PathBuf;

use dioxus::desktop::{Config, LogicalSize, WindowBuilder};
use dioxus::prelude::*;
use specdraw_studio::BuiltInSample;
use specdraw_studio::app::{StudioApp, StudioLaunchConfig};

fn main() {
  let config = parse_launch_config(std::env::args().skip(1));
  let window = WindowBuilder::new()
    .with_title("SpecDraw Studio")
    .with_inner_size(LogicalSize::new(1440.0, 920.0))
    .with_min_inner_size(LogicalSize::new(960.0, 640.0));

  dioxus::LaunchBuilder::desktop()
    .with_cfg(Config::new().with_window(window))
    .with_context(config)
    .launch(desktop_root);
}

fn desktop_root() -> Element {
  let config = try_use_context::<StudioLaunchConfig>().unwrap_or_default();
  rsx! {
    StudioApp { config }
  }
}

fn parse_launch_config(args: impl Iterator<Item = String>) -> StudioLaunchConfig {
  let mut initial_file: Option<PathBuf> = None;
  let mut initial_sample = BuiltInSample::Arch;
  let mut iter = args;
  while let Some(arg) = iter.next() {
    if arg == "--sample"
      && let Some(sample_id) = iter.next()
      && let Some(sample) = BuiltInSample::from_id(&sample_id)
    {
      initial_sample = sample;
    } else if !arg.starts_with('-') && initial_file.is_none() {
      initial_file = Some(PathBuf::from(arg));
    }
  }
  StudioLaunchConfig {
    initial_file,
    initial_sample,
    ..StudioLaunchConfig::default()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_cli_file_and_sample_arguments() {
    let cfg = parse_launch_config(vec!["--sample".to_owned(), "sequence".to_owned()].into_iter());
    assert_eq!(cfg.initial_sample, BuiltInSample::Sequence);
    assert!(cfg.initial_file.is_none());

    let cfg2 =
      parse_launch_config(vec!["fixtures/arch-engine.specdraw.yaml".to_owned()].into_iter());
    assert_eq!(
      cfg2.initial_file,
      Some(PathBuf::from("fixtures/arch-engine.specdraw.yaml"))
    );
  }
}
