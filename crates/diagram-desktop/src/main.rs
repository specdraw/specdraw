fn main() {
  println!(
    "diagram-desktop v{} powered by {}",
    env!("CARGO_PKG_VERSION"),
    diagram_core::engine_banner()
  );
}

#[cfg(test)]
mod tests {
  #[test]
  fn links_diagram_core() {
    assert_eq!(diagram_core::IR_VERSION, "0.1");
  }
}
