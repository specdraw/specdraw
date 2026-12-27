//! Built-in pure-SVG `<path>` tech-stack vector icon library.
//!
//! Every icon is authored strictly as standard SVG `<path>` primitives on a
//! `24×24` viewBox — zero `<foreignObject>`, zero external images, zero `<text>`
//! glyphs — guaranteeing 100% deterministic parity across browsers, `WKWebView`,
//! `resvg` PNG, and `svg2pdf` PDF across all 5 themes and 8 semantic `Tone` palettes.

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
pub fn render_icon_medallion(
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
pub fn render_icon_inline(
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
}
