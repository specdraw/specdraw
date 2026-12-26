//! Mermaid `classDiagram` / `classDiagram-v2` importer to IR v0.1 [`ClassDiagram`].

use std::collections::{HashMap, HashSet};

use crate::ir::{
  CanvasConfig, ClassDiagram, ClassMember, ClassNode, ClassPackage, ClassRelation,
  ClassRelationKind, ClassStereotype, Diagram, Document, EdgeLineStyle, EdgeMarker, FlowDirection,
  Meta, Overrides, ThemeConfig, Tone, Visibility, default_ir_version,
};

use super::{
  GROUP_TONES, ImportError, ImportWarning, MermaidImportOptions, MermaidImportResult, MermaidKind,
  SourceLine, parse_classdef_tones, parse_direction_token, sanitize_id, slugify,
  split_single_colon, strip_prefix_ci, unquote_label,
};

enum ClassScope {
  Namespace(String),
  ClassBlock(String),
}

struct PackageBuilder {
  id: String,
  title: String,
  parent: Option<String>,
  tone: Option<Tone>,
}

pub(super) fn parse_class(
  body: &[SourceLine],
  frontmatter_title: Option<String>,
  options: &MermaidImportOptions,
) -> Result<MermaidImportResult, ImportError> {
  let mut direction = FlowDirection::Tb;
  let mut warnings = Vec::new();
  let mut doc_title = frontmatter_title;

  let mut packages: Vec<PackageBuilder> = Vec::new();
  let mut classes: Vec<ClassNode> = Vec::new();
  let mut class_index: HashMap<String, usize> = HashMap::new();
  let mut relations: Vec<ClassRelation> = Vec::new();
  let mut scopes: Vec<ClassScope> = Vec::new();
  let mut seq = 0usize;

  let mut class_tones: HashMap<String, Tone> = HashMap::new();
  let mut pending_tone_assigns: Vec<(Vec<String>, String)> = Vec::new();

  for src_line in body {
    let trimmed = src_line.text.trim();
    if trimmed.is_empty() {
      continue;
    }

    // Inside `class Foo { ... }` body.
    if let Some(ClassScope::ClassBlock(cls_id)) = scopes.last() {
      let cls_id = cls_id.clone();
      if trimmed == "}" {
        scopes.pop();
        continue;
      }
      if let Some(before_brace) = trimmed.strip_suffix('}') {
        let inner = before_brace.trim();
        if !inner.is_empty() {
          apply_class_block_line(&cls_id, inner, &mut classes, &class_index);
        }
        scopes.pop();
        continue;
      }
      apply_class_block_line(&cls_id, trimmed, &mut classes, &class_index);
      continue;
    }

    // Closing `}` for `namespace Pkg { ... }`.
    if trimmed == "}" {
      if scopes.pop().is_none() {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "UNMATCHED_BRACE",
          "Ignoring stray `}` with no matching `namespace` or `class` block.",
        ));
      }
      continue;
    }

    // Title & accessibility directives.
    if let Some(rest) =
      strip_prefix_ci(trimmed, "title:").or_else(|| strip_prefix_ci(trimmed, "acctitle:"))
    {
      let val = unquote_label(rest);
      if doc_title.is_none() && !val.is_empty() {
        doc_title = Some(val);
      }
      continue;
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "title ") {
      let val = unquote_label(rest);
      if doc_title.is_none() && !val.is_empty() {
        doc_title = Some(val);
      }
      continue;
    }
    if strip_prefix_ci(trimmed, "accdescr:").is_some() {
      continue;
    }

    // Diagram direction (`direction TB|LR|RL|BT`).
    if let Some(rest) = strip_prefix_ci(trimmed, "direction ") {
      if let Some(dir) = parse_direction_token(rest) {
        direction = dir;
      }
      continue;
    }

    // Styling / note / link directives.
    if let Some(rest) = strip_prefix_ci(trimmed, "classdef ") {
      for (cls, tone) in parse_classdef_tones(rest) {
        class_tones.insert(cls, tone);
      }
      warnings.push(ImportWarning::new(
        src_line.line_no,
        "STYLE_DIRECTIVE_SIMPLIFIED",
        "Mermaid `classDef` styling is mapped to semantic theme tones where possible.",
      ));
      continue;
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "cssclass ") {
      if let Some((targets, cls)) = parse_cssclass_directive(rest) {
        pending_tone_assigns.push((targets, cls));
      }
      continue;
    }
    if strip_prefix_ci(trimmed, "note ").is_some() {
      warnings.push(ImportWarning::new(
        src_line.line_no,
        "NOTE_SKIPPED",
        "Mermaid class diagram `note` is not separately represented in IR v0.1 and was skipped.",
      ));
      continue;
    }
    if strip_prefix_ci(trimmed, "style ").is_some()
      || strip_prefix_ci(trimmed, "link ").is_some()
      || strip_prefix_ci(trimmed, "click ").is_some()
      || strip_prefix_ci(trimmed, "callback ").is_some()
    {
      warnings.push(ImportWarning::new(
        src_line.line_no,
        "DIRECTIVE_SKIPPED",
        format!(
          "Skipped visual/interactive Mermaid directive `{}`.",
          trimmed.split_whitespace().next().unwrap_or("directive")
        ),
      ));
      continue;
    }

    // `namespace PkgName {`
    if let Some(rest) = strip_prefix_ci(trimmed, "namespace ") {
      let header = rest.trim().trim_end_matches('{').trim();
      let title = unquote_label(header);
      if !title.is_empty() {
        let base_id = sanitize_id(&title, "pkg", &mut seq);
        let id = make_unique_pkg_id(&format!("pkg_{base_id}"), &packages);
        let parent = current_namespace(&scopes);
        let tone = GROUP_TONES[packages.len() % GROUP_TONES.len()];
        packages.push(PackageBuilder {
          id: id.clone(),
          title,
          parent,
          tone: Some(tone),
        });
        if trimmed.ends_with('{') {
          scopes.push(ClassScope::Namespace(id));
        }
      }
      continue;
    }

    // Standalone stereotype line: `<<interface>> PaymentGateway`
    if let Some((stereo, target_raw)) = parse_standalone_stereotype_line(trimmed) {
      let parsed = parse_class_token(target_raw, &mut seq);
      let active_pkg = current_namespace(&scopes);
      let idx = upsert_class(
        &parsed,
        active_pkg.as_deref(),
        &mut classes,
        &mut class_index,
        &mut pending_tone_assigns,
      );
      classes[idx].stereotype = stereo;
      continue;
    }

    // `class Foo["Label"]~T~ { ... }` or `class Foo`
    if let Some(rest) = strip_prefix_ci(trimmed, "class ") {
      let active_pkg = current_namespace(&scopes);
      let (header_part, inline_body, opens_block) = split_class_decl_braces(rest);
      let parsed = parse_class_token(header_part, &mut seq);
      if !parsed.id.is_empty() {
        let idx = upsert_class(
          &parsed,
          active_pkg.as_deref(),
          &mut classes,
          &mut class_index,
          &mut pending_tone_assigns,
        );
        let cls_id = classes[idx].id.clone();
        if let Some(body_str) = inline_body {
          for member_line in body_str.split(';') {
            let m = member_line.trim();
            if !m.is_empty() {
              apply_class_block_line(&cls_id, m, &mut classes, &class_index);
            }
          }
        }
        if opens_block {
          scopes.push(ClassScope::ClassBlock(cls_id));
        }
      }
      continue;
    }

    // Split optional single `:` outside quotes to distinguish relationships vs `Foo : member`.
    let (lhs_expr, rhs_after_colon) = match split_single_colon(trimmed) {
      Some((l, r)) => (l.trim(), Some(r.trim())),
      None => (trimmed, None),
    };

    // Relationship statement (`A "1" *-- "1..*" B : owns`).
    if let Some(rel) = parse_class_relation(
      lhs_expr,
      rhs_after_colon,
      current_namespace(&scopes).as_deref(),
      src_line.line_no,
      &mut seq,
      &mut classes,
      &mut class_index,
      &mut pending_tone_assigns,
      &mut warnings,
    ) {
      relations.push(rel);
      continue;
    }

    // Inline member declaration (`PaymentGateway : +charge(req: ChargeReq) -> Receipt`).
    if let Some(member_raw) = rhs_after_colon
      && !lhs_expr.is_empty()
      && !member_raw.is_empty()
    {
      let parsed = parse_class_token(lhs_expr, &mut seq);
      if !parsed.id.is_empty() {
        let active_pkg = current_namespace(&scopes);
        let idx = upsert_class(
          &parsed,
          active_pkg.as_deref(),
          &mut classes,
          &mut class_index,
          &mut pending_tone_assigns,
        );
        let cls_id = classes[idx].id.clone();
        apply_class_block_line(&cls_id, member_raw, &mut classes, &class_index);
        continue;
      }
    }

    warnings.push(ImportWarning::new(
      src_line.line_no,
      "UNPARSED_STATEMENT",
      format!("Skipped unrecognized classDiagram statement: `{trimmed}`"),
    ));
  }

  if !scopes.is_empty() {
    warnings.push(ImportWarning::new(
      body.last().map_or(1, |l| l.line_no),
      "UNCLOSED_BLOCK",
      format!(
        "Auto-closed {} unclosed block(s) at end of input.",
        scopes.len()
      ),
    ));
  }

  if classes.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "classDiagram contains no classes".into(),
    });
  }

  // Apply semantic tones from `classDef` / `cssClass` / `:::tone`.
  for (targets, cls) in pending_tone_assigns {
    if let Some(&tone) = class_tones.get(&cls) {
      for target in targets {
        if let Some(&idx) = class_index.get(&target) {
          classes[idx].tone = Some(tone);
        }
      }
    }
  }

  // Ensure package IDs never collide with class IDs.
  let mut used_ids: HashSet<String> = classes.iter().map(|c| c.id.clone()).collect();
  let mut pkg_remap: HashMap<String, String> = HashMap::new();
  for pkg in &mut packages {
    if used_ids.contains(&pkg.id) {
      let mut cand = format!("ns_{}", pkg.id);
      let mut n = 2usize;
      while used_ids.contains(&cand) {
        cand = format!("ns_{}_{}", pkg.id, n);
        n += 1;
      }
      pkg_remap.insert(pkg.id.clone(), cand.clone());
      pkg.id = cand;
    }
    used_ids.insert(pkg.id.clone());
  }
  if !pkg_remap.is_empty() {
    for pkg in &mut packages {
      if let Some(p) = &mut pkg.parent
        && let Some(np) = pkg_remap.get(p)
      {
        *p = np.clone();
      }
    }
    for cls in &mut classes {
      if let Some(p) = &mut cls.package
        && let Some(np) = pkg_remap.get(p)
      {
        *p = np.clone();
      }
    }
  }

  // Prune empty packages while preserving ancestor chains of non-empty packages.
  let mut populated: HashSet<String> = classes.iter().filter_map(|c| c.package.clone()).collect();
  let parent_map: HashMap<String, Option<String>> = packages
    .iter()
    .map(|p| (p.id.clone(), p.parent.clone()))
    .collect();
  let seeds: Vec<String> = populated.iter().cloned().collect();
  for pid in seeds {
    let mut curr = pid;
    while let Some(Some(parent)) = parent_map.get(&curr) {
      if !populated.insert(parent.clone()) {
        break;
      }
      curr = parent.clone();
    }
  }

  let mut final_packages = Vec::new();
  for pkg in packages {
    if populated.contains(&pkg.id) {
      final_packages.push(ClassPackage {
        id: pkg.id,
        title: pkg.title,
        parent: pkg.parent,
        tone: pkg.tone,
      });
    } else {
      warnings.push(ImportWarning::new(
        1,
        "EMPTY_PACKAGE_DROPPED",
        format!(
          "Dropped empty namespace '{}' containing no classes.",
          pkg.title
        ),
      ));
    }
  }

  let title = options
    .title
    .clone()
    .or(doc_title)
    .unwrap_or_else(|| "Imported Mermaid Class Diagram".to_owned());
  let slug = options
    .slug
    .clone()
    .unwrap_or_else(|| slugify(&title, "mermaid-class"));

  let document = Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some("Imported from Mermaid classDiagram".to_owned()),
      domain: None,
      stack: String::new(),
      caption: None,
      alt: None,
      forbidden: Vec::new(),
    },
    theme: ThemeConfig {
      preset: options.theme,
      ..ThemeConfig::default()
    },
    canvas: CanvasConfig::default(),
    diagram: Diagram::Class(ClassDiagram {
      direction,
      packages: final_packages,
      classes,
      relations,
    }),
    overrides: Overrides::default(),
  };

  Ok(MermaidImportResult {
    document,
    source_kind: MermaidKind::Class,
    warnings,
  })
}

fn current_namespace(scopes: &[ClassScope]) -> Option<String> {
  scopes.iter().rev().find_map(|s| match s {
    ClassScope::Namespace(id) => Some(id.clone()),
    ClassScope::ClassBlock(_) => None,
  })
}

fn make_unique_pkg_id(raw_id: &str, existing: &[PackageBuilder]) -> String {
  if !existing.iter().any(|p| p.id == raw_id) {
    return raw_id.to_owned();
  }
  let mut idx = 2usize;
  loop {
    let cand = format!("{raw_id}_{idx}");
    if !existing.iter().any(|p| p.id == cand) {
      return cand;
    }
    idx += 1;
  }
}

struct ParsedClassToken {
  id: String,
  display_name: Option<String>,
  generic: Option<String>,
  css_class: Option<String>,
}

/// Parses a class identifier with optional `["Display Name"]`, `~Generic~`, and `:::cssClass`.
fn parse_class_token(raw: &str, seq: &mut usize) -> ParsedClassToken {
  let mut rest = raw.trim();
  let mut css_class = None;

  // Extract trailing `:::cssClass`.
  if let Some(pos) = rest.rfind(":::") {
    let cls_part = rest[pos + 3..].trim();
    if !cls_part.is_empty() && !cls_part.contains(char::is_whitespace) {
      css_class = Some(cls_part.to_owned());
      rest = rest[..pos].trim();
    }
  }

  // Extract optional `["Display Label"]` or `[Display Label]`.
  let mut display_name = None;
  if let Some(open) = rest.find('[')
    && let Some(close) = rest[open + 1..].rfind(']')
  {
    let inner = unquote_label(&rest[open + 1..open + 1 + close]);
    if !inner.is_empty() {
      display_name = Some(inner);
    }
    let before = rest[..open].trim();
    let after = rest[open + 1 + close + 1..].trim();
    let combined = if after.is_empty() {
      before.to_owned()
    } else {
      format!("{before}{after}")
    };
    return finish_class_token(&combined, display_name, css_class, seq);
  }

  finish_class_token(rest, display_name, css_class, seq)
}

fn finish_class_token(
  core: &str,
  display_name: Option<String>,
  css_class: Option<String>,
  seq: &mut usize,
) -> ParsedClassToken {
  let trimmed = core.trim();
  let (base_raw, generic) = if let Some(open) = trimmed.find('~')
    && let Some(rel_close) = trimmed[open + 1..].rfind('~')
  {
    let gen_inner = trimmed[open + 1..open + 1 + rel_close].trim();
    let base = trimmed[..open].trim();
    (
      base,
      (!gen_inner.is_empty()).then(|| convert_mermaid_generics(gen_inner)),
    )
  } else {
    (trimmed, None)
  };

  let unquoted = unquote_label(base_raw);
  let id = if unquoted.is_empty() {
    String::new()
  } else {
    sanitize_id(&unquoted, "cls", seq)
  };

  let computed_name = match (display_name, &generic) {
    (Some(lbl), Some(g)) if !lbl.contains('<') => Some(format!("{lbl}<{g}>")),
    (Some(lbl), _) => Some(lbl),
    (None, Some(g)) if !unquoted.is_empty() => Some(format!("{unquoted}<{g}>")),
    (None, None) if !unquoted.is_empty() && unquoted != id => Some(unquoted),
    _ => None,
  };

  ParsedClassToken {
    id,
    display_name: computed_name,
    generic,
    css_class,
  }
}

fn upsert_class(
  tok: &ParsedClassToken,
  active_pkg: Option<&str>,
  classes: &mut Vec<ClassNode>,
  class_index: &mut HashMap<String, usize>,
  pending_tone_assigns: &mut Vec<(Vec<String>, String)>,
) -> usize {
  if let Some(css) = &tok.css_class {
    pending_tone_assigns.push((vec![tok.id.clone()], css.clone()));
  }

  if let Some(&idx) = class_index.get(&tok.id) {
    if let Some(name) = &tok.display_name {
      classes[idx].name = name.clone();
    } else if let Some(g) = &tok.generic
      && !classes[idx].name.contains('<')
    {
      classes[idx].name = format!("{}<{g}>", classes[idx].name);
    }
    if classes[idx].package.is_none() && active_pkg.is_some() {
      classes[idx].package = active_pkg.map(ToOwned::to_owned);
    }
    idx
  } else {
    let idx = classes.len();
    let name = tok.display_name.clone().unwrap_or_else(|| tok.id.clone());
    class_index.insert(tok.id.clone(), idx);
    classes.push(ClassNode {
      id: tok.id.clone(),
      name,
      stereotype: ClassStereotype::Class,
      package: active_pkg.map(ToOwned::to_owned),
      tone: None,
      attributes: Vec::new(),
      methods: Vec::new(),
    });
    idx
  }
}

fn split_class_decl_braces(rest: &str) -> (&str, Option<&str>, bool) {
  let trimmed = rest.trim();
  if let Some(open) = trimmed.find('{') {
    let header = trimmed[..open].trim();
    let after = trimmed[open + 1..].trim();
    if let Some(close) = after.rfind('}') {
      let body = after[..close].trim();
      let inline = (!body.is_empty()).then_some(body);
      (header, inline, false)
    } else {
      let inline = (!after.is_empty()).then_some(after);
      (header, inline, true)
    }
  } else {
    (trimmed, None, false)
  }
}

fn parse_stereotype_token(raw: &str) -> Option<ClassStereotype> {
  let trimmed = raw.trim();
  let inner = trimmed
    .strip_prefix("<<")
    .and_then(|s| s.strip_suffix(">>"))
    .or_else(|| trimmed.strip_prefix('«').and_then(|s| s.strip_suffix('»')))?
    .trim()
    .to_ascii_lowercase();
  Some(match inner.as_str() {
    "interface" => ClassStereotype::Interface,
    "abstract" => ClassStereotype::Abstract,
    "enumeration" | "enum" => ClassStereotype::Enum,
    "struct" | "valueobject" | "dataclass" => ClassStereotype::Struct,
    "trait" | "protocol" => ClassStereotype::Trait,
    "service" => ClassStereotype::Service,
    _ => ClassStereotype::Class,
  })
}

fn parse_standalone_stereotype_line(line: &str) -> Option<(ClassStereotype, &str)> {
  let trimmed = line.trim();
  if let Some(after_open) = trimmed.strip_prefix("<<")
    && let Some(close) = after_open.find(">>")
  {
    let stereo_raw = &trimmed[..close + 4];
    let target = after_open[close + 2..].trim();
    if !target.is_empty()
      && let Some(stereo) = parse_stereotype_token(stereo_raw)
    {
      return Some((stereo, target));
    }
  }
  None
}

fn apply_class_block_line(
  cls_id: &str,
  raw_line: &str,
  classes: &mut [ClassNode],
  class_index: &HashMap<String, usize>,
) {
  let Some(&idx) = class_index.get(cls_id) else {
    return;
  };
  let trimmed = raw_line.trim();
  if trimmed.is_empty() {
    return;
  }

  if let Some(stereo) = parse_stereotype_token(trimmed) {
    classes[idx].stereotype = stereo;
    return;
  }

  let (member, is_method) = parse_class_member(trimmed);
  if member.name.is_empty() {
    return;
  }
  if is_method {
    classes[idx].methods.push(member);
  } else {
    classes[idx].attributes.push(member);
  }
}

fn parse_class_member(raw: &str) -> (ClassMember, bool) {
  let trimmed = raw.trim();
  let (visibility, rest) = if let Some(r) = trimmed.strip_prefix('+') {
    (Visibility::Public, r.trim())
  } else if let Some(r) = trimmed.strip_prefix('-') {
    (Visibility::Private, r.trim())
  } else if let Some(r) = trimmed.strip_prefix('#') {
    (Visibility::Protected, r.trim())
  } else if let Some(r) = trimmed.strip_prefix('~') {
    (Visibility::Package, r.trim())
  } else {
    (Visibility::Public, trimmed)
  };

  let mut is_static = false;
  let mut sig = rest.to_owned();

  // Strip Mermaid static (`$`) and abstract (`*`) classifiers either at end or right after `)`.
  if let Some(stripped) = sig.strip_suffix('$') {
    is_static = true;
    sig = stripped.trim_end().to_owned();
  } else if let Some(stripped) = sig.strip_suffix('*') {
    sig = stripped.trim_end().to_owned();
  }
  if sig.contains(")$") {
    is_static = true;
    sig = sig.replace(")$", ")");
  }
  if sig.contains(")*") {
    sig = sig.replace(")*", ")");
  }

  let sig = convert_mermaid_generics(sig.trim());
  let is_method = sig.contains('(') && sig.contains(')');

  (
    ClassMember {
      visibility,
      name: sig,
      is_static,
    },
    is_method,
  )
}

/// Converts Mermaid `~T~` generic notation into standard `<T>` when `~` occurs in pairs.
fn convert_mermaid_generics(raw: &str) -> String {
  let tilde_count = raw.bytes().filter(|&b| b == b'~').count();
  if tilde_count == 0 || tilde_count % 2 != 0 {
    return raw.to_owned();
  }
  let mut out = String::with_capacity(raw.len());
  let mut open = true;
  for ch in raw.chars() {
    if ch == '~' {
      out.push(if open { '<' } else { '>' });
      open = !open;
    } else {
      out.push(ch);
    }
  }
  out
}

fn parse_cssclass_directive(rest: &str) -> Option<(Vec<String>, String)> {
  let trimmed = rest.trim();
  let (targets_raw, cls) = if let Some(after_q) = trimmed.strip_prefix('"') {
    let end_q = after_q.find('"')?;
    (&after_q[..end_q], after_q[end_q + 1..].trim())
  } else {
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    (parts.next()?, parts.next()?.trim())
  };
  let targets: Vec<String> = targets_raw
    .split(',')
    .map(|s| s.trim().to_owned())
    .filter(|s| !s.is_empty())
    .collect();
  if targets.is_empty() || cls.is_empty() {
    None
  } else {
    Some((targets, cls.to_owned()))
  }
}

#[allow(clippy::too_many_arguments)]
fn parse_class_relation(
  lhs_expr: &str,
  label_opt: Option<&str>,
  active_pkg: Option<&str>,
  _line_no: usize,
  seq: &mut usize,
  classes: &mut Vec<ClassNode>,
  class_index: &mut HashMap<String, usize>,
  pending_tone_assigns: &mut Vec<(Vec<String>, String)>,
  _warnings: &mut Vec<ImportWarning>,
) -> Option<ClassRelation> {
  // Ordered longest/most-specific first; `swap` flips endpoints so IR `from -> to`
  // matches the UML marker side rendered by `layout/class.rs`.
  // Bidirectional & dashed-link operators map losslessly via Option A inline visual fields.
  type ClassOpSpec = (
    &'static str,
    ClassRelationKind,
    bool,
    Option<EdgeLineStyle>,
    Option<EdgeMarker>,
    Option<EdgeMarker>,
  );
  const OPERATORS: &[ClassOpSpec] = &[
    (
      "<|--",
      ClassRelationKind::Inheritance,
      true,
      None,
      None,
      None,
    ),
    (
      "--|>",
      ClassRelationKind::Inheritance,
      false,
      None,
      None,
      None,
    ),
    (
      "<|..",
      ClassRelationKind::Realization,
      true,
      None,
      None,
      None,
    ),
    (
      "..|>",
      ClassRelationKind::Realization,
      false,
      None,
      None,
      None,
    ),
    (
      "<-->",
      ClassRelationKind::Association,
      false,
      None,
      Some(EdgeMarker::OpenArrow),
      None,
    ),
    (
      "<..>",
      ClassRelationKind::Dependency,
      false,
      None,
      Some(EdgeMarker::OpenArrow),
      None,
    ),
    (
      "*--*",
      ClassRelationKind::Composition,
      false,
      None,
      None,
      Some(EdgeMarker::FilledDiamond),
    ),
    (
      "o--o",
      ClassRelationKind::Aggregation,
      false,
      None,
      None,
      Some(EdgeMarker::HollowDiamond),
    ),
    (
      "()--",
      ClassRelationKind::Realization,
      true,
      None,
      None,
      None,
    ),
    (
      "--()",
      ClassRelationKind::Realization,
      false,
      None,
      None,
      None,
    ),
    (
      "*--",
      ClassRelationKind::Composition,
      false,
      None,
      None,
      None,
    ),
    (
      "--*",
      ClassRelationKind::Composition,
      true,
      None,
      None,
      None,
    ),
    (
      "o--",
      ClassRelationKind::Aggregation,
      false,
      None,
      None,
      None,
    ),
    (
      "--o",
      ClassRelationKind::Aggregation,
      true,
      None,
      None,
      None,
    ),
    (
      "-->",
      ClassRelationKind::Association,
      false,
      None,
      None,
      None,
    ),
    (
      "<--",
      ClassRelationKind::Association,
      true,
      None,
      None,
      None,
    ),
    (
      "..>",
      ClassRelationKind::Dependency,
      false,
      None,
      None,
      None,
    ),
    ("<..", ClassRelationKind::Dependency, true, None, None, None),
    ("--", ClassRelationKind::Link, false, None, None, None),
    (
      "..",
      ClassRelationKind::Link,
      false,
      Some(EdgeLineStyle::Dashed),
      None,
      None,
    ),
  ];

  // Find earliest valid operator outside quotes (preferring longest on tie).
  let mut best: Option<(usize, ClassOpSpec)> = None;
  for &spec in OPERATORS {
    let op = spec.0;
    if let Some(pos) = find_operator_outside_quotes(lhs_expr, op) {
      let better = match best {
        None => true,
        Some((bpos, bspec)) => pos < bpos || (pos == bpos && op.len() > bspec.0.len()),
      };
      if better {
        best = Some((pos, spec));
      }
    }
  }

  let (pos, (op, kind, swap, line_style, start_marker, end_marker)) = best?;
  let raw_left = lhs_expr[..pos].trim();
  let raw_right = lhs_expr[pos + op.len()..].trim();
  if raw_left.is_empty() || raw_right.is_empty() {
    return None;
  }

  let (left_cls_raw, left_card) = extract_trailing_quoted(raw_left);
  let (right_card, right_cls_raw) = extract_leading_quoted(raw_right);
  let left_tok = parse_class_token(left_cls_raw, seq);
  let right_tok = parse_class_token(right_cls_raw, seq);
  if left_tok.id.is_empty() || right_tok.id.is_empty() {
    return None;
  }

  let left_idx = upsert_class(
    &left_tok,
    active_pkg,
    classes,
    class_index,
    pending_tone_assigns,
  );
  let right_idx = upsert_class(
    &right_tok,
    active_pkg,
    classes,
    class_index,
    pending_tone_assigns,
  );
  let left_id = classes[left_idx].id.clone();
  let right_id = classes[right_idx].id.clone();

  let (from, to, from_cardinality, to_cardinality) = if swap {
    (right_id, left_id, right_card, left_card)
  } else {
    (left_id, right_id, left_card, right_card)
  };

  let label = label_opt.map(unquote_label).filter(|s| !s.is_empty());

  Some(ClassRelation {
    id: None,
    from,
    to,
    kind,
    label,
    from_cardinality,
    to_cardinality,
    from_side: None,
    to_side: None,
    corridor: None,
    tone: None,
    color: None,
    animated: None,
    line_style,
    start_marker,
    end_marker,
  })
}

fn find_operator_outside_quotes(s: &str, op: &str) -> Option<usize> {
  let bytes = s.as_bytes();
  let obytes = op.as_bytes();
  if obytes.len() > bytes.len() {
    return None;
  }
  let mut in_quotes = false;
  let mut i = 0;
  while i + obytes.len() <= bytes.len() {
    let b = bytes[i];
    if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
      in_quotes = !in_quotes;
      i += 1;
      continue;
    }
    if !in_quotes && &bytes[i..i + obytes.len()] == obytes {
      // Avoid matching `--` inside hyphenated identifier tokens like `order-item`.
      let left_is_alnum = i > 0 && bytes[i - 1].is_ascii_alphanumeric();
      let right_is_alnum =
        i + obytes.len() < bytes.len() && bytes[i + obytes.len()].is_ascii_alphanumeric();
      if op == "--" && left_is_alnum && right_is_alnum {
        i += 1;
        continue;
      }
      // Avoid matching `o--` / `--o` inside identifiers like `foo--bar` or `foo--open`.
      if op.starts_with('o') && left_is_alnum {
        i += 1;
        continue;
      }
      if op.ends_with('o') && right_is_alnum {
        i += 1;
        continue;
      }
      return Some(i);
    }
    i += 1;
  }
  None
}

fn extract_trailing_quoted(s: &str) -> (&str, Option<String>) {
  let trimmed = s.trim();
  if let Some(without_end) = trimmed.strip_suffix('"')
    && let Some(start_q) = without_end.rfind('"')
  {
    let before = without_end[..start_q].trim();
    if !before.is_empty() {
      let card = without_end[start_q + 1..].trim().to_owned();
      return (before, (!card.is_empty()).then_some(card));
    }
  }
  (trimmed, None)
}

fn extract_leading_quoted(s: &str) -> (Option<String>, &str) {
  let trimmed = s.trim();
  if let Some(after_start) = trimmed.strip_prefix('"')
    && let Some(end_q) = after_start.find('"')
  {
    let after = after_start[end_q + 1..].trim();
    if !after.is_empty() {
      let card = after_start[..end_q].trim().to_owned();
      return ((!card.is_empty()).then_some(card), after);
    }
  }
  (None, trimmed)
}
