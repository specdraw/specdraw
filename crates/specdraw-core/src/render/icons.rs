//! Built-in pure-SVG `<path>` tech-stack vector icon library.
//!
//! Every icon is authored strictly as standard SVG `<path>` primitives on a
//! `24×24` viewBox — zero `<foreignObject>`, zero external images, zero `<text>`
//! glyphs — guaranteeing 100% deterministic parity across browsers, `WKWebView`,
//! `resvg` PNG, and `svg2pdf` PDF across all 5 themes and 8 semantic `Tone` palettes.

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use crate::ir::syntax::suggest_closest;
use crate::render::svg::SvgCanvas;
use crate::theme::TonePalette;

/// Logical category used by docs, schema hints, and Studio's icon picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconCategory {
  Language,
  Database,
  Messaging,
  Cloud,
  Network,
  Client,
  AiInfra,
}

impl IconCategory {
  /// All categories in canonical display order.
  pub const ALL: [Self; 7] = [
    Self::Language,
    Self::Database,
    Self::Messaging,
    Self::Cloud,
    Self::Network,
    Self::Client,
    Self::AiInfra,
  ];

  /// Short English category prefix.
  #[must_use]
  pub const fn label(self) -> &'static str {
    match self {
      Self::Language => "Language",
      Self::Database => "Database",
      Self::Messaging => "Messaging",
      Self::Cloud => "Cloud",
      Self::Network => "Network",
      Self::Client => "Client",
      Self::AiInfra => "AI & Infra",
    }
  }
}

/// Theme-adaptive paint role for a single SVG `<path>` inside a [`TechIcon`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathPaint {
  /// Crisp primary vector stroke (`stroke-width="1.8"`).
  Stroke,
  /// Secondary fine detail stroke (`stroke-width="1.35"`).
  StrokeThin,
  /// Solid accent fill (`fill="{accent}"`).
  Fill,
  /// Soft theme-tinted fill with crisp accent outline (`fill="{fill_bg}" stroke="{accent}"`).
  SoftFillStroke,
}

/// One pure-SVG `<path>` primitive in `0..=24` viewBox coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconPath {
  pub d: &'static str,
  pub paint: PathPaint,
}

/// Descriptor for a built-in pure-SVG tech-stack vector icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TechIcon {
  pub id: &'static str,
  pub label: &'static str,
  pub category: IconCategory,
  pub paths: &'static [IconPath],
}

const fn stroke(d: &'static str) -> IconPath {
  IconPath {
    d,
    paint: PathPaint::Stroke,
  }
}

const fn thin(d: &'static str) -> IconPath {
  IconPath {
    d,
    paint: PathPaint::StrokeThin,
  }
}

const fn fill(d: &'static str) -> IconPath {
  IconPath {
    d,
    paint: PathPaint::Fill,
  }
}

const fn soft(d: &'static str) -> IconPath {
  IconPath {
    d,
    paint: PathPaint::SoftFillStroke,
  }
}

/// All 33 built-in tech-stack vector icons in canonical grouped order.
pub const TECH_ICONS: &[TechIcon] = &[
  // -------------------------------------------------------------------------
  // 1. Languages & Runtimes (6)
  // -------------------------------------------------------------------------
  TechIcon {
    id: "rust",
    label: "Rust",
    category: IconCategory::Language,
    paths: &[
      // Outer gear ring + 8 radial precision cogs + inner axle ring.
      soft("M 12 5.4 A 6.6 6.6 0 1 0 12 18.6 A 6.6 6.6 0 1 0 12 5.4 Z"),
      stroke(
        "M 12 2.4 V 5.2 M 12 18.8 V 21.6 M 2.4 12 H 5.2 M 18.8 12 H 21.6 \
         M 5.2 5.2 L 7.2 7.2 M 16.8 16.8 L 18.8 18.8 M 18.8 5.2 L 16.8 7.2 M 7.2 16.8 L 5.2 18.8",
      ),
      stroke("M 12 9.2 A 2.8 2.8 0 1 0 12 14.8 A 2.8 2.8 0 1 0 12 9.2 Z"),
    ],
  },
  TechIcon {
    id: "python",
    label: "Python",
    category: IconCategory::Language,
    paths: &[
      // Top interlocked serpent block.
      soft(
        "M 11.8 3.2 C 8.4 3.2 8.4 4.8 8.4 6.4 V 8.5 H 14.5 V 9.4 H 6.6 \
         C 4.6 9.4 3.4 10.7 3.4 12.6 C 3.4 14.5 4.5 15.6 6.4 15.6 H 8.2 \
         V 13.4 C 8.2 11.7 9.4 10.6 11.2 10.6 H 14.8 C 16.1 10.6 16.9 9.7 16.9 8.4 \
         V 6.2 C 16.9 4.2 15.2 3.2 11.8 3.2 Z",
      ),
      // Bottom interlocked serpent block.
      stroke(
        "M 12.2 20.8 C 15.6 20.8 15.6 19.2 15.6 17.6 V 15.5 H 9.5 V 14.6 H 17.4 \
         C 19.4 14.6 20.6 13.3 20.6 11.4 C 20.6 9.5 19.5 8.4 17.6 8.4 H 15.8 \
         V 10.6 C 15.8 12.3 14.6 13.4 12.8 13.4 H 9.2 C 7.9 13.4 7.1 14.3 7.1 15.6 \
         V 17.8 C 7.1 19.8 8.8 20.8 12.2 20.8 Z",
      ),
      // Twin eye dots.
      fill("M 10.3 5.2 A 0.9 0.9 0 1 0 10.3 7.0 A 0.9 0.9 0 1 0 10.3 5.2 Z"),
      fill("M 13.7 17.0 A 0.9 0.9 0 1 0 13.7 18.8 A 0.9 0.9 0 1 0 13.7 17.0 Z"),
    ],
  },
  TechIcon {
    id: "typescript",
    label: "TypeScript",
    category: IconCategory::Language,
    paths: &[
      soft(
        "M 5.5 3.5 H 18.5 Q 20.5 3.5 20.5 5.5 V 18.5 Q 20.5 20.5 18.5 20.5 \
         H 5.5 Q 3.5 20.5 3.5 18.5 V 5.5 Q 3.5 3.5 5.5 3.5 Z",
      ),
      // Geometric T + S monogram.
      stroke("M 6.5 11.2 H 12.1 M 9.3 11.2 V 17.6"),
      stroke(
        "M 17.7 12.3 C 17.2 11.4 16.0 11.0 14.9 11.3 C 13.8 11.6 13.5 12.6 14.0 13.4 \
         C 14.6 14.2 17.3 14.2 17.8 15.5 C 18.2 16.7 17.2 17.8 15.6 17.8 \
         C 14.5 17.8 13.7 17.3 13.3 16.6",
      ),
    ],
  },
  TechIcon {
    id: "go",
    label: "Go",
    category: IconCategory::Language,
    paths: &[
      // Speed streaks + bold G and O geometric glyphs.
      thin("M 2.4 9.0 H 6.8 M 3.2 12.2 H 6.4 M 2.4 15.4 H 6.0"),
      stroke(
        "M 13.8 9.2 C 13.1 8.1 11.8 7.7 10.6 8.1 C 8.9 8.6 8.0 10.3 8.0 12.2 \
         C 8.0 14.4 9.3 16.2 11.5 16.2 C 13.1 16.2 14.2 15.1 14.3 13.3 H 11.6",
      ),
      stroke("M 18.4 8.2 A 3.1 4.0 0 1 0 18.4 16.2 A 3.1 4.0 0 1 0 18.4 8.2 Z"),
    ],
  },
  TechIcon {
    id: "java",
    label: "Java",
    category: IconCategory::Language,
    paths: &[
      // Steaming coffee cup + saucer.
      soft(
        "M 5.0 10.8 H 15.8 V 15.0 C 15.8 17.5 14.0 19.0 11.5 19.0 H 9.3 \
         C 6.8 19.0 5.0 17.5 5.0 15.0 Z",
      ),
      stroke(
        "M 15.8 11.8 H 17.6 C 19.0 11.8 19.9 12.7 19.9 13.9 C 19.9 15.1 19.0 16.0 17.6 16.0 H 15.8",
      ),
      stroke("M 4.0 21.0 H 17.8"),
      thin("M 8.5 8.4 C 8.2 7.0 9.8 6.4 9.4 4.4 M 12.4 8.4 C 12.1 7.0 13.7 6.4 13.3 4.4"),
    ],
  },
  TechIcon {
    id: "wasm",
    label: "WebAssembly",
    category: IconCategory::Language,
    paths: &[
      // Classic top-notched WebAssembly module square + crisp W glyph.
      soft("M 4.0 4.0 H 9.0 A 3.0 3.0 0 0 0 15.0 4.0 H 20.0 V 20.0 H 4.0 Z"),
      stroke("M 6.8 12.0 L 8.6 17.2 L 10.6 12.6 L 12.6 17.2 L 14.4 12.0"),
      thin("M 15.2 17.2 L 16.8 12.0 L 18.4 17.2 M 15.8 15.6 H 17.8"),
    ],
  },
  // -------------------------------------------------------------------------
  // 2. Databases & Storage (6)
  // -------------------------------------------------------------------------
  TechIcon {
    id: "postgres",
    label: "PostgreSQL",
    category: IconCategory::Database,
    paths: &[
      // Minimalist geometric elephant head, swept ear, forehead dome, and curved trunk.
      soft(
        "M 7.2 7.0 C 5.0 7.2 3.6 9.1 3.9 11.9 C 4.2 14.1 5.6 15.4 7.3 15.6 \
         V 11.4 C 7.3 9.0 8.5 7.1 10.2 6.6",
      ),
      stroke(
        "M 7.4 7.0 C 9.3 4.4 13.8 4.2 16.6 6.2 C 19.0 7.9 19.9 10.9 18.8 13.7 \
         C 18.1 15.4 16.2 16.2 15.8 18.2 C 15.5 19.6 16.6 20.4 17.9 19.8",
      ),
      stroke("M 7.4 15.6 C 9.0 16.5 11.4 16.5 13.0 15.4 V 18.6 C 13.0 19.8 14.0 20.4 15.0 20.2"),
      fill("M 14.4 8.7 A 1.0 1.0 0 1 0 14.4 10.7 A 1.0 1.0 0 1 0 14.4 8.7 Z"),
    ],
  },
  TechIcon {
    id: "redis",
    label: "Redis",
    category: IconCategory::Database,
    paths: &[
      // Iconic 3-layer stacked isometric diamond slabs.
      soft("M 12.0 3.6 L 20.4 7.6 L 12.0 11.6 L 3.6 7.6 Z"),
      stroke("M 3.6 12.0 L 12.0 16.0 L 20.4 12.0"),
      stroke("M 3.6 16.4 L 12.0 20.4 L 20.4 16.4"),
      fill("M 12.0 6.2 L 13.9 7.6 L 12.0 9.0 L 10.1 7.6 Z"),
    ],
  },
  TechIcon {
    id: "mysql",
    label: "MySQL",
    category: IconCategory::Database,
    paths: &[
      // Stylized leaping dolphin silhouette over a subtle wave.
      stroke(
        "M 4.6 16.8 C 6.4 11.4 10.8 5.6 16.2 4.8 C 18.1 4.5 19.5 5.6 19.0 7.3 \
         C 18.5 9.1 16.2 10.2 14.5 10.8 C 16.3 11.9 17.1 13.9 16.0 16.2",
      ),
      thin("M 10.4 8.2 L 8.2 5.4 M 15.8 7.0 A 0.7 0.7 0 1 0 15.8 8.4 A 0.7 0.7 0 1 0 15.8 7.0 Z"),
      stroke("M 3.6 19.4 Q 7.8 17.6 12.0 19.4 T 20.4 19.4"),
    ],
  },
  TechIcon {
    id: "mongodb",
    label: "MongoDB",
    category: IconCategory::Database,
    paths: &[
      // Crisp pointed leaf silhouette + vertical central stem.
      soft(
        "M 12.0 3.0 C 16.6 6.8 18.0 11.7 16.4 15.5 C 15.2 18.1 13.3 19.3 12.0 20.0 \
         C 10.7 19.3 8.8 18.1 7.6 15.5 C 6.0 11.7 7.4 6.8 12.0 3.0 Z",
      ),
      stroke("M 12.0 7.2 V 21.4"),
    ],
  },
  TechIcon {
    id: "sqlite",
    label: "SQLite",
    category: IconCategory::Database,
    paths: &[
      // Compact database cylinder + signature quill/feather accent.
      soft("M 4.4 7.8 A 6.2 2.4 0 1 0 16.8 7.8 A 6.2 2.4 0 1 0 4.4 7.8 Z"),
      stroke("M 4.4 7.8 V 17.4 A 6.2 2.4 0 0 0 16.8 17.4 V 7.8"),
      thin("M 4.4 12.6 A 6.2 2.4 0 0 0 16.8 12.6"),
      stroke(
        "M 13.6 16.4 L 20.2 4.6 M 15.6 12.2 C 18.4 10.8 19.8 8.0 20.2 4.6 C 17.4 5.4 15.2 7.4 14.4 10.0",
      ),
    ],
  },
  TechIcon {
    id: "s3",
    label: "S3 / Object Storage",
    category: IconCategory::Database,
    paths: &[
      // Storage bucket with curved bail handle + object emblem.
      soft("M 5.6 8.4 H 18.4 L 16.9 19.2 Q 16.7 20.6 15.2 20.6 H 8.8 Q 7.3 20.6 7.1 19.2 Z"),
      stroke("M 8.2 8.4 C 8.2 5.2 9.8 3.6 12.0 3.6 C 14.2 3.6 15.8 5.2 15.8 8.4"),
      thin("M 12.0 11.8 L 15.0 13.4 L 12.0 15.0 L 9.0 13.4 Z M 9.0 15.8 L 12.0 17.4 L 15.0 15.8"),
    ],
  },
  // -------------------------------------------------------------------------
  // 3. Messaging & RPC (3)
  // -------------------------------------------------------------------------
  TechIcon {
    id: "kafka",
    label: "Apache Kafka",
    category: IconCategory::Messaging,
    paths: &[
      // Iconic vertical broker spine connected to 3 satellite topic nodes.
      stroke("M 8.6 7.4 V 16.6 M 10.6 10.9 L 15.2 8.1 M 10.6 13.1 L 15.2 15.9"),
      soft("M 8.6 3.2 A 2.1 2.1 0 1 0 8.6 7.4 A 2.1 2.1 0 1 0 8.6 3.2 Z"),
      soft("M 8.6 9.8 A 2.2 2.2 0 1 0 8.6 14.2 A 2.2 2.2 0 1 0 8.6 9.8 Z"),
      soft("M 8.6 16.6 A 2.1 2.1 0 1 0 8.6 20.8 A 2.1 2.1 0 1 0 8.6 16.6 Z"),
      soft("M 17.0 5.0 A 2.1 2.1 0 1 0 17.0 9.2 A 2.1 2.1 0 1 0 17.0 5.0 Z"),
      soft("M 17.0 14.8 A 2.1 2.1 0 1 0 17.0 19.0 A 2.1 2.1 0 1 0 17.0 14.8 Z"),
    ],
  },
  TechIcon {
    id: "rabbitmq",
    label: "RabbitMQ",
    category: IconCategory::Messaging,
    paths: &[
      // Minimalist twin-ear rabbit silhouette + eye square.
      soft(
        "M 5.4 4.4 Q 5.4 3.4 6.4 3.4 H 7.8 Q 8.8 3.4 8.8 4.4 V 10.6 H 11.4 V 4.4 \
         Q 11.4 3.4 12.4 3.4 H 13.8 Q 14.8 3.4 14.8 4.4 V 10.6 H 17.4 \
         Q 19.6 10.6 19.6 12.8 V 18.4 Q 19.6 20.4 17.6 20.4 H 7.2 \
         Q 5.4 20.4 5.4 18.6 Z",
      ),
      fill("M 13.8 13.8 H 16.4 V 16.4 H 13.8 Z"),
    ],
  },
  TechIcon {
    id: "grpc",
    label: "gRPC",
    category: IconCategory::Messaging,
    paths: &[
      // Hexagonal protocol frame with opposing bidirectional stream arrows.
      soft("M 12.0 3.0 L 19.8 7.5 V 16.5 L 12.0 21.0 L 4.2 16.5 V 7.5 Z"),
      stroke(
        "M 7.6 10.0 H 16.4 M 14.0 7.8 L 16.4 10.0 L 14.0 12.2 \
         M 16.4 14.0 H 7.6 M 10.0 11.8 L 7.6 14.0 L 10.0 16.2",
      ),
    ],
  },
  // -------------------------------------------------------------------------
  // 4. Cloud Native & Infra (5)
  // -------------------------------------------------------------------------
  TechIcon {
    id: "kubernetes",
    label: "Kubernetes",
    category: IconCategory::Cloud,
    paths: &[
      // Iconic 7-spoke nautical helm wheel.
      soft("M 12.0 5.0 A 7.0 7.0 0 1 0 12.0 19.0 A 7.0 7.0 0 1 0 12.0 5.0 Z"),
      stroke(
        "M 12.0 2.4 V 9.4 \
         M 19.5 6.0 L 14.0 10.4 \
         M 21.4 14.1 L 14.5 12.6 \
         M 16.2 20.6 L 13.1 14.3 \
         M 7.8 20.6 L 10.9 14.3 \
         M 2.6 14.1 L 9.5 12.6 \
         M 4.5 6.0 L 10.0 10.4",
      ),
      soft("M 12.0 9.4 A 2.6 2.6 0 1 0 12.0 14.6 A 2.6 2.6 0 1 0 12.0 9.4 Z"),
    ],
  },
  TechIcon {
    id: "docker",
    label: "Docker",
    category: IconCategory::Cloud,
    paths: &[
      // Stacked container crates over whale hull with tail fluke.
      thin(
        "M 6.0 9.4 H 8.8 V 12.0 H 6.0 Z M 9.4 9.4 H 12.2 V 12.0 H 9.4 Z M 12.8 9.4 H 15.6 V 12.0 H 12.8 Z M 9.4 6.2 H 12.2 V 8.8 H 9.4 Z",
      ),
      soft(
        "M 3.2 13.4 H 18.8 C 19.4 12.2 20.6 11.4 21.6 11.9 C 21.3 13.2 20.4 14.0 19.6 14.4 \
         C 18.8 17.6 15.8 19.6 11.2 19.6 C 6.4 19.6 3.5 17.2 3.2 13.4 Z",
      ),
      fill("M 6.6 15.2 A 0.8 0.8 0 1 0 6.6 16.8 A 0.8 0.8 0 1 0 6.6 15.2 Z"),
    ],
  },
  TechIcon {
    id: "aws",
    label: "AWS",
    category: IconCategory::Cloud,
    paths: &[
      // Cloud silhouette above curved smile arrow.
      soft(
        "M 6.0 14.4 H 18.0 C 19.8 14.4 20.8 13.1 20.8 11.6 C 20.8 10.1 19.6 9.0 18.2 8.9 \
         C 17.7 6.4 15.5 4.6 13.0 4.6 C 10.6 4.6 8.6 6.1 8.0 8.2 \
         C 5.8 8.4 4.2 10.0 4.2 11.9 C 4.2 13.4 5.0 14.4 6.0 14.4 Z",
      ),
      stroke("M 5.4 17.6 Q 12.0 21.2 18.8 17.5 M 16.8 16.6 L 19.2 17.4 L 18.2 19.7"),
    ],
  },
  TechIcon {
    id: "gcp",
    label: "Google Cloud",
    category: IconCategory::Cloud,
    paths: &[
      // Hexagonal cloud cluster with 3 connected partitions + inner hub.
      soft("M 12.0 3.2 L 19.8 7.6 V 16.4 L 12.0 20.8 L 4.2 16.4 V 7.6 Z"),
      thin("M 12.0 3.2 V 9.4 M 19.8 16.4 L 14.3 13.3 M 4.2 16.4 L 9.7 13.3"),
      stroke("M 12.0 9.4 A 2.6 2.6 0 1 0 12.0 14.6 A 2.6 2.6 0 1 0 12.0 9.4 Z"),
    ],
  },
  TechIcon {
    id: "cloudflare",
    label: "Cloudflare",
    category: IconCategory::Cloud,
    paths: &[
      // Edge cloud silhouette + left velocity rays.
      soft(
        "M 8.2 16.8 H 18.4 C 20.0 16.8 21.0 15.6 21.0 14.2 C 21.0 12.8 19.9 11.7 18.5 11.6 \
         C 18.1 9.2 16.0 7.4 13.5 7.4 C 11.4 7.4 9.5 8.8 8.9 10.8 \
         C 7.1 10.9 5.8 12.2 5.8 13.9 C 5.8 15.6 6.8 16.8 8.2 16.8 Z",
      ),
      stroke("M 2.6 10.4 H 5.6 M 2.0 13.4 H 4.2 M 2.8 16.4 H 4.8"),
    ],
  },
  // -------------------------------------------------------------------------
  // 5. Gateways, Networking & Security (5)
  // -------------------------------------------------------------------------
  TechIcon {
    id: "nginx",
    label: "NGINX",
    category: IconCategory::Network,
    paths: &[
      // Hexagonal proxy shield with bold geometric N.
      soft("M 12.0 3.0 L 19.8 7.5 V 16.5 L 12.0 21.0 L 4.2 16.5 V 7.5 Z"),
      stroke("M 8.6 16.2 V 7.8 L 15.4 16.2 V 7.8"),
    ],
  },
  TechIcon {
    id: "envoy",
    label: "Envoy Proxy",
    category: IconCategory::Network,
    paths: &[
      // Diamond service-mesh prism with forward routing chevron.
      soft("M 12.0 3.0 L 21.0 12.0 L 12.0 21.0 L 3.0 12.0 Z"),
      stroke("M 7.8 12.0 H 16.2 M 12.2 8.2 L 16.2 12.0 L 12.2 15.8"),
    ],
  },
  TechIcon {
    id: "graphql",
    label: "GraphQL",
    category: IconCategory::Network,
    paths: &[
      // Iconic hexagon + inscribed equilateral triangle + 6 vertex nodes.
      thin("M 12.0 4.0 L 18.9 8.0 V 16.0 L 12.0 20.0 L 5.1 16.0 V 8.0 Z"),
      stroke("M 12.0 4.0 L 18.9 16.0 H 5.1 Z"),
      fill(
        "M 12.0 2.6 A 1.4 1.4 0 1 0 12.0 5.4 A 1.4 1.4 0 1 0 12.0 2.6 Z \
         M 18.9 6.6 A 1.4 1.4 0 1 0 18.9 9.4 A 1.4 1.4 0 1 0 18.9 6.6 Z \
         M 18.9 14.6 A 1.4 1.4 0 1 0 18.9 17.4 A 1.4 1.4 0 1 0 18.9 14.6 Z \
         M 12.0 18.6 A 1.4 1.4 0 1 0 12.0 21.4 A 1.4 1.4 0 1 0 12.0 18.6 Z \
         M 5.1 14.6 A 1.4 1.4 0 1 0 5.1 17.4 A 1.4 1.4 0 1 0 5.1 14.6 Z \
         M 5.1 6.6 A 1.4 1.4 0 1 0 5.1 9.4 A 1.4 1.4 0 1 0 5.1 6.6 Z",
      ),
    ],
  },
  TechIcon {
    id: "api",
    label: "REST / API",
    category: IconCategory::Network,
    paths: &[
      // Curly braces framing a crisp endpoint arrow.
      stroke(
        "M 7.8 4.8 C 6.0 4.8 5.4 5.8 5.4 7.3 V 9.9 C 5.4 11.0 4.6 11.7 3.6 12.0 \
         C 4.6 12.3 5.4 13.0 5.4 14.1 V 16.7 C 5.4 18.2 6.0 19.2 7.8 19.2",
      ),
      stroke(
        "M 16.2 4.8 C 18.0 4.8 18.6 5.8 18.6 7.3 V 9.9 C 18.6 11.0 19.4 11.7 20.4 12.0 \
         C 19.4 12.3 18.6 13.0 18.6 14.1 V 16.7 C 18.6 18.2 18.0 19.2 16.2 19.2",
      ),
      stroke("M 9.2 12.0 H 14.8 M 12.6 9.8 L 14.8 12.0 L 12.6 14.2"),
    ],
  },
  TechIcon {
    id: "auth",
    label: "Auth / Security",
    category: IconCategory::Network,
    paths: &[
      // Security shield + centered keyhole.
      soft(
        "M 12.0 3.0 L 19.4 5.8 V 11.6 C 19.4 16.2 16.2 19.6 12.0 21.0 \
         C 7.8 19.6 4.6 16.2 4.6 11.6 V 5.8 Z",
      ),
      stroke("M 12.0 8.8 A 1.9 1.9 0 1 0 12.0 12.6 A 1.9 1.9 0 1 0 12.0 8.8 Z M 12.0 12.6 V 16.0"),
    ],
  },
  // -------------------------------------------------------------------------
  // 6. Clients & Surfaces (3)
  // -------------------------------------------------------------------------
  TechIcon {
    id: "browser",
    label: "Web Browser",
    category: IconCategory::Client,
    paths: &[
      soft(
        "M 5.2 4.8 H 18.8 Q 20.6 4.8 20.6 6.6 V 17.4 Q 20.6 19.2 18.8 19.2 \
         H 5.2 Q 3.4 19.2 3.4 17.4 V 6.6 Q 3.4 4.8 5.2 4.8 Z",
      ),
      thin("M 3.4 9.0 H 20.6"),
      fill(
        "M 6.0 6.2 A 0.75 0.75 0 1 0 6.0 7.7 A 0.75 0.75 0 1 0 6.0 6.2 Z \
         M 8.5 6.2 A 0.75 0.75 0 1 0 8.5 7.7 A 0.75 0.75 0 1 0 8.5 6.2 Z \
         M 11.0 6.2 A 0.75 0.75 0 1 0 11.0 7.7 A 0.75 0.75 0 1 0 11.0 6.2 Z",
      ),
      thin("M 6.8 12.6 H 17.2 M 6.8 15.6 H 13.6"),
    ],
  },
  TechIcon {
    id: "mobile",
    label: "Mobile App",
    category: IconCategory::Client,
    paths: &[
      soft(
        "M 8.2 3.2 H 15.8 Q 17.6 3.2 17.6 5.0 V 19.0 Q 17.6 20.8 15.8 20.8 \
         H 8.2 Q 6.4 20.8 6.4 19.0 V 5.0 Q 6.4 3.2 8.2 3.2 Z",
      ),
      thin("M 10.4 5.8 H 13.6"),
      stroke("M 10.2 18.2 H 13.8"),
    ],
  },
  TechIcon {
    id: "terminal",
    label: "CLI / Terminal",
    category: IconCategory::Client,
    paths: &[
      soft(
        "M 5.2 4.8 H 18.8 Q 20.6 4.8 20.6 6.6 V 17.4 Q 20.6 19.2 18.8 19.2 \
         H 5.2 Q 3.4 19.2 3.4 17.4 V 6.6 Q 3.4 4.8 5.2 4.8 Z",
      ),
      stroke("M 7.4 9.4 L 10.8 12.2 L 7.4 15.0 M 12.6 15.0 H 16.8"),
    ],
  },
  // -------------------------------------------------------------------------
  // 7. AI / Compute / Observability (5)
  // -------------------------------------------------------------------------
  TechIcon {
    id: "llm",
    label: "LLM / AI Model",
    category: IconCategory::AiInfra,
    paths: &[
      // 4-point generative sparkle star + companion star.
      soft(
        "M 11.4 3.2 C 12.0 8.2 14.8 11.0 19.8 11.6 C 14.8 12.2 12.0 15.0 11.4 20.0 \
         C 10.8 15.0 8.0 12.2 3.0 11.6 C 8.0 11.0 10.8 8.2 11.4 3.2 Z",
      ),
      fill(
        "M 18.6 3.2 L 19.3 5.1 L 21.2 5.8 L 19.3 6.5 L 18.6 8.4 L 17.9 6.5 L 16.0 5.8 L 17.9 5.1 Z",
      ),
    ],
  },
  TechIcon {
    id: "agent",
    label: "AI Agent",
    category: IconCategory::AiInfra,
    paths: &[
      // Autonomous agent visor head + antenna + twin eyes.
      stroke("M 12.0 3.6 V 6.8 M 3.0 11.4 V 14.6 M 21.0 11.4 V 14.6"),
      fill("M 12.0 2.4 A 1.2 1.2 0 1 0 12.0 4.8 A 1.2 1.2 0 1 0 12.0 2.4 Z"),
      soft(
        "M 6.8 6.8 H 17.2 Q 19.2 6.8 19.2 8.8 V 16.8 Q 19.2 18.8 17.2 18.8 \
         H 6.8 Q 4.8 18.8 4.8 16.8 V 8.8 Q 4.8 6.8 6.8 6.8 Z",
      ),
      fill(
        "M 9.3 10.8 A 1.2 1.2 0 1 0 9.3 13.2 A 1.2 1.2 0 1 0 9.3 10.8 Z \
         M 14.7 10.8 A 1.2 1.2 0 1 0 14.7 13.2 A 1.2 1.2 0 1 0 14.7 10.8 Z",
      ),
      thin("M 9.2 15.8 H 14.8"),
    ],
  },
  TechIcon {
    id: "vector",
    label: "Vector DB",
    category: IconCategory::AiInfra,
    paths: &[
      // 3D isometric embedding axes + semantic cluster dots.
      stroke("M 12.0 12.2 V 4.2 M 12.0 12.2 L 19.2 16.4 M 12.0 12.2 L 4.8 16.4"),
      thin(
        "M 10.2 5.8 L 12.0 4.0 L 13.8 5.8 M 18.4 14.2 L 19.4 16.6 L 16.9 16.8 M 5.6 14.2 L 4.6 16.6 L 7.1 16.8",
      ),
      fill(
        "M 16.8 7.0 A 1.3 1.3 0 1 0 16.8 9.6 A 1.3 1.3 0 1 0 16.8 7.0 Z \
         M 7.2 8.2 A 1.2 1.2 0 1 0 7.2 10.6 A 1.2 1.2 0 1 0 7.2 8.2 Z \
         M 12.0 17.2 A 1.3 1.3 0 1 0 12.0 19.8 A 1.3 1.3 0 1 0 12.0 17.2 Z",
      ),
    ],
  },
  TechIcon {
    id: "gpu",
    label: "GPU / Compute",
    category: IconCategory::AiInfra,
    paths: &[
      // IC microchip die with core + 12 perimeter pins.
      soft(
        "M 8.2 6.8 H 15.8 Q 17.2 6.8 17.2 8.2 V 15.8 Q 17.2 17.2 15.8 17.2 \
         H 8.2 Q 6.8 17.2 6.8 15.8 V 8.2 Q 6.8 6.8 8.2 6.8 Z",
      ),
      fill("M 10.0 10.0 H 14.0 V 14.0 H 10.0 Z"),
      stroke(
        "M 9.2 3.4 V 6.6 M 12.0 3.4 V 6.6 M 14.8 3.4 V 6.6 \
         M 9.2 17.4 V 20.6 M 12.0 17.4 V 20.6 M 14.8 17.4 V 20.6 \
         M 3.4 9.2 H 6.6 M 3.4 12.0 H 6.6 M 3.4 14.8 H 6.6 \
         M 17.4 9.2 H 20.6 M 17.4 12.0 H 20.6 M 17.4 14.8 H 20.6",
      ),
    ],
  },
  TechIcon {
    id: "observability",
    label: "Observability",
    category: IconCategory::AiInfra,
    paths: &[
      // Telemetry monitor frame + heartbeat waveform.
      soft(
        "M 5.2 4.6 H 18.8 Q 20.6 4.6 20.6 6.4 V 17.6 Q 20.6 19.4 18.8 19.4 \
         H 5.2 Q 3.4 19.4 3.4 17.6 V 6.4 Q 3.4 4.6 5.2 4.6 Z",
      ),
      stroke("M 5.6 12.6 H 8.4 L 10.2 8.2 L 13.0 16.0 L 14.9 11.2 L 16.3 12.6 H 18.4"),
    ],
  },
];

/// Canonical list of all 33 built-in icon identifiers.
pub const TECH_ICON_IDS: &[&str] = &[
  "rust",
  "python",
  "typescript",
  "go",
  "java",
  "wasm",
  "postgres",
  "redis",
  "mysql",
  "mongodb",
  "sqlite",
  "s3",
  "kafka",
  "rabbitmq",
  "grpc",
  "kubernetes",
  "docker",
  "aws",
  "gcp",
  "cloudflare",
  "nginx",
  "envoy",
  "graphql",
  "api",
  "auth",
  "browser",
  "mobile",
  "terminal",
  "llm",
  "agent",
  "vector",
  "gpu",
  "observability",
];

/// Common ecosystem aliases / shorthands mapped to canonical icon IDs for `Did you mean` hints.
const ICON_ALIAS_MAP: &[(&str, &str)] = &[
  ("rs", "rust"),
  ("cargo", "rust"),
  ("py", "python"),
  ("ts", "typescript"),
  ("js", "typescript"),
  ("node", "typescript"),
  ("nodejs", "typescript"),
  ("golang", "go"),
  ("jvm", "java"),
  ("webassembly", "wasm"),
  ("postgresql", "postgres"),
  ("pg", "postgres"),
  ("psql", "postgres"),
  ("valkey", "redis"),
  ("memcached", "redis"),
  ("mariadb", "mysql"),
  ("mongo", "mongodb"),
  ("sqlite3", "sqlite"),
  ("bucket", "s3"),
  ("minio", "s3"),
  ("oss", "s3"),
  ("r2", "s3"),
  ("object_storage", "s3"),
  ("redpanda", "kafka"),
  ("pulsar", "kafka"),
  ("rabbit", "rabbitmq"),
  ("amqp", "rabbitmq"),
  ("protobuf", "grpc"),
  ("rpc", "grpc"),
  ("k8s", "kubernetes"),
  ("kube", "kubernetes"),
  ("eks", "kubernetes"),
  ("gke", "kubernetes"),
  ("container", "docker"),
  ("podman", "docker"),
  ("amazon", "aws"),
  ("google", "gcp"),
  ("cf", "cloudflare"),
  ("cdn", "cloudflare"),
  ("proxy", "nginx"),
  ("mesh", "envoy"),
  ("istio", "envoy"),
  ("gql", "graphql"),
  ("rest", "api"),
  ("http", "api"),
  ("openapi", "api"),
  ("security", "auth"),
  ("lock", "auth"),
  ("jwt", "auth"),
  ("oauth", "auth"),
  ("shield", "auth"),
  ("web", "browser"),
  ("frontend", "browser"),
  ("spa", "browser"),
  ("ios", "mobile"),
  ("android", "mobile"),
  ("app", "mobile"),
  ("cli", "terminal"),
  ("shell", "terminal"),
  ("console", "terminal"),
  ("ai", "llm"),
  ("openai", "llm"),
  ("claude", "llm"),
  ("gemini", "llm"),
  ("model", "llm"),
  ("bot", "agent"),
  ("copilot", "agent"),
  ("mcp", "agent"),
  ("pgvector", "vector"),
  ("qdrant", "vector"),
  ("milvus", "vector"),
  ("pinecone", "vector"),
  ("embeddings", "vector"),
  ("cpu", "gpu"),
  ("cuda", "gpu"),
  ("tpu", "gpu"),
  ("chip", "gpu"),
  ("metrics", "observability"),
  ("prometheus", "observability"),
  ("grafana", "observability"),
  ("otel", "observability"),
  ("telemetry", "observability"),
  ("monitor", "observability"),
];

/// Maximum accepted byte size for a single custom SVG icon file (`256 KiB`).
pub const MAX_CUSTOM_ICON_BYTES: usize = 256 * 1024;

/// One sanitized pure-SVG `<path>` primitive extracted from a custom local `.svg` icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomIconPath {
  pub d: String,
  pub paint: PathPaint,
}

/// Sanitized custom vector icon loaded from a team's local SVG directory (`--icon-dir` / `specdraw.toml`).
///
/// Normalized uniformly into SpecDraw's `24×24` viewBox and re-colored dynamically
/// across all 5 theme presets (`EditorialLight`, `EditorialDark`, `Blueprint`, `Academic`, `Sketch`).
#[derive(Debug, Clone, PartialEq)]
pub struct CustomIcon {
  pub id: String,
  pub label: String,
  /// Original `(min_x, min_y, width, height)` viewBox normalized into `0..=24` at render time.
  pub view_box: (f64, f64, f64, f64),
  pub paths: Vec<CustomIconPath>,
}

impl CustomIcon {
  /// Returns `(translate_x, translate_y, scale)` mapping `self.view_box` centered into `0..=24`.
  #[must_use]
  pub fn normalize_transform(&self) -> (f64, f64, f64) {
    let (vx, vy, vw, vh) = self.view_box;
    let max_dim = vw.max(vh).max(1e-3);
    let scale = 24.0 / max_dim;
    let tx = (24.0 - vw * scale) * 0.5 - vx * scale;
    let ty = (24.0 - vh * scale) * 0.5 - vy * scale;
    (tx, ty, scale)
  }
}

/// Registry of sanitized custom SVG icons loaded from a local directory.
///
/// Empty by default so WASM bundles incur zero extra binary size.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CustomIconRegistry {
  icons: BTreeMap<String, CustomIcon>,
}

impl CustomIconRegistry {
  /// Creates an empty registry.
  #[must_use]
  pub fn new() -> Self {
    Self::default()
  }

  /// Returns `true` when no custom icons are loaded.
  #[must_use]
  pub fn is_empty(&self) -> bool {
    self.icons.is_empty()
  }

  /// Returns the number of loaded custom icons.
  #[must_use]
  pub fn len(&self) -> usize {
    self.icons.len()
  }

  /// Looks up a custom icon by exact canonical lowercase identifier.
  #[must_use]
  pub fn get(&self, id: &str) -> Option<&CustomIcon> {
    self.icons.get(id)
  }

  /// Iterates all loaded custom icons in deterministic sorted ID order.
  pub fn iter(&self) -> impl Iterator<Item = &CustomIcon> {
    self.icons.values()
  }

  /// Parses, sanitizes, and inserts a single SVG icon under `id`.
  pub fn insert_svg(&mut self, id: &str, svg_source: &str) -> Result<&CustomIcon, String> {
    let icon = parse_svg_icon(id, svg_source)?;
    let key = icon.id.clone();
    self.icons.insert(key.clone(), icon);
    self
      .icons
      .get(&key)
      .ok_or_else(|| format!("internal icon registry error for '{key}'"))
  }

  /// Loads and sanitizes every `*.svg` file inside `dir` (fail-fast on security
  /// violations, malformed SVGs, or an empty/missing directory).
  #[cfg(not(target_arch = "wasm32"))]
  pub fn load_dir(dir: &Path) -> Result<Self, String> {
    if !dir.exists() {
      return Err(format!("icon directory '{}' does not exist", dir.display()));
    }
    if !dir.is_dir() {
      return Err(format!("icon path '{}' is not a directory", dir.display()));
    }
    let read_dir = fs::read_dir(dir)
      .map_err(|e| format!("failed reading icon directory '{}': {e}", dir.display()))?;
    let mut svg_paths = Vec::new();
    for entry in read_dir {
      let entry =
        entry.map_err(|e| format!("failed listing icon directory '{}': {e}", dir.display()))?;
      let path = entry.path();
      if path.is_file()
        && path
          .extension()
          .and_then(|e| e.to_str())
          .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
      {
        svg_paths.push(path);
      }
    }
    svg_paths.sort();

    if svg_paths.is_empty() {
      return Err(format!(
        "icon directory '{}' contains no .svg files",
        dir.display()
      ));
    }

    let mut reg = Self::new();
    for path in svg_paths {
      let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("invalid UTF-8 icon filename '{}'", path.display()))?;
      let raw = fs::read_to_string(&path)
        .map_err(|e| format!("failed reading icon '{}': {e}", path.display()))?;
      let icon = parse_svg_icon(stem, &raw)
        .map_err(|e| format!("invalid custom SVG icon '{}': {e}", path.display()))?;
      reg.icons.insert(icon.id.clone(), icon);
    }
    Ok(reg)
  }
}

/// Borrowed reference to either a built-in [`TechIcon`] or a loaded [`CustomIcon`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum IconRef<'a> {
  BuiltIn(&'static TechIcon),
  Custom(&'a CustomIcon),
}

impl<'a> IconRef<'a> {
  #[must_use]
  pub fn id(self) -> &'a str {
    match self {
      Self::BuiltIn(i) => i.id,
      Self::Custom(i) => i.id.as_str(),
    }
  }

  #[must_use]
  pub fn label(self) -> &'a str {
    match self {
      Self::BuiltIn(i) => i.label,
      Self::Custom(i) => i.label.as_str(),
    }
  }
}

/// Looks up `id` across custom loaded icons first, then built-in [`TECH_ICONS`].
#[must_use]
pub fn resolve_icon<'a>(id: &str, custom: &'a CustomIconRegistry) -> Option<IconRef<'a>> {
  if let Some(c) = custom.get(id) {
    return Some(IconRef::Custom(c));
  }
  lookup_icon(id).map(IconRef::BuiltIn)
}

/// Suggests the closest valid icon ID across both custom loaded icons and built-in icons.
#[must_use]
pub fn suggest_icon_with_custom(raw: &str, custom: &CustomIconRegistry) -> Option<String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return None;
  }
  let lowered = trimmed.to_ascii_lowercase().replace('-', "_");
  if custom.get(&lowered).is_some() {
    return Some(lowered);
  }
  if let Some(builtin) = suggest_icon(raw) {
    return Some(builtin.to_owned());
  }
  let custom_ids: Vec<&str> = custom.iter().map(|c| c.id.as_str()).collect();
  suggest_closest(&lowered, &custom_ids).map(ToOwned::to_owned)
}

/// Sanitizes and parses a local SVG icon file into pure `<path>` primitives normalized
/// for SpecDraw's `24×24` icon grid and 5-theme semantic palette.
///
/// Hard-rejects `<script>`, `<foreignObject>`, `<image>`, `<use>`, `<iframe>`, `<object>`,
/// `<embed>`, external URLs (`http://`, `https://`, `data:`, `javascript:`, `vbscript:`),
/// `href`/`xlink:href`, and inline event handlers (`on*=`).
pub fn parse_svg_icon(raw_id: &str, svg_source: &str) -> Result<CustomIcon, String> {
  if svg_source.len() > MAX_CUSTOM_ICON_BYTES {
    return Err(format!(
      "SVG exceeds maximum allowed size ({MAX_CUSTOM_ICON_BYTES} bytes)"
    ));
  }
  let id = normalize_custom_icon_id(raw_id)?;
  let lower = svg_source.to_ascii_lowercase();

  const FORBIDDEN_PATTERNS: &[(&str, &str)] = &[
    ("<script", "<script> elements are forbidden in custom icons"),
    (
      "</script",
      "<script> elements are forbidden in custom icons",
    ),
    (
      "<foreignobject",
      "<foreignObject> elements are forbidden in custom icons",
    ),
    ("<iframe", "<iframe> elements are forbidden in custom icons"),
    ("<object", "<object> elements are forbidden in custom icons"),
    ("<embed", "<embed> elements are forbidden in custom icons"),
    (
      "<image",
      "<image> elements are forbidden in custom icons (pure vector paths only)",
    ),
    (
      "<use",
      "<use> external/indirect references are forbidden in custom icons",
    ),
    (
      "javascript:",
      "javascript: URIs are forbidden in custom icons",
    ),
    ("vbscript:", "vbscript: URIs are forbidden in custom icons"),
    (
      "http://",
      "external http:// references are forbidden in custom icons",
    ),
    (
      "https://",
      "external https:// references are forbidden in custom icons",
    ),
    ("data:", "embedded data: URIs are forbidden in custom icons"),
    (
      "xlink:href",
      "xlink:href references are forbidden in custom icons",
    ),
  ];
  for &(needle, reason) in FORBIDDEN_PATTERNS {
    // Allow standard XML namespace declarations `xmlns="http://www.w3.org/2000/svg"` only.
    if needle == "http://" || needle == "https://" {
      if has_non_xmlns_url(&lower, needle) {
        return Err(reason.to_owned());
      }
      continue;
    }
    if lower.contains(needle) {
      return Err(reason.to_owned());
    }
  }
  if has_forbidden_href_or_event_handler(&lower) {
    return Err(
      "inline event handlers (on*=) and href attributes are forbidden in custom icons".to_owned(),
    );
  }

  let stripped = strip_xml_comments(svg_source);
  let tags = extract_svg_tags(&stripped);
  let Some(svg_root) = tags.iter().find(|(name, _)| name == "svg") else {
    return Err("missing root `<svg>` element".to_owned());
  };

  let view_box = parse_svg_viewbox(&svg_root.1)?;
  let root_fill = extract_attr(&svg_root.1, "fill");
  let root_stroke = extract_attr(&svg_root.1, "stroke");

  let mut paths = Vec::new();
  for (tag, attrs) in &tags {
    let elem_fill = extract_attr(attrs, "fill");
    let elem_stroke = extract_attr(attrs, "stroke");
    let paint = classify_svg_paint(
      elem_fill.as_deref().or(root_fill.as_deref()),
      elem_stroke.as_deref().or(root_stroke.as_deref()),
      tag == "line" || tag == "polyline",
    );

    match tag.as_str() {
      "path" => {
        if let Some(d_raw) = extract_attr(attrs, "d") {
          let d = sanitize_path_d(&d_raw)?;
          if !d.is_empty() {
            paths.push(CustomIconPath { d, paint });
          }
        }
      }
      "circle" => {
        let cx = parse_attr_f64(attrs, "cx").unwrap_or(0.0);
        let cy = parse_attr_f64(attrs, "cy").unwrap_or(0.0);
        if let Some(r) = parse_attr_f64(attrs, "r").filter(|&v| v > 0.0) {
          let d = format!(
            "M {:.3} {:.3} A {r:.3} {r:.3} 0 1 0 {:.3} {:.3} A {r:.3} {r:.3} 0 1 0 {:.3} {:.3} Z",
            cx - r,
            cy,
            cx + r,
            cy,
            cx - r,
            cy
          );
          paths.push(CustomIconPath { d, paint });
        }
      }
      "ellipse" => {
        let cx = parse_attr_f64(attrs, "cx").unwrap_or(0.0);
        let cy = parse_attr_f64(attrs, "cy").unwrap_or(0.0);
        if let (Some(rx), Some(ry)) = (
          parse_attr_f64(attrs, "rx").filter(|&v| v > 0.0),
          parse_attr_f64(attrs, "ry").filter(|&v| v > 0.0),
        ) {
          let d = format!(
            "M {:.3} {:.3} A {rx:.3} {ry:.3} 0 1 0 {:.3} {:.3} A {rx:.3} {ry:.3} 0 1 0 {:.3} {:.3} Z",
            cx - rx,
            cy,
            cx + rx,
            cy,
            cx - rx,
            cy
          );
          paths.push(CustomIconPath { d, paint });
        }
      }
      "rect" => {
        let x = parse_attr_f64(attrs, "x").unwrap_or(0.0);
        let y = parse_attr_f64(attrs, "y").unwrap_or(0.0);
        if let (Some(w), Some(h)) = (
          parse_attr_f64(attrs, "width").filter(|&v| v > 0.0),
          parse_attr_f64(attrs, "height").filter(|&v| v > 0.0),
        ) {
          let rx = parse_attr_f64(attrs, "rx")
            .or_else(|| parse_attr_f64(attrs, "ry"))
            .unwrap_or(0.0)
            .clamp(0.0, (w * 0.5).min(h * 0.5));
          let d = if rx > 0.05 {
            format!(
              "M {:.3} {:.3} H {:.3} Q {:.3} {:.3} {:.3} {:.3} V {:.3} Q {:.3} {:.3} {:.3} {:.3} H {:.3} Q {:.3} {:.3} {:.3} {:.3} V {:.3} Q {:.3} {:.3} {:.3} {:.3} Z",
              x + rx,
              y,
              x + w - rx,
              x + w,
              y,
              x + w,
              y + rx,
              y + h - rx,
              x + w,
              y + h,
              x + w - rx,
              y + h,
              x + rx,
              x,
              y + h,
              x,
              y + h - rx,
              y + rx,
              x,
              y,
              x + rx,
              y
            )
          } else {
            format!("M {x:.3} {y:.3} H {:.3} V {:.3} H {x:.3} Z", x + w, y + h)
          };
          paths.push(CustomIconPath { d, paint });
        }
      }
      "line" => {
        let x1 = parse_attr_f64(attrs, "x1").unwrap_or(0.0);
        let y1 = parse_attr_f64(attrs, "y1").unwrap_or(0.0);
        let x2 = parse_attr_f64(attrs, "x2").unwrap_or(0.0);
        let y2 = parse_attr_f64(attrs, "y2").unwrap_or(0.0);
        paths.push(CustomIconPath {
          d: format!("M {x1:.3} {y1:.3} L {x2:.3} {y2:.3}"),
          paint,
        });
      }
      "polyline" | "polygon" => {
        if let Some(pts_raw) = extract_attr(attrs, "points")
          && let Some(d) = points_to_path_d(&pts_raw, tag == "polygon")
        {
          paths.push(CustomIconPath { d, paint });
        }
      }
      _ => {}
    }
  }

  if paths.is_empty() {
    return Err(
      "SVG contains no extractable vector geometry (`<path>`, `<circle>`, `<rect>`, `<line>`, `<polyline>`, or `<polygon>`)"
        .to_owned(),
    );
  }

  let label = humanize_icon_label(&id);
  Ok(CustomIcon {
    id,
    label,
    view_box,
    paths,
  })
}

fn normalize_custom_icon_id(raw: &str) -> Result<String, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Err("icon identifier must not be empty".to_owned());
  }
  let mut out = String::with_capacity(trimmed.len());
  let mut prev_us = false;
  for ch in trimmed.chars() {
    if ch.is_ascii_alphanumeric() {
      out.push(ch.to_ascii_lowercase());
      prev_us = false;
    } else if (ch == '_' || ch == '-' || ch == ' ') && !prev_us && !out.is_empty() {
      out.push('_');
      prev_us = true;
    } else if ch != '_' && ch != '-' && ch != ' ' {
      return Err(format!(
        "icon filename stem '{raw}' contains unsupported character '{ch}' (use ASCII letters, digits, '-' or '_')"
      ));
    }
  }
  while out.ends_with('_') {
    out.pop();
  }
  if out.is_empty() {
    return Err(format!(
      "icon identifier '{raw}' normalized to empty string"
    ));
  }
  Ok(out)
}

fn humanize_icon_label(id: &str) -> String {
  id.split('_')
    .filter(|p| !p.is_empty())
    .map(|word| {
      let mut chars = word.chars();
      match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => String::new(),
      }
    })
    .collect::<Vec<_>>()
    .join(" ")
}

fn has_non_xmlns_url(lower_svg: &str, scheme: &str) -> bool {
  let mut search_from = 0usize;
  while let Some(rel) = lower_svg[search_from..].find(scheme) {
    let pos = search_from + rel;
    let before = &lower_svg[..pos];
    let is_xmlns = before
      .trim_end_matches(['"', '\'', ' ', '\t'])
      .trim_end_matches('=')
      .trim_end()
      .ends_with("xmlns")
      || before.rsplit_once('=').is_some_and(|(lhs, _)| {
        lhs
          .trim_end()
          .rsplit_once(char::is_whitespace)
          .is_some_and(|(_, attr)| attr.starts_with("xmlns:"))
      });
    if !is_xmlns {
      return true;
    }
    search_from = pos + scheme.len();
  }
  false
}

fn has_forbidden_href_or_event_handler(lower_svg: &str) -> bool {
  let bytes = lower_svg.as_bytes();
  let mut i = 0usize;
  while i < bytes.len() {
    if bytes[i] == b'<' {
      // Scan inside tag for `href=` or `on[a-z]+=` attributes.
      i += 1;
      let mut in_quote: Option<u8> = None;
      while i < bytes.len() && bytes[i] != b'>' {
        let b = bytes[i];
        if let Some(q) = in_quote {
          if b == q {
            in_quote = None;
          }
          i += 1;
          continue;
        }
        if b == b'"' || b == b'\'' {
          in_quote = Some(b);
          i += 1;
          continue;
        }
        let prev_is_ws = i > 0 && bytes[i - 1].is_ascii_whitespace();
        if prev_is_ws {
          let rem = &lower_svg[i..];
          if rem.starts_with("href") && rem["href".len()..].trim_start().starts_with('=') {
            return true;
          }
          if rem.starts_with("on") {
            let name_len = rem.bytes().take_while(|c| c.is_ascii_alphabetic()).count();
            if name_len >= 4 && rem[name_len..].trim_start().starts_with('=') {
              return true;
            }
          }
        }
        i += 1;
      }
    }
    i += 1;
  }
  false
}

fn strip_xml_comments(src: &str) -> String {
  let mut out = String::with_capacity(src.len());
  let mut rem = src;
  while let Some(start) = rem.find("<!--") {
    out.push_str(&rem[..start]);
    if let Some(end) = rem[start + 4..].find("-->") {
      rem = &rem[start + 4 + end + 3..];
    } else {
      return out;
    }
  }
  out.push_str(rem);
  out
}

fn extract_svg_tags(src: &str) -> Vec<(String, String)> {
  let bytes = src.as_bytes();
  let mut out = Vec::new();
  let mut i = 0usize;
  while i < bytes.len() {
    if bytes[i] != b'<' {
      i += 1;
      continue;
    }
    i += 1;
    if i >= bytes.len() || matches!(bytes[i], b'/' | b'?' | b'!') {
      while i < bytes.len() && bytes[i] != b'>' {
        i += 1;
      }
      i += 1;
      continue;
    }
    let name_start = i;
    while i < bytes.len()
      && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-' | b':'))
    {
      i += 1;
    }
    let tag_name = src[name_start..i].to_ascii_lowercase();
    let attrs_start = i;
    let mut in_quote: Option<u8> = None;
    while i < bytes.len() {
      let b = bytes[i];
      if let Some(q) = in_quote {
        if b == q {
          in_quote = None;
        }
        i += 1;
        continue;
      }
      if b == b'"' || b == b'\'' {
        in_quote = Some(b);
        i += 1;
        continue;
      }
      if b == b'>' {
        let attrs = src[attrs_start..i].trim_end_matches('/').trim().to_owned();
        out.push((tag_name, attrs));
        i += 1;
        break;
      }
      i += 1;
    }
  }
  out
}

fn extract_attr(attrs: &str, name: &str) -> Option<String> {
  let lower = attrs.to_ascii_lowercase();
  let target = name.to_ascii_lowercase();
  let bytes = lower.as_bytes();
  let mut i = 0usize;
  while i < bytes.len() {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
      i += 1;
    }
    let k_start = i;
    while i < bytes.len()
      && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'-' | b'_' | b':'))
    {
      i += 1;
    }
    let key = &lower[k_start..i];
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
      i += 1;
    }
    if i >= bytes.len() || bytes[i] != b'=' {
      continue;
    }
    i += 1;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
      i += 1;
    }
    if i >= bytes.len() {
      break;
    }
    let val = if bytes[i] == b'"' || bytes[i] == b'\'' {
      let quote = bytes[i];
      i += 1;
      let v_start = i;
      while i < bytes.len() && bytes[i] != quote {
        i += 1;
      }
      let slice = &attrs[v_start..i];
      if i < bytes.len() {
        i += 1;
      }
      slice
    } else {
      let v_start = i;
      while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
        i += 1;
      }
      &attrs[v_start..i]
    };
    if key == target {
      return Some(val.trim().to_owned());
    }
  }
  None
}

fn parse_attr_f64(attrs: &str, name: &str) -> Option<f64> {
  let raw = extract_attr(attrs, name)?;
  let cleaned = raw
    .trim()
    .trim_end_matches("px")
    .trim_end_matches("pt")
    .trim();
  cleaned.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn parse_svg_viewbox(attrs: &str) -> Result<(f64, f64, f64, f64), String> {
  if let Some(vb_raw) = extract_attr(attrs, "viewBox") {
    let nums: Vec<f64> = vb_raw
      .split(|c: char| c.is_ascii_whitespace() || c == ',')
      .filter(|s| !s.is_empty())
      .map(str::parse::<f64>)
      .collect::<Result<Vec<_>, _>>()
      .map_err(|_| format!("invalid SVG viewBox '{vb_raw}'"))?;
    if nums.len() != 4 || nums.iter().any(|v| !v.is_finite()) || nums[2] <= 0.0 || nums[3] <= 0.0 {
      return Err(format!(
        "SVG viewBox '{vb_raw}' must have 4 finite numbers with width > 0 and height > 0"
      ));
    }
    return Ok((nums[0], nums[1], nums[2], nums[3]));
  }
  if let (Some(w), Some(h)) = (
    parse_attr_f64(attrs, "width"),
    parse_attr_f64(attrs, "height"),
  ) && w > 0.0
    && h > 0.0
  {
    return Ok((0.0, 0.0, w, h));
  }
  Ok((0.0, 0.0, 24.0, 24.0))
}

fn classify_svg_paint(
  fill_attr: Option<&str>,
  stroke_attr: Option<&str>,
  stroke_default: bool,
) -> PathPaint {
  let has_fill = fill_attr
    .map(|s| !s.trim().is_empty() && !s.trim().eq_ignore_ascii_case("none"))
    .unwrap_or(!stroke_default);
  let has_stroke = stroke_attr
    .map(|s| !s.trim().is_empty() && !s.trim().eq_ignore_ascii_case("none"))
    .unwrap_or(stroke_default);
  match (has_fill, has_stroke) {
    (false, true) => PathPaint::Stroke,
    (true, true) => PathPaint::SoftFillStroke,
    (true, false) => PathPaint::Fill,
    (false, false) => PathPaint::Stroke,
  }
}

fn sanitize_path_d(raw: &str) -> Result<String, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Ok(String::new());
  }
  for ch in trimmed.chars() {
    let ok = ch.is_ascii_digit()
      || matches!(
        ch,
        'M'
          | 'm'
          | 'L'
          | 'l'
          | 'H'
          | 'h'
          | 'V'
          | 'v'
          | 'C'
          | 'c'
          | 'S'
          | 's'
          | 'Q'
          | 'q'
          | 'T'
          | 't'
          | 'A'
          | 'a'
          | 'Z'
          | 'z'
          | 'e'
          | 'E'
          | '.'
          | ','
          | '-'
          | '+'
          | ' '
          | '\t'
          | '\n'
          | '\r'
      );
    if !ok {
      return Err(format!(
        "disallowed character '{ch}' in SVG path `d` attribute"
      ));
    }
  }
  Ok(trimmed.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn points_to_path_d(raw: &str, close: bool) -> Option<String> {
  let nums: Vec<f64> = raw
    .split(|c: char| c.is_ascii_whitespace() || c == ',')
    .filter(|s| !s.is_empty())
    .map(|s| s.parse::<f64>().ok().filter(|v| v.is_finite()))
    .collect::<Option<Vec<_>>>()?;
  if nums.len() < 4 || nums.len() % 2 != 0 {
    return None;
  }
  let mut d = format!("M {:.3} {:.3}", nums[0], nums[1]);
  for &[x, y] in nums[2..].as_chunks::<2>().0 {
    d.push_str(&format!(" L {x:.3} {y:.3}"));
  }
  if close {
    d.push_str(" Z");
  }
  Some(d)
}

/// Renders either a built-in or custom icon inside a rounded medallion badge.
pub(crate) fn render_icon_ref_medallion(
  canvas: &mut SvgCanvas,
  icon: IconRef<'_>,
  cx: f64,
  cy: f64,
  badge_size: f64,
  icon_size: f64,
  pal: &TonePalette,
) {
  match icon {
    IconRef::BuiltIn(b) => render_icon_medallion(canvas, b, cx, cy, badge_size, icon_size, pal),
    IconRef::Custom(c) => {
      let bx = cx - badge_size * 0.5;
      let by = cy - badge_size * 0.5;
      let rx = (badge_size * 0.27).clamp(5.0, 8.0);
      let ix = cx - icon_size * 0.5;
      let iy = cy - icon_size * 0.5;
      let scale = icon_size / 24.0;
      let (tx, ty, norm_s) = c.normalize_transform();

      let mut out = String::with_capacity(512);
      out.push_str(&format!(
        r#"      <g data-icon="{id}">
        <rect x="{bx:.1}" y="{by:.1}" width="{badge_size:.1}" height="{badge_size:.1}" rx="{rx:.1}" fill="{hbg}" stroke="{bd}" stroke-width="0.95"/>
        <g transform="translate({ix:.2} {iy:.2}) scale({scale:.4}) translate({tx:.3} {ty:.3}) scale({norm_s:.4})">
"#,
        id = c.id,
        hbg = pal.header_bg,
        bd = pal.border,
      ));
      append_custom_icon_paths(&mut out, c, norm_s, &pal.accent, &pal.fill, "          ");
      out.push_str("        </g>\n      </g>\n");
      canvas.push_raw(&out);
    }
  }
}

/// Renders either a built-in or custom unframed compact icon centered at `(cx, cy)`.
pub(crate) fn render_icon_ref_inline(
  canvas: &mut SvgCanvas,
  icon: IconRef<'_>,
  cx: f64,
  cy: f64,
  icon_size: f64,
  pal: &TonePalette,
) {
  match icon {
    IconRef::BuiltIn(b) => render_icon_inline(canvas, b, cx, cy, icon_size, pal),
    IconRef::Custom(c) => {
      let ix = cx - icon_size * 0.5;
      let iy = cy - icon_size * 0.5;
      let scale = icon_size / 24.0;
      let (tx, ty, norm_s) = c.normalize_transform();
      let mut out = String::with_capacity(384);
      out.push_str(&format!(
        r#"      <g data-icon="{id}" transform="translate({ix:.2} {iy:.2}) scale({scale:.4}) translate({tx:.3} {ty:.3}) scale({norm_s:.4})">
"#,
        id = c.id,
      ));
      append_custom_icon_paths(&mut out, c, norm_s, &pal.accent, &pal.fill, "        ");
      out.push_str("      </g>\n");
      canvas.push_raw(&out);
    }
  }
}

fn append_custom_icon_paths(
  out: &mut String,
  icon: &CustomIcon,
  norm_scale: f64,
  accent: &str,
  soft_fill: &str,
  indent: &str,
) {
  let inv = 1.0 / norm_scale.max(1e-3);
  let sw_main = 1.8 * inv;
  let sw_thin = 1.35 * inv;
  let sw_soft = 1.6 * inv;
  for p in &icon.paths {
    match p.paint {
      PathPaint::Stroke => {
        out.push_str(&format!(
          r#"{indent}<path d="{d}" fill="none" stroke="{accent}" stroke-width="{sw_main:.3}" stroke-linecap="round" stroke-linejoin="round"/>"#,
          d = p.d,
        ));
      }
      PathPaint::StrokeThin => {
        out.push_str(&format!(
          r#"{indent}<path d="{d}" fill="none" stroke="{accent}" stroke-width="{sw_thin:.3}" stroke-linecap="round" stroke-linejoin="round"/>"#,
          d = p.d,
        ));
      }
      PathPaint::Fill => {
        out.push_str(&format!(
          r#"{indent}<path d="{d}" fill="{accent}"/>"#,
          d = p.d,
        ));
      }
      PathPaint::SoftFillStroke => {
        out.push_str(&format!(
          r#"{indent}<path d="{d}" fill="{soft_fill}" stroke="{accent}" stroke-width="{sw_soft:.3}" stroke-linecap="round" stroke-linejoin="round"/>"#,
          d = p.d,
        ));
      }
    }
    out.push('\n');
  }
}

/// Looks up a built-in [`TechIcon`] by exact canonical lowercase identifier.
#[must_use]
pub fn lookup_icon(id: &str) -> Option<&'static TechIcon> {
  TECH_ICONS.iter().find(|icon| icon.id == id)
}

/// Suggests the closest canonical built-in icon identifier for a misspelled or
/// aliased input (e.g. `"postgresql"` -> `"postgres"`, `"k8s"` -> `"kubernetes"`,
/// `"rost"` -> `"rust"`).
#[must_use]
pub fn suggest_icon(raw: &str) -> Option<&'static str> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return None;
  }
  let lowered = trimmed.to_ascii_lowercase().replace('-', "_");
  if let Some(exact) = TECH_ICON_IDS.iter().find(|&&id| id == lowered) {
    return Some(exact);
  }
  if let Some(&(_, canonical)) = ICON_ALIAS_MAP.iter().find(|&&(alias, _)| alias == lowered) {
    return Some(canonical);
  }
  suggest_closest(&lowered, TECH_ICON_IDS)
}

/// Renders a theme-adaptive rounded medallion badge with a centered pure-SVG `<path>`
/// tech-stack icon onto `canvas`.
///
/// The medallion is centered at `(cx, cy)` with outer box `badge_size × badge_size`
/// and inner 24×24 icon scaled cleanly to `icon_size × icon_size`.
pub(crate) fn render_icon_medallion(
  canvas: &mut SvgCanvas,
  icon: &TechIcon,
  cx: f64,
  cy: f64,
  badge_size: f64,
  icon_size: f64,
  pal: &TonePalette,
) {
  let bx = cx - badge_size * 0.5;
  let by = cy - badge_size * 0.5;
  let rx = (badge_size * 0.27).clamp(5.0, 8.0);
  let ix = cx - icon_size * 0.5;
  let iy = cy - icon_size * 0.5;
  let scale = icon_size / 24.0;

  let mut out = String::with_capacity(512);
  out.push_str(&format!(
    r#"      <g data-icon="{id}">
        <rect x="{bx:.1}" y="{by:.1}" width="{badge_size:.1}" height="{badge_size:.1}" rx="{rx:.1}" fill="{hbg}" stroke="{bd}" stroke-width="0.95"/>
        <g transform="translate({ix:.2} {iy:.2}) scale({scale:.4})">
"#,
    id = icon.id,
    hbg = pal.header_bg,
    bd = pal.border,
  ));
  append_icon_paths(&mut out, icon, &pal.accent, &pal.fill, "          ");
  out.push_str("        </g>\n      </g>\n");
  canvas.push_raw(&out);
}

/// Renders an unframed compact icon (used on `arch` container headers) centered at `(cx, cy)`.
pub(crate) fn render_icon_inline(
  canvas: &mut SvgCanvas,
  icon: &TechIcon,
  cx: f64,
  cy: f64,
  icon_size: f64,
  pal: &TonePalette,
) {
  let ix = cx - icon_size * 0.5;
  let iy = cy - icon_size * 0.5;
  let scale = icon_size / 24.0;
  let mut out = String::with_capacity(384);
  out.push_str(&format!(
    r#"      <g data-icon="{id}" transform="translate({ix:.2} {iy:.2}) scale({scale:.4})">
"#,
    id = icon.id,
  ));
  append_icon_paths(&mut out, icon, &pal.accent, &pal.fill, "        ");
  out.push_str("      </g>\n");
  canvas.push_raw(&out);
}

fn append_icon_paths(
  out: &mut String,
  icon: &TechIcon,
  accent: &str,
  soft_fill: &str,
  indent: &str,
) {
  for p in icon.paths {
    match p.paint {
      PathPaint::Stroke => {
        out.push_str(&format!(
          r#"{indent}<path d="{d}" fill="none" stroke="{accent}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
          d = p.d,
        ));
      }
      PathPaint::StrokeThin => {
        out.push_str(&format!(
          r#"{indent}<path d="{d}" fill="none" stroke="{accent}" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#,
          d = p.d,
        ));
      }
      PathPaint::Fill => {
        out.push_str(&format!(
          r#"{indent}<path d="{d}" fill="{accent}"/>"#,
          d = p.d,
        ));
      }
      PathPaint::SoftFillStroke => {
        out.push_str(&format!(
          r#"{indent}<path d="{d}" fill="{soft_fill}" stroke="{accent}" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>"#,
          d = p.d,
        ));
      }
    }
    out.push('\n');
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::collections::HashSet;

  #[test]
  fn catalog_has_unique_canonical_ids_in_sync_with_list() {
    assert_eq!(TECH_ICONS.len(), TECH_ICON_IDS.len());
    assert!(TECH_ICONS.len() >= 30, "expected >= 30 built-in tech icons");
    let mut seen = HashSet::new();
    for (icon, &listed) in TECH_ICONS.iter().zip(TECH_ICON_IDS.iter()) {
      assert_eq!(icon.id, listed);
      assert!(seen.insert(icon.id), "duplicate icon id: {}", icon.id);
      assert!(
        icon
          .id
          .bytes()
          .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
        "icon id must be lowercase snake_case: {}",
        icon.id
      );
      assert!(!icon.paths.is_empty(), "icon {} has no paths", icon.id);
      for p in icon.paths {
        assert!(!p.d.trim().is_empty(), "icon {} has empty path", icon.id);
        assert!(
          !p.d.contains('<') && !p.d.contains('"'),
          "icon {} path contains unsafe XML chars",
          icon.id
        );
      }
      assert_eq!(lookup_icon(icon.id), Some(icon));
    }
  }

  #[test]
  fn suggest_icon_resolves_aliases_case_and_typos() {
    assert_eq!(suggest_icon("Postgres"), Some("postgres"));
    assert_eq!(suggest_icon("postgresql"), Some("postgres"));
    assert_eq!(suggest_icon("k8s"), Some("kubernetes"));
    assert_eq!(suggest_icon("openai"), Some("llm"));
    assert_eq!(suggest_icon("rost"), Some("rust"));
    assert_eq!(suggest_icon("kubernets"), Some("kubernetes"));
    assert_eq!(suggest_icon("grcp"), Some("grpc"));
    assert_eq!(suggest_icon("completely_unrelated_xyz_999"), None);
  }

  #[cfg(feature = "bundled-fonts")]
  #[test]
  fn all_33_icons_render_zero_lint_across_arch_flow_c4_and_five_themes() {
    use crate::ir::{Document, ThemePreset};
    use crate::render::Engine;

    // 1. Arch diagram showcasing all 33 built-in icons (grouped into balanced 12-col layers).
    let mut arch_yaml = String::from(
      "version: \"0.1\"\nmeta:\n  slug: \"all-tech-icons\"\n  title: \"SpecDraw Built-in Tech Icon Catalog\"\ncanvas:\n  width: 1440\ndiagram:\n  kind: \"arch\"\n  layers:\n",
    );
    let tones = ["blue", "purple", "teal", "green", "amber", "slate"];
    let chunks: Vec<&[TechIcon]> = TECH_ICONS.chunks(6).collect();
    for (li, chunk) in chunks.iter().enumerate() {
      let tone = tones[li % tones.len()];
      arch_yaml.push_str(&format!(
        "    - id: \"l{li}\"\n      name: \"Group {}\"\n      tone: \"{tone}\"\n      nodes:\n",
        li + 1
      ));
      for icon in *chunk {
        arch_yaml.push_str(&format!(
          "        - {{ id: \"ic_{}\", title: \"{}\", subtitle: \"`{}`\", icon: \"{}\" }}\n",
          icon.id, icon.label, icon.id, icon.id
        ));
      }
    }
    arch_yaml.push_str("  edges:\n");
    for idx in 0..TECH_ICONS.len().saturating_sub(1) {
      if idx % 6 == 0 && idx + 6 < TECH_ICONS.len() {
        arch_yaml.push_str(&format!(
          "    - {{ from: \"ic_{}\", to: \"ic_{}\", kind: \"main\" }}\n",
          TECH_ICONS[idx].id,
          TECH_ICONS[idx + 6].id
        ));
      }
    }

    let mut doc_arch = Document::from_yaml(&arch_yaml).expect("parse 33-icon arch");
    assert!(doc_arch.validate().ok);
    let mut engine = Engine::bundled();
    for preset in ThemePreset::ALL {
      doc_arch.theme.preset = preset;
      let rendered = engine.render(&doc_arch).expect("render 33-icon arch");
      assert!(
        rendered.report.ok,
        "33-icon arch failed under {:?}: {:?}",
        preset, rendered.report.diagnostics
      );
      assert!(!rendered.svg.contains("<foreignObject"));
      for icon in TECH_ICONS {
        assert!(
          rendered
            .svg
            .contains(&format!(r#"data-icon="{}""#, icon.id)),
          "missing rendered icon {} under {:?}",
          icon.id,
          preset
        );
      }
    }

    // 2. Flowchart + C4 showcase across all 5 themes with 0 errors and 0 warnings.
    let flow_yaml = r#"
version: "0.1"
meta:
  slug: "flow-icons"
  title: "AI Inference Request Flow"
diagram:
  kind: "flowchart"
  direction: "tb"
  nodes:
    - { id: "cli", label: "Web Client", shape: "user", icon: "browser" }
    - { id: "gw", label: "Envoy Edge", shape: "gateway", icon: "envoy" }
    - { id: "hit", label: "Cache Hit?", shape: "decision", icon: "redis" }
    - { id: "cache", label: "Redis Cache", shape: "cache", icon: "redis" }
    - { id: "llm", label: "LLM Router", shape: "process", icon: "llm" }
    - { id: "vec", label: "Vector DB", shape: "database", icon: "vector" }
  edges:
    - { from: "cli", to: "gw", kind: "main", label: "HTTPS" }
    - { from: "gw", to: "hit", kind: "main" }
    - { from: "hit", to: "cache", kind: "main", label: "Hit" }
    - { from: "hit", to: "llm", label: "Miss" }
    - { from: "llm", to: "vec", kind: "dashed", label: "Top-K" }
"#;
    let mut doc_flow = Document::from_yaml(flow_yaml).expect("parse flow icons");
    for preset in ThemePreset::ALL {
      doc_flow.theme.preset = preset;
      let rendered = engine.render(&doc_flow).expect("render flow icons");
      assert!(
        rendered.report.ok && rendered.report.warning_count == 0,
        "flow icons failed under {:?}: {:?}",
        preset,
        rendered.report.diagnostics
      );
      assert!(rendered.svg.contains(r#"data-icon="browser""#));
      assert!(rendered.svg.contains(r#"data-icon="envoy""#));
      assert!(rendered.svg.contains(r#"data-icon="llm""#));
      assert!(rendered.svg.contains(r#"data-icon="vector""#));
    }

    let c4_yaml = r#"
version: "0.1"
meta:
  slug: "c4-icons"
  title: "Cloud-Native AI Platform (C4)"
diagram:
  kind: "c4"
  level: "container"
  direction: "tb"
  boundaries:
    - { id: "b_k8s", title: "Kubernetes Cluster", kind: "system", tone: "blue" }
  elements:
    - { id: "dev", name: "Developer CLI", kind: "person", icon: "terminal", description: "Triggers workflows" }
    - { id: "api", name: "API Gateway", kind: "container", icon: "rust", technology: "Rust / Axum", boundary: "b_k8s", tone: "blue" }
    - { id: "agent", name: "Agent Runtime", kind: "container", icon: "agent", technology: "Python / MCP", boundary: "b_k8s", tone: "teal" }
    - { id: "mq", name: "Event Bus", kind: "queue", icon: "kafka", technology: "Kafka", boundary: "b_k8s", tone: "amber" }
    - { id: "db", name: "State Store", kind: "database", icon: "postgres", technology: "PostgreSQL 16", boundary: "b_k8s", tone: "purple" }
  relations:
    - { from: "dev", to: "api", label: "Invoke", technology: "gRPC", kind: "main" }
    - { from: "api", to: "agent", label: "Dispatch", technology: "HTTP/2", kind: "main" }
    - { from: "agent", to: "mq", label: "Emit", technology: "Kafka" }
    - { from: "agent", to: "db", label: "Persist", technology: "SQL" }
"#;
    let mut doc_c4 = Document::from_yaml(c4_yaml).expect("parse c4 icons");
    for preset in ThemePreset::ALL {
      doc_c4.theme.preset = preset;
      let rendered = engine.render(&doc_c4).expect("render c4 icons");
      assert!(
        rendered.report.ok && rendered.report.warning_count == 0,
        "c4 icons failed under {:?}: {:?}",
        preset,
        rendered.report.diagnostics
      );
      for id in ["terminal", "rust", "agent", "kafka", "postgres"] {
        assert!(rendered.svg.contains(&format!(r#"data-icon="{id}""#)));
      }
      #[cfg(feature = "export-raster")]
      {
        let png = engine.export_png(&rendered, 2.0).expect("export 2x png");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
      }
    }
  }

  #[test]
  fn custom_svg_icon_sanitizer_accepts_clean_svgs_and_rejects_unsafe_payloads() {
    // 1. Clean Lucide-style stroke SVG (viewBox 0 0 24 24) + basic shapes + non-24 viewBox.
    let stroke_svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor"><path d="M4 12h16M12 4v16"/><circle cx="12" cy="12" r="8"/></svg>"#;
    let parsed = parse_svg_icon("acme-pay", stroke_svg).expect("parse clean stroke svg");
    assert_eq!(parsed.id, "acme_pay");
    assert_eq!(parsed.label, "Acme Pay");
    assert_eq!(parsed.view_box, (0.0, 0.0, 24.0, 24.0));
    assert_eq!(parsed.paths.len(), 2);
    assert_eq!(parsed.paths[0].paint, PathPaint::Stroke);

    // Non-square / 100×100 viewBox normalizes centered into 24×24.
    let big_svg = r##"<svg viewBox="0 0 100 50"><rect x="10" y="5" width="80" height="40" rx="8" fill="#000"/></svg>"##;
    let parsed_big = parse_svg_icon("brand_box", big_svg).expect("parse 100x50 svg");
    let (tx, ty, scale) = parsed_big.normalize_transform();
    assert!((scale - 0.24).abs() < 1e-4);
    assert!(tx.abs() < 1e-4);
    assert!((ty - 6.0).abs() < 1e-4);

    // 2. Hard security rejections (script, foreignObject, onload, external href/image/use/URL).
    let malicious = [
      r#"<svg viewBox="0 0 24 24"><script>alert(1)</script><path d="M0 0h24"/></svg>"#,
      r#"<svg viewBox="0 0 24 24"><foreignObject><div>x</div></foreignObject><path d="M0 0h24"/></svg>"#,
      r#"<svg viewBox="0 0 24 24" onload="evil()"><path d="M0 0h24"/></svg>"#,
      r#"<svg viewBox="0 0 24 24"><image href="https://evil.example/x.png"/></svg>"#,
      r#"<svg viewBox="0 0 24 24"><use xlink:href="https://evil.example/sprite.svg#a"/></svg>"#,
      r#"<svg viewBox="0 0 24 24"><path d="M0 0h24" onclick="alert(1)"/></svg>"#,
      r#"<svg viewBox="0 0 24 24"><path d="M0 0; alert(1)"/></svg>"#,
      r#"<svg viewBox="0 0 24 24"></svg>"#,
    ];
    for bad in malicious {
      assert!(
        parse_svg_icon("bad_icon", bad).is_err(),
        "malicious or empty SVG must be rejected: {bad}"
      );
    }
  }

  #[cfg(all(feature = "bundled-fonts", not(target_arch = "wasm32")))]
  #[test]
  fn custom_icon_directory_renders_across_all_five_themes_with_zero_lint() {
    use crate::ir::{Document, ThemePreset};
    use crate::render::Engine;

    let unique = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map(|d| d.as_nanos())
      .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("specdraw-custom-icons-{unique}"));
    fs::create_dir_all(&dir).expect("mkdir icons");
    fs::write(
      dir.join("acme-vault.svg"),
      r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" fill="none" stroke="currentColor"><rect x="4" y="6" width="24" height="20" rx="4"/><circle cx="16" cy="16" r="4"/></svg>"#,
    )
    .expect("write custom icon");

    let mut engine = Engine::bundled()
      .with_icon_dir(&dir)
      .expect("load custom icon dir");
    assert_eq!(engine.icons().len(), 1);
    assert!(engine.icons().get("acme_vault").is_some());

    let yaml = r#"
version: "0.1"
meta:
  slug: "custom-icon-demo"
  title: "Private Team Architecture"
canvas:
  width: 880
diagram:
  kind: "arch"
  layers:
    - id: "edge"
      name: "API Layer"
      tone: "blue"
      nodes:
        - { id: "api", title: "Rust Gateway", icon: "rust" }
    - id: "core"
      name: "Core Platform"
      tone: "purple"
      nodes:
        - { id: "vault", title: "Acme Vault", subtitle: "Custom Team Icon", icon: "acme_vault" }
  edges:
    - { from: "api", to: "vault", kind: "main", label: "KMS" }
"#;
    let mut doc = Document::from_yaml(yaml).expect("parse doc");
    // Without custom icons loaded, default validation must reject unknown `acme_vault`.
    assert!(!doc.validate().ok);
    // With custom icon dir loaded on Engine, validation & all 5 themes must pass cleanly.
    assert!(engine.validate(&doc).ok);
    for preset in ThemePreset::ALL {
      doc.theme.preset = preset;
      let rendered = engine.render(&doc).expect("render with custom icon");
      assert!(
        rendered.report.ok && rendered.report.warning_count == 0,
        "custom icon failed under {:?}: {:?}",
        preset,
        rendered.report.diagnostics
      );
      assert!(rendered.svg.contains(r#"data-icon="acme_vault""#));
      assert!(!rendered.svg.contains("<foreignObject"));
    }

    let _ = fs::remove_dir_all(&dir);
  }
}
