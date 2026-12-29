//! Core 2D geometric primitives shared by layout engines, orthogonal routing,
//! geometric linting, and SVG rendering.

use crate::ir::Side;

/// Canonical 8px routing and layout alignment grid.
pub const GRID_STEP: f64 = 8.0;

/// 2D point in SVG canvas pixel coordinates.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
  pub x: f64,
  pub y: f64,
}

impl Point {
  #[must_use]
  pub const fn new(x: f64, y: f64) -> Self {
    Self { x, y }
  }

  /// Snaps both coordinates to the nearest multiple of `step`.
  #[must_use]
  pub fn snap(self, step: f64) -> Self {
    Self {
      x: (self.x / step).round() * step,
      y: (self.y / step).round() * step,
    }
  }

  /// Manhattan distance between two points.
  #[must_use]
  pub fn manhattan(self, other: Self) -> f64 {
    (self.x - other.x).abs() + (self.y - other.y).abs()
  }

  /// Euclidean distance between two points.
  #[must_use]
  pub fn distance(self, other: Self) -> f64 {
    (self.x - other.x).hypot(self.y - other.y)
  }
}

/// Axis-aligned bounding box in SVG canvas pixel coordinates.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
  pub x: f64,
  pub y: f64,
  pub w: f64,
  pub h: f64,
}

impl Rect {
  #[must_use]
  pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
    Self { x, y, w, h }
  }

  #[must_use]
  pub fn right(&self) -> f64 {
    self.x + self.w
  }

  #[must_use]
  pub fn bottom(&self) -> f64 {
    self.y + self.h
  }

  #[must_use]
  pub fn center_x(&self) -> f64 {
    self.x + self.w * 0.5
  }

  #[must_use]
  pub fn center_y(&self) -> f64 {
    self.y + self.h * 0.5
  }

  #[must_use]
  pub fn center(&self) -> Point {
    Point::new(self.center_x(), self.center_y())
  }

  /// Expands (or shrinks if negative) all 4 edges by `pad` pixels.
  #[must_use]
  pub fn inflate(&self, pad: f64) -> Self {
    Self {
      x: self.x - pad,
      y: self.y - pad,
      w: (self.w + pad * 2.0).max(0.0),
      h: (self.h + pad * 2.0).max(0.0),
    }
  }

  /// Returns `true` if `self` and `other` have strictly overlapping interiors.
  #[must_use]
  pub fn intersects(&self, other: &Self) -> bool {
    const EPS: f64 = 1e-6;
    self.x + EPS < other.right()
      && self.right() > other.x + EPS
      && self.y + EPS < other.bottom()
      && self.bottom() > other.y + EPS
  }

  /// Returns `true` if `self` and `other` overlap or come closer than `min_gap` px.
  #[must_use]
  pub fn intersects_with_gap(&self, other: &Self, min_gap: f64) -> bool {
    self
      .inflate(min_gap * 0.5)
      .intersects(&other.inflate(min_gap * 0.5))
  }

  /// Returns `true` if `inner` lies completely inside `self` (with `0.5px` tolerance).
  #[must_use]
  pub fn contains_rect(&self, inner: &Self) -> bool {
    const TOL: f64 = 0.5;
    inner.x >= self.x - TOL
      && inner.y >= self.y - TOL
      && inner.right() <= self.right() + TOL
      && inner.bottom() <= self.bottom() + TOL
  }

  /// Returns `true` if point `p` lies inside or on the boundary of `self`.
  #[must_use]
  pub fn contains_point(&self, p: Point) -> bool {
    p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
  }

  /// Returns the point along `side` parameterized by `t` in `0.0..=1.0`.
  #[must_use]
  pub fn side_point(&self, side: Side, t: f64) -> Point {
    let t = t.clamp(0.0, 1.0);
    match side {
      Side::Top => Point::new(self.x + self.w * t, self.y),
      Side::Bottom => Point::new(self.x + self.w * t, self.bottom()),
      Side::Left => Point::new(self.x, self.y + self.h * t),
      Side::Right => Point::new(self.right(), self.y + self.h * t),
    }
  }

  /// Computes the tight union bounding box of a non-empty slice of rectangles.
  #[must_use]
  pub fn union_all(rects: &[Self]) -> Option<Self> {
    let first = rects.first()?;
    let mut min_x = first.x;
    let mut min_y = first.y;
    let mut max_x = first.right();
    let mut max_y = first.bottom();
    for r in &rects[1..] {
      min_x = min_x.min(r.x);
      min_y = min_y.min(r.y);
      max_x = max_x.max(r.right());
      max_y = max_y.max(r.bottom());
    }
    Some(Self::new(min_x, min_y, max_x - min_x, max_y - min_y))
  }
}

/// Snaps a scalar coordinate to the canonical 8px grid.
#[must_use]
pub fn snap_to_grid(v: f64) -> f64 {
  (v / GRID_STEP).round() * GRID_STEP
}

/// Returns `true` if segment `a -> b` penetrates the interior of `rect` shrunk by `margin`.
///
/// Uses Liang-Barsky clipping so segments merely touching a border do not trigger false
/// positives while any segment slicing through the box interior returns `true`.
#[must_use]
pub(crate) fn segment_intersects_rect_interior(
  a: Point,
  b: Point,
  rect: Rect,
  margin: f64,
) -> bool {
  let shrunk = rect.inflate(-margin);
  if shrunk.w <= 0.5 || shrunk.h <= 0.5 {
    return false;
  }

  let dx = b.x - a.x;
  let dy = b.y - a.y;
  let mut t0 = 0.0_f64;
  let mut t1 = 1.0_f64;

  let checks = [
    (-dx, a.x - shrunk.x),
    (dx, shrunk.right() - a.x),
    (-dy, a.y - shrunk.y),
    (dy, shrunk.bottom() - a.y),
  ];

  for (p, q) in checks {
    if p.abs() < 1e-9 {
      if q <= 0.0 {
        return false;
      }
    } else {
      let r = q / p;
      if p < 0.0 {
        if r > t1 {
          return false;
        }
        if r > t0 {
          t0 = r;
        }
      } else {
        if r < t0 {
          return false;
        }
        if r < t1 {
          t1 = r;
        }
      }
    }
  }

  t1 > t0 + 1e-6
}

/// Returns the exact crossing point if one segment is horizontal and the other is vertical
/// and they cross strictly inside both segment spans (excluding shared endpoints).
#[must_use]
pub(crate) fn proper_orthogonal_crossing(
  a1: Point,
  a2: Point,
  b1: Point,
  b2: Point,
) -> Option<Point> {
  const EPS: f64 = 1.0;
  let a_horiz = (a1.y - a2.y).abs() < 0.5 && (a1.x - a2.x).abs() > EPS;
  let a_vert = (a1.x - a2.x).abs() < 0.5 && (a1.y - a2.y).abs() > EPS;
  let b_horiz = (b1.y - b2.y).abs() < 0.5 && (b1.x - b2.x).abs() > EPS;
  let b_vert = (b1.x - b2.x).abs() < 0.5 && (b1.y - b2.y).abs() > EPS;

  let (h1, h2, v1, v2) = if a_horiz && b_vert {
    (a1, a2, b1, b2)
  } else if a_vert && b_horiz {
    (b1, b2, a1, a2)
  } else {
    return None;
  };

  let hx_min = h1.x.min(h2.x);
  let hx_max = h1.x.max(h2.x);
  let hy = (h1.y + h2.y) * 0.5;

  let vx = (v1.x + v2.x) * 0.5;
  let vy_min = v1.y.min(v2.y);
  let vy_max = v1.y.max(v2.y);

  if vx > hx_min + EPS && vx < hx_max - EPS && hy > vy_min + EPS && hy < vy_max - EPS {
    Some(Point::new(vx, hy))
  } else {
    None
  }
}

/// General strict segment intersection test (excludes shared endpoints and collinear touches).
#[must_use]
pub(crate) fn segments_properly_cross(a1: Point, a2: Point, b1: Point, b2: Point) -> bool {
  const EPS: f64 = 1e-4;
  if a1.distance(b1) < 1.0
    || a1.distance(b2) < 1.0
    || a2.distance(b1) < 1.0
    || a2.distance(b2) < 1.0
  {
    return false;
  }
  let cross = |o: Point, u: Point, v: Point| (u.x - o.x) * (v.y - o.y) - (u.y - o.y) * (v.x - o.x);
  let d1 = cross(a1, a2, b1);
  let d2 = cross(a1, a2, b2);
  let d3 = cross(b1, b2, a1);
  let d4 = cross(b1, b2, a2);
  ((d1 > EPS && d2 < -EPS) || (d1 < -EPS && d2 > EPS))
    && ((d3 > EPS && d4 < -EPS) || (d3 < -EPS && d4 > EPS))
}
