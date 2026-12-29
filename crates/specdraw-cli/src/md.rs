//! Zero-dependency Markdown fenced-block rendering & CI check pipeline (`specdraw md`).
//!
//! Scans Markdown files or directories for ```` ```specdraw ```` fenced code blocks,
//! validates & renders dual-theme SVGs incrementally (content-hash idempotent),
//! optionally writes/refreshes managed `<picture>` or DioxusPress Markdown embed
//! blocks (`--write`), and provides a strict read-only CI gate (`--check`).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Value, json};
use specdraw_core::diagnostics::ValidationReport;
use specdraw_core::ir::{Document, syntax_error_report};
use specdraw_core::render::RenderTarget;

use crate::{
  build_engine_with_config, load_project_config, resolve_theme_variants, validate_themes_arg,
};

const MANAGED_BEGIN_PREFIX: &str = "<!-- specdraw:begin ";
const MANAGED_END_MARKER: &str = "<!-- specdraw:end -->";
const SVG_HASH_PREFIX: &str = "<!-- specdraw-md-hash:";
const SVG_HASH_SUFFIX: &str = " -->";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EmbedMode {
  Picture,
  DioxusPress,
}

impl EmbedMode {
  fn parse(raw: &str) -> Result<Self, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "picture" | "html" => Ok(Self::Picture),
      "dioxuspress" | "markdown" | "md" => Ok(Self::DioxusPress),
      other => Err(format!(
        "invalid --embed '{other}'; expected picture, dioxuspress, or markdown"
      )),
    }
  }
}

#[derive(Debug)]
struct MdConfig {
  inputs: Vec<String>,
  out_dir: Option<PathBuf>,
  font_dir: Option<PathBuf>,
  icon_dir: Option<PathBuf>,
  config_path: Option<PathBuf>,
  no_config: bool,
  themes_arg: Option<String>,
  embed_mode: Option<EmbedMode>,
  write_md: bool,
  check_only: bool,
  explicit_strict: Option<bool>,
}

#[derive(Debug, Clone)]
struct SpecdrawFence {
  /// 1-based line number of the opening fence line.
  fence_line: usize,
  /// 1-based line number of the first body line inside the fence.
  body_start_line: usize,
  /// Byte offset immediately after the closing fence line's trailing newline (or EOF).
  after_fence_byte: usize,
  /// Optional metadata parsed from the opening fence info string.
  meta_slug: Option<String>,
  meta_theme: Option<String>,
  meta_out_dir: Option<String>,
  meta_embed: Option<EmbedMode>,
  skip: bool,
  /// Raw YAML/JSON IR body inside the fence.
  body: String,
}

#[derive(Debug, Clone)]
struct ManagedSpan {
  start_byte: usize,
  end_byte: usize,
  existing_text: String,
}

pub(crate) fn cmd_md(args: &[String]) -> Result<ExitCode, String> {
  let Some(cfg) = parse_md_args(args)? else {
    return Ok(ExitCode::SUCCESS);
  };

  let md_files = collect_markdown_files(&cfg.inputs)?;
  if md_files.is_empty() {
    let payload = json!({
      "ok": true,
      "mode": if cfg.check_only { "check" } else if cfg.write_md { "write" } else { "render" },
      "files_scanned": 0,
      "blocks_total": 0,
      "rendered": 0,
      "up_to_date": 0,
      "stale": 0,
      "failed": 0,
      "files": [],
    });
    println!(
      "{}",
      serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
    );
    return Ok(ExitCode::SUCCESS);
  }

  let project_cfg = load_project_config(
    cfg.config_path.as_deref(),
    cfg.no_config,
    cfg.inputs.first().map(String::as_str),
  )?;
  let effective_out_dir = cfg
    .out_dir
    .clone()
    .or_else(|| project_cfg.as_ref().and_then(|c| c.resolved_md_out_dir()));
  let effective_themes_default = cfg
    .themes_arg
    .clone()
    .or_else(|| {
      project_cfg
        .as_ref()
        .and_then(|c| c.config.md.themes.clone())
    })
    .unwrap_or_else(|| String::from("both"));
  validate_themes_arg(&effective_themes_default)?;
  let effective_embed_default = match cfg.embed_mode {
    Some(m) => m,
    None => match project_cfg
      .as_ref()
      .and_then(|c| c.config.md.embed.as_deref())
    {
      Some(raw) => EmbedMode::parse(raw)?,
      None => EmbedMode::Picture,
    },
  };
  let effective_strict = cfg
    .explicit_strict
    .or_else(|| project_cfg.as_ref().and_then(|c| c.config.strict))
    .unwrap_or(cfg.check_only);

  let mut engine = build_engine_with_config(
    cfg.font_dir.as_deref(),
    cfg.icon_dir.as_deref(),
    project_cfg.as_ref(),
  )?;
  let mut file_reports: Vec<Value> = Vec::with_capacity(md_files.len());
  let mut blocks_total = 0usize;
  let mut rendered_count = 0usize;
  let mut up_to_date_count = 0usize;
  let mut stale_count = 0usize;
  let mut failed_count = 0usize;
  let mut all_ok = true;
  let mut used_targets: HashMap<(PathBuf, String), String> = HashMap::new();

  for md_path in &md_files {
    let raw_md = fs::read_to_string(md_path)
      .map_err(|e| format!("failed reading '{}': {e}", md_path.display()))?;
    let fences = extract_specdraw_fences(&raw_md)?;
    let md_parent = md_path
      .parent()
      .filter(|p| !p.as_os_str().is_empty())
      .unwrap_or_else(|| Path::new("."));
    let md_stem = md_path
      .file_stem()
      .and_then(|s| s.to_str())
      .filter(|s| !s.is_empty())
      .unwrap_or("doc");

    let mut block_entries: Vec<Value> = Vec::new();
    let mut pending_edits: Vec<(usize, usize, String)> = Vec::new();
    let mut file_ok = true;

    for (block_idx, fence) in fences.iter().enumerate() {
      if fence.skip {
        continue;
      }
      blocks_total += 1;

      let effective_themes = fence
        .meta_theme
        .as_deref()
        .unwrap_or(effective_themes_default.as_str());
      if let Err(err) = validate_themes_arg(effective_themes) {
        file_ok = false;
        all_ok = false;
        failed_count += 1;
        block_entries.push(json!({
          "line": fence.fence_line,
          "ok": false,
          "status": "error",
          "error": err,
        }));
        continue;
      }

      let mut doc = match Document::parse(&fence.body) {
        Ok(d) => d,
        Err(err) => {
          let mut rep = syntax_error_report(&fence.body, &err);
          offset_report_lines(&mut rep, fence.body_start_line);
          file_ok = false;
          all_ok = false;
          failed_count += 1;
          block_entries.push(json!({
            "line": fence.fence_line,
            "ok": false,
            "status": "error",
            "report": rep,
          }));
          continue;
        }
      };
      if let Some(pcfg) = project_cfg.as_ref() {
        pcfg.config.apply_to_document(&mut doc, Some(&fence.body));
      }

      let slug = resolve_block_slug(fence, &doc, md_stem, block_idx + 1);
      let block_out_dir = resolve_block_out_dir(md_parent, effective_out_dir.as_deref(), fence);
      let canonical_out_dir = canonicalize_best_effort(&block_out_dir);
      let target_key = (canonical_out_dir, slug.clone());
      if let Some(prev_source) = used_targets.insert(
        target_key,
        format!("{}:{}", md_path.display(), fence.fence_line),
      ) {
        file_ok = false;
        all_ok = false;
        failed_count += 1;
        block_entries.push(json!({
          "line": fence.fence_line,
          "slug": slug,
          "ok": false,
          "status": "error",
          "error": format!(
            "Duplicate diagram slug '{slug}' targeting '{}' (already declared at {prev_source}); set unique `slug=...` on each ```specdraw fence.",
            block_out_dir.display()
          ),
        }));
        continue;
      }

      let variants = resolve_theme_variants(effective_themes, doc.theme.preset)?;
      let embed_mode = fence.meta_embed.unwrap_or(effective_embed_default);
      let content_hash = compute_block_hash(&fence.body, effective_themes);

      let expected_files: Vec<(
        Option<&'static str>,
        specdraw_core::ir::ThemePreset,
        PathBuf,
      )> = variants
        .iter()
        .map(|&(suffix, preset)| {
          let fname = match suffix {
            Some(s) => format!("{slug}.{s}.svg"),
            None => format!("{slug}.svg"),
          };
          (suffix, preset, block_out_dir.join(fname))
        })
        .collect();

      let svgs_fresh = expected_files
        .iter()
        .all(|(_, _, path)| svg_has_matching_hash(path, &content_hash));

      let rel_dir_prefix = relative_url_dir(md_parent, &block_out_dir);
      let expected_embed = build_managed_embed(
        &doc,
        &slug,
        &content_hash,
        &rel_dir_prefix,
        &variants,
        embed_mode,
      );
      let existing_managed = find_managed_span(&raw_md, fence.after_fence_byte);

      if cfg.check_only {
        let report = engine.validate(&doc);
        let lint_ok = report.ok && (!effective_strict || report.warning_count == 0);
        let embed_stale = existing_managed
          .as_ref()
          .is_some_and(|span| span.existing_text != expected_embed);

        if !lint_ok {
          file_ok = false;
          all_ok = false;
          failed_count += 1;
          block_entries.push(json!({
            "line": fence.fence_line,
            "slug": slug,
            "hash": content_hash,
            "ok": false,
            "status": "lint_failed",
            "report": report,
          }));
        } else if !svgs_fresh || embed_stale {
          file_ok = false;
          all_ok = false;
          stale_count += 1;
          let missing_or_stale: Vec<String> = expected_files
            .iter()
            .filter(|(_, _, p)| !svg_has_matching_hash(p, &content_hash))
            .map(|(_, _, p)| p.display().to_string())
            .collect();
          block_entries.push(json!({
            "line": fence.fence_line,
            "slug": slug,
            "hash": content_hash,
            "ok": false,
            "status": "stale",
            "stale_files": missing_or_stale,
            "embed_stale": embed_stale,
            "suggestion": format!("Run `specdraw md {} --write` to refresh SVGs and embeds.", md_path.display()),
          }));
        } else {
          up_to_date_count += 1;
          block_entries.push(json!({
            "line": fence.fence_line,
            "slug": slug,
            "hash": content_hash,
            "ok": true,
            "status": "up_to_date",
            "files": expected_files.iter().map(|(_, _, p)| p.display().to_string()).collect::<Vec<_>>(),
          }));
        }
        continue;
      }

      // Render / Write mode: if SVGs are already up-to-date and `--strict` is off,
      // skip re-rendering completely; under `--strict`, still validate cleanly.
      let mut block_status = "up_to_date";
      let mut last_report: Option<ValidationReport> = None;

      if !svgs_fresh || effective_strict {
        let ir_report = doc.validate_with_icons(engine.icons());
        if !ir_report.ok || (effective_strict && ir_report.warning_count > 0) {
          file_ok = false;
          all_ok = false;
          failed_count += 1;
          block_entries.push(json!({
            "line": fence.fence_line,
            "slug": slug,
            "hash": content_hash,
            "ok": false,
            "status": "lint_failed",
            "report": ir_report,
          }));
          continue;
        }
      }

      if svgs_fresh {
        if effective_strict {
          let rep = engine.validate(&doc);
          if !rep.ok || rep.warning_count > 0 {
            file_ok = false;
            all_ok = false;
            failed_count += 1;
            block_entries.push(json!({
              "line": fence.fence_line,
              "slug": slug,
              "hash": content_hash,
              "ok": false,
              "status": "lint_failed",
              "report": rep,
            }));
            continue;
          }
          last_report = Some(rep);
        }
        up_to_date_count += 1;
      } else {
        // Render all requested theme variants into memory first so a lint failure never writes partial files.
        let mut rendered_svgs: Vec<(PathBuf, String)> = Vec::with_capacity(expected_files.len());
        let mut variant_ok = true;
        for &(_, preset, ref out_path) in &expected_files {
          let mut themed = doc.clone();
          themed.theme.preset = preset;
          let rendered = engine
            .render_with_target(&themed, RenderTarget::BrowserOnly)
            .map_err(|e| e.to_string())?;
          let passed =
            rendered.report.ok && (!effective_strict || rendered.report.warning_count == 0);
          last_report = Some(rendered.report);
          if !passed {
            variant_ok = false;
            break;
          }
          let tagged_svg = inject_svg_hash_comment(&rendered.svg, &content_hash);
          rendered_svgs.push((out_path.clone(), tagged_svg));
        }

        if !variant_ok {
          file_ok = false;
          all_ok = false;
          failed_count += 1;
          block_entries.push(json!({
            "line": fence.fence_line,
            "slug": slug,
            "hash": content_hash,
            "ok": false,
            "status": "lint_failed",
            "report": last_report,
          }));
          continue;
        }

        fs::create_dir_all(&block_out_dir).map_err(|e| {
          format!(
            "failed creating output directory '{}': {e}",
            block_out_dir.display()
          )
        })?;
        for (path, svg_content) in &rendered_svgs {
          fs::write(path, svg_content)
            .map_err(|e| format!("failed writing '{}': {e}", path.display()))?;
        }
        block_status = "rendered";
        rendered_count += 1;
      }

      if cfg.write_md {
        match existing_managed {
          Some(span) => {
            if span.existing_text != expected_embed {
              pending_edits.push((span.start_byte, span.end_byte, expected_embed));
            }
          }
          None => {
            let prefix = if raw_md[..fence.after_fence_byte].ends_with('\n') {
              "\n"
            } else {
              "\n\n"
            };
            let suffix = if fence.after_fence_byte < raw_md.len()
              && !raw_md[fence.after_fence_byte..].starts_with('\n')
            {
              "\n\n"
            } else {
              "\n"
            };
            pending_edits.push((
              fence.after_fence_byte,
              fence.after_fence_byte,
              format!("{prefix}{expected_embed}{suffix}"),
            ));
          }
        }
      }

      block_entries.push(json!({
        "line": fence.fence_line,
        "slug": slug,
        "hash": content_hash,
        "ok": true,
        "status": block_status,
        "files": expected_files.iter().map(|(_, _, p)| p.display().to_string()).collect::<Vec<_>>(),
        "report": last_report,
      }));
    }

    let mut md_updated = false;
    if cfg.write_md && !pending_edits.is_empty() && file_ok {
      let updated_md = apply_byte_edits(&raw_md, &pending_edits);
      if updated_md != raw_md {
        fs::write(md_path, &updated_md)
          .map_err(|e| format!("failed updating Markdown '{}': {e}", md_path.display()))?;
        md_updated = true;
      }
    }

    file_reports.push(json!({
      "path": md_path.display().to_string(),
      "ok": file_ok,
      "markdown_updated": md_updated,
      "blocks": block_entries,
    }));
  }

  let manifest = json!({
    "ok": all_ok,
    "mode": if cfg.check_only { "check" } else if cfg.write_md { "write" } else { "render" },
    "files_scanned": md_files.len(),
    "blocks_total": blocks_total,
    "rendered": rendered_count,
    "up_to_date": up_to_date_count,
    "stale": stale_count,
    "failed": failed_count,
    "files": file_reports,
  });
  println!(
    "{}",
    serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?
  );

  Ok(if all_ok {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  })
}

fn parse_md_args(args: &[String]) -> Result<Option<MdConfig>, String> {
  let mut inputs: Vec<String> = Vec::new();
  let mut out_dir: Option<PathBuf> = None;
  let mut font_dir: Option<PathBuf> = None;
  let mut icon_dir: Option<PathBuf> = None;
  let mut config_path: Option<PathBuf> = None;
  let mut no_config = false;
  let mut themes_arg: Option<String> = None;
  let mut embed_mode: Option<EmbedMode> = None;
  let mut write_md = false;
  let mut check_only = false;
  let mut explicit_strict: Option<bool> = None;

  let mut i = 0;
  while i < args.len() {
    match args[i].as_str() {
      "-h" | "--help" => {
        println!(
          "Usage: specdraw md <PATH|DIR>... [--out-dir DIR] [--font-dir DIR] [--icon-dir DIR] [--config PATH|--no-config] [--themes both|doc|light|dark|blueprint|academic|sketch|all] [--embed picture|dioxuspress|markdown] [--write] [--check] [--strict|--no-strict] [--json]"
        );
        return Ok(None);
      }
      "--out-dir" | "-o" => {
        i += 1;
        out_dir = Some(PathBuf::from(
          args.get(i).ok_or("--out-dir requires a directory path")?,
        ));
      }
      "--font-dir" => {
        i += 1;
        font_dir = Some(PathBuf::from(
          args.get(i).ok_or("--font-dir requires a directory path")?,
        ));
      }
      "--icon-dir" => {
        i += 1;
        icon_dir = Some(PathBuf::from(
          args.get(i).ok_or("--icon-dir requires a directory path")?,
        ));
      }
      "--config" => {
        i += 1;
        config_path = Some(PathBuf::from(
          args.get(i).ok_or("--config requires a file path")?,
        ));
      }
      "--no-config" => no_config = true,
      "--themes" | "-t" => {
        i += 1;
        let val = args
          .get(i)
          .ok_or("--themes requires both|doc|light|dark|blueprint|academic|sketch|all")?
          .clone();
        validate_themes_arg(&val)?;
        themes_arg = Some(val);
      }
      "--embed" => {
        i += 1;
        let val = args
          .get(i)
          .ok_or("--embed requires picture, dioxuspress, or markdown")?;
        embed_mode = Some(EmbedMode::parse(val)?);
      }
      "--write" | "-w" => write_md = true,
      "--check" => check_only = true,
      "--strict" => explicit_strict = Some(true),
      "--no-strict" => explicit_strict = Some(false),
      "--json" => {}
      val if val.starts_with('-') => {
        return Err(format!("unknown option '{val}' in `md`"));
      }
      val => inputs.push(val.to_owned()),
    }
    i += 1;
  }

  if inputs.is_empty() {
    return Err("missing Markdown file or directory path(s) for `md`".into());
  }
  if write_md && check_only {
    return Err("cannot combine `--write` and `--check` in `md`".into());
  }

  Ok(Some(MdConfig {
    inputs,
    out_dir,
    font_dir,
    icon_dir,
    config_path,
    no_config,
    themes_arg,
    embed_mode,
    write_md,
    check_only,
    explicit_strict,
  }))
}

fn collect_markdown_files(inputs: &[String]) -> Result<Vec<PathBuf>, String> {
  let mut files = Vec::new();
  let mut seen: HashSet<PathBuf> = HashSet::new();
  for raw in inputs {
    let path = PathBuf::from(raw);
    if !path.exists() {
      return Err(format!("path does not exist: '{raw}'"));
    }
    if path.is_file() {
      let key = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
      if seen.insert(key) {
        files.push(path);
      }
    } else if path.is_dir() {
      walk_md_dir(&path, &mut seen, &mut files)?;
    }
  }
  files.sort();
  Ok(files)
}

fn walk_md_dir(
  dir: &Path,
  seen: &mut HashSet<PathBuf>,
  out: &mut Vec<PathBuf>,
) -> Result<(), String> {
  let mut entries: Vec<PathBuf> = fs::read_dir(dir)
    .map_err(|e| format!("failed reading directory '{}': {e}", dir.display()))?
    .filter_map(|e| e.ok().map(|ent| ent.path()))
    .collect();
  entries.sort();

  for entry in entries {
    if let Some(name) = entry.file_name().and_then(|n| n.to_str())
      && entry.is_dir()
      && matches!(
        name,
        ".git" | "node_modules" | "target" | "dist" | ".next" | ".turbo"
      )
    {
      continue;
    }
    if entry.is_dir() {
      walk_md_dir(&entry, seen, out)?;
    } else if entry.is_file()
      && let Some(ext) = entry.extension().and_then(|e| e.to_str())
      && (ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("mdx"))
    {
      let key = fs::canonicalize(&entry).unwrap_or_else(|_| entry.clone());
      if seen.insert(key) {
        out.push(entry);
      }
    }
  }
  Ok(())
}

/// Scans `markdown` for fenced ```` ```specdraw ```` blocks, respecting fence lengths
/// so nested examples inside longer outer fences (e.g. ````` ````markdown `````) are ignored.
fn extract_specdraw_fences(markdown: &str) -> Result<Vec<SpecdrawFence>, String> {
  let mut fences = Vec::new();
  let mut outer_fence: Option<(char, usize)> = None;
  let mut active_spec: Option<(char, usize, usize, usize, ParsedFenceInfo, String)> = None;

  let mut byte_pos = 0usize;
  for (idx, segment) in markdown.split_inclusive('\n').enumerate() {
    let line_no = idx + 1;
    let next_byte = byte_pos + segment.len();
    let line_raw = segment.trim_end_matches(['\r', '\n']);

    if let Some((f_char, f_len, fence_line, body_start, info, mut body)) = active_spec.take() {
      if is_closing_fence(line_raw, f_char, f_len) {
        fences.push(SpecdrawFence {
          fence_line,
          body_start_line: body_start,
          after_fence_byte: next_byte,
          meta_slug: info.slug,
          meta_theme: info.theme,
          meta_out_dir: info.out_dir,
          meta_embed: info.embed,
          skip: info.skip,
          body,
        });
      } else {
        body.push_str(line_raw);
        body.push('\n');
        active_spec = Some((f_char, f_len, fence_line, body_start, info, body));
      }
      byte_pos = next_byte;
      continue;
    }

    if let Some((o_char, o_len)) = outer_fence {
      if is_closing_fence(line_raw, o_char, o_len) {
        outer_fence = None;
      }
      byte_pos = next_byte;
      continue;
    }

    if let Some((f_char, f_len, info_str)) = parse_opening_fence(line_raw) {
      let trimmed_info = info_str.trim();
      let mut tokens = trimmed_info.split_whitespace();
      let lang = tokens.next().unwrap_or("");
      if lang.eq_ignore_ascii_case("specdraw") {
        let rest = trimmed_info[lang.len()..].trim();
        let parsed = parse_fence_meta(rest)?;
        active_spec = Some((f_char, f_len, line_no, line_no + 1, parsed, String::new()));
      } else {
        outer_fence = Some((f_char, f_len));
      }
    }

    byte_pos = next_byte;
  }

  Ok(fences)
}

fn parse_opening_fence(line: &str) -> Option<(char, usize, &str)> {
  let lead_spaces = line.bytes().take_while(|&b| b == b' ').count();
  if lead_spaces > 3 {
    return None;
  }
  let rest = &line[lead_spaces..];
  let first = rest.chars().next()?;
  if first != '`' && first != '~' {
    return None;
  }
  let run_len = rest.chars().take_while(|&c| c == first).count();
  if run_len < 3 {
    return None;
  }
  let info = &rest[run_len..];
  // Backtick fences cannot contain backticks in the info string per CommonMark.
  if first == '`' && info.contains('`') {
    return None;
  }
  Some((first, run_len, info))
}

fn is_closing_fence(line: &str, fence_char: char, min_len: usize) -> bool {
  let lead_spaces = line.bytes().take_while(|&b| b == b' ').count();
  if lead_spaces > 3 {
    return false;
  }
  let rest = &line[lead_spaces..];
  let run_len = rest.chars().take_while(|&c| c == fence_char).count();
  run_len >= min_len && rest[run_len..].trim().is_empty()
}

#[derive(Debug, Default)]
struct ParsedFenceInfo {
  slug: Option<String>,
  theme: Option<String>,
  out_dir: Option<String>,
  embed: Option<EmbedMode>,
  skip: bool,
}

fn parse_fence_meta(raw: &str) -> Result<ParsedFenceInfo, String> {
  let mut info = ParsedFenceInfo::default();
  let mut cursor = raw.trim();
  while !cursor.is_empty() {
    let token_end = find_meta_token_end(cursor);
    let token = cursor[..token_end].trim();
    cursor = cursor[token_end..].trim_start();
    if token.is_empty() {
      continue;
    }
    if token.eq_ignore_ascii_case("skip") || token.eq_ignore_ascii_case("ignore") {
      info.skip = true;
      continue;
    }
    if let Some((k, v_raw)) = token.split_once('=') {
      let key = k.trim().to_ascii_lowercase();
      let val = unquote_meta_val(v_raw.trim());
      match key.as_str() {
        "slug" => {
          if !val.is_empty() {
            info.slug = Some(val.to_owned());
          }
        }
        "theme" | "themes" => {
          if !val.is_empty() {
            info.theme = Some(val.to_owned());
          }
        }
        "out" | "out_dir" | "dir" => {
          if !val.is_empty() {
            info.out_dir = Some(val.to_owned());
          }
        }
        "embed" => {
          if !val.is_empty() {
            info.embed = Some(EmbedMode::parse(val)?);
          }
        }
        "skip" | "ignore" => {
          info.skip = matches!(val.to_ascii_lowercase().as_str(), "true" | "1" | "yes");
        }
        _ => {}
      }
    }
  }
  Ok(info)
}

fn find_meta_token_end(s: &str) -> usize {
  let mut in_quote: Option<char> = None;
  for (i, ch) in s.char_indices() {
    match in_quote {
      Some(q) if ch == q => in_quote = None,
      Some(_) => {}
      None if ch == '"' || ch == '\'' => in_quote = Some(ch),
      None if ch.is_whitespace() => return i,
      None => {}
    }
  }
  s.len()
}

fn unquote_meta_val(val: &str) -> &str {
  val
    .strip_prefix('"')
    .and_then(|s| s.strip_suffix('"'))
    .or_else(|| val.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
    .unwrap_or(val)
}

fn resolve_block_slug(
  fence: &SpecdrawFence,
  doc: &Document,
  md_stem: &str,
  ordinal: usize,
) -> String {
  let raw = fence
    .meta_slug
    .as_deref()
    .filter(|s| !s.trim().is_empty())
    .or_else(|| {
      let s = doc.meta.slug.trim();
      (!s.is_empty() && s != "diagram").then_some(s)
    });
  match raw {
    Some(s) => sanitize_slug(s),
    None => sanitize_slug(&format!("{md_stem}-diagram-{ordinal}")),
  }
}

fn sanitize_slug(raw: &str) -> String {
  let mut out = String::with_capacity(raw.len());
  let mut prev_dash = false;
  for ch in raw.trim().chars() {
    if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
      out.push(ch);
      prev_dash = false;
    } else if !prev_dash && !out.is_empty() {
      out.push('-');
      prev_dash = true;
    }
  }
  let trimmed = out.trim_matches('-');
  if trimmed.is_empty() {
    "diagram".to_owned()
  } else {
    trimmed.to_owned()
  }
}

fn resolve_block_out_dir(
  md_parent: &Path,
  cli_out_dir: Option<&Path>,
  fence: &SpecdrawFence,
) -> PathBuf {
  if let Some(meta_dir) = &fence.meta_out_dir {
    let p = PathBuf::from(meta_dir);
    return if p.is_absolute() {
      p
    } else {
      md_parent.join(p)
    };
  }
  if let Some(dir) = cli_out_dir {
    return dir.to_path_buf();
  }
  md_parent.join("diagrams")
}

/// Computes a deterministic 16-hex-char content hash over source IR, themes, and engine version.
fn compute_block_hash(body: &str, themes: &str) -> String {
  let mut h: u64 = 0xcbf2_9ce4_8422_2325;
  let feed = |state: &mut u64, bytes: &[u8]| {
    for &b in bytes {
      *state ^= u64::from(b);
      *state = state.wrapping_mul(0x0100_0000_01b3);
    }
  };
  feed(&mut h, body.trim().as_bytes());
  feed(&mut h, b"\x00");
  feed(&mut h, themes.trim().to_ascii_lowercase().as_bytes());
  feed(&mut h, b"\x00");
  feed(&mut h, specdraw_core::IR_VERSION.as_bytes());
  feed(&mut h, b"\x00");
  feed(&mut h, env!("CARGO_PKG_VERSION").as_bytes());
  format!("{h:016x}")
}

fn inject_svg_hash_comment(svg: &str, hash: &str) -> String {
  let marker = format!("{SVG_HASH_PREFIX}{hash}{SVG_HASH_SUFFIX}");
  if let Some(idx) = svg.rfind("</svg>") {
    let mut out = String::with_capacity(svg.len() + marker.len() + 1);
    out.push_str(&svg[..idx]);
    out.push_str(&marker);
    out.push_str(&svg[idx..]);
    out
  } else {
    format!("{svg}{marker}")
  }
}

fn svg_has_matching_hash(path: &Path, expected_hash: &str) -> bool {
  let Ok(content) = fs::read_to_string(path) else {
    return false;
  };
  let needle = format!("{SVG_HASH_PREFIX}{expected_hash}{SVG_HASH_SUFFIX}");
  content.contains(&needle)
}

fn canonicalize_best_effort(path: &Path) -> PathBuf {
  if let Ok(abs) = fs::canonicalize(path) {
    return abs;
  }
  let mut tail = Vec::new();
  let mut cur = path;
  while let Some(parent) = cur.parent() {
    if let Some(name) = cur.file_name() {
      tail.push(name.to_os_string());
    }
    if !parent.as_os_str().is_empty()
      && let Ok(mut base) = fs::canonicalize(parent)
    {
      for part in tail.into_iter().rev() {
        base.push(part);
      }
      return base;
    }
    cur = parent;
  }
  path.to_path_buf()
}

fn relative_url_dir(md_parent: &Path, out_dir: &Path) -> String {
  let from_abs = canonicalize_best_effort(md_parent);
  let to_abs = canonicalize_best_effort(out_dir);
  let rel = compute_relative_path(&from_abs, &to_abs);
  let raw = rel.to_string_lossy().replace('\\', "/");
  let cleaned = raw.trim_end_matches('/');
  if cleaned.is_empty() || cleaned == "." {
    ".".to_owned()
  } else if cleaned.starts_with('.') || cleaned.starts_with('/') {
    cleaned.to_owned()
  } else {
    format!("./{cleaned}")
  }
}

fn compute_relative_path(from: &Path, to: &Path) -> PathBuf {
  let from_parts: Vec<_> = from.components().collect();
  let to_parts: Vec<_> = to.components().collect();
  let mut common = 0usize;
  while common < from_parts.len()
    && common < to_parts.len()
    && from_parts[common] == to_parts[common]
  {
    common += 1;
  }
  let mut out = PathBuf::new();
  for _ in common..from_parts.len() {
    out.push("..");
  }
  for part in &to_parts[common..] {
    out.push(part.as_os_str());
  }
  if out.as_os_str().is_empty() {
    PathBuf::from(".")
  } else {
    out
  }
}

fn build_managed_embed(
  doc: &Document,
  slug: &str,
  hash: &str,
  rel_dir: &str,
  variants: &[(Option<&'static str>, specdraw_core::ir::ThemePreset)],
  mode: EmbedMode,
) -> String {
  let alt = doc.effective_alt();
  let caption = doc.effective_caption();
  let has_light = variants.iter().any(|(s, _)| *s == Some("light"));
  let has_dark = variants.iter().any(|(s, _)| *s == Some("dark"));
  let primary_file = if has_light {
    format!("{rel_dir}/{slug}.light.svg")
  } else {
    match variants.first().and_then(|(s, _)| *s) {
      Some(s) => format!("{rel_dir}/{slug}.{s}.svg"),
      None => format!("{rel_dir}/{slug}.svg"),
    }
  };
  let dark_file = format!("{rel_dir}/{slug}.dark.svg");

  let header = format!("{MANAGED_BEGIN_PREFIX}slug=\"{slug}\" hash=\"{hash}\" -->");
  let body = match mode {
    EmbedMode::DioxusPress => {
      let esc_alt = alt.replace(['[', ']'], " ").replace('\n', " ");
      let esc_cap = caption.replace('"', "'").replace('\n', " ");
      format!("![{esc_alt}]({primary_file} \"{esc_cap}\")")
    }
    EmbedMode::Picture => {
      let esc_alt = escape_html_attr(&alt);
      let esc_cap = escape_html_attr(&caption);
      if has_light && has_dark {
        format!(
          "<picture>\n  <source media=\"(prefers-color-scheme: dark)\" srcset=\"{dark_file}\">\n  <img src=\"{primary_file}\" alt=\"{esc_alt}\" title=\"{esc_cap}\">\n</picture>"
        )
      } else {
        format!("<img src=\"{primary_file}\" alt=\"{esc_alt}\" title=\"{esc_cap}\">")
      }
    }
  };

  format!("{header}\n{body}\n{MANAGED_END_MARKER}")
}

fn escape_html_attr(raw: &str) -> String {
  let mut out = String::with_capacity(raw.len());
  for ch in raw.chars() {
    match ch {
      '&' => out.push_str("&amp;"),
      '"' => out.push_str("&quot;"),
      '<' => out.push_str("&lt;"),
      '>' => out.push_str("&gt;"),
      '\n' | '\r' => out.push(' '),
      _ => out.push(ch),
    }
  }
  out
}

fn find_managed_span(markdown: &str, after_fence_byte: usize) -> Option<ManagedSpan> {
  let tail = markdown.get(after_fence_byte..)?;
  let ws_len = tail
    .bytes()
    .take_while(|&b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
    .count();
  let rest = &tail[ws_len..];
  if !rest.starts_with(MANAGED_BEGIN_PREFIX) {
    return None;
  }
  let end_rel = rest.find(MANAGED_END_MARKER)?;
  let start_byte = after_fence_byte + ws_len;
  let end_byte = start_byte + end_rel + MANAGED_END_MARKER.len();
  Some(ManagedSpan {
    start_byte,
    end_byte,
    existing_text: markdown[start_byte..end_byte].to_owned(),
  })
}

fn apply_byte_edits(source: &str, edits: &[(usize, usize, String)]) -> String {
  let mut sorted = edits.to_vec();
  sorted.sort_by_key(|(start, _, _)| *start);
  let mut out = String::with_capacity(source.len() + 256);
  let mut cursor = 0usize;
  for (start, end, replacement) in sorted {
    if start >= cursor && end <= source.len() {
      out.push_str(&source[cursor..start]);
      out.push_str(&replacement);
      cursor = end;
    }
  }
  out.push_str(&source[cursor..]);
  out
}

fn offset_report_lines(report: &mut ValidationReport, body_start_line: usize) {
  for diag in &mut report.diagnostics {
    if let Some(line) = diag.line {
      diag.line = Some(body_start_line.saturating_sub(1) + line);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn extracts_specdraw_fences_with_meta_and_ignores_nested_examples() {
    let md = r#"# Architecture Docs

````markdown
```specdraw slug=nested-example
version: "0.1"
```
````

```specdraw slug="order-flow" theme=both embed=dioxuspress
version: "0.1"
meta:
  title: "Order"
diagram:
  kind: "flowchart"
  nodes: []
```

```specdraw skip
not parsed
```
"#;
    let fences = extract_specdraw_fences(md).expect("extract fences");
    assert_eq!(fences.len(), 2);
    assert_eq!(fences[0].meta_slug.as_deref(), Some("order-flow"));
    assert_eq!(fences[0].meta_theme.as_deref(), Some("both"));
    assert_eq!(fences[0].meta_embed, Some(EmbedMode::DioxusPress));
    assert!(!fences[0].skip);
    assert!(fences[0].body.contains("title: \"Order\""));
    assert!(fences[1].skip);
  }

  #[test]
  fn hash_injection_and_managed_span_roundtrip_idempotently() {
    let svg = "<svg viewBox=\"0 0 100 100\"><rect/></svg>";
    let h = compute_block_hash("version: \"0.1\"", "both");
    let tagged = inject_svg_hash_comment(svg, &h);
    assert!(tagged.ends_with("</svg>"));
    assert!(tagged.contains(&format!("{SVG_HASH_PREFIX}{h}{SVG_HASH_SUFFIX}")));

    let doc = Document::from_yaml(include_str!(
      "../../../fixtures/flowchart-ecommerce.specdraw.yaml"
    ))
    .expect("parse fixture");
    let variants = resolve_theme_variants("both", doc.theme.preset).expect("variants");
    let embed = build_managed_embed(
      &doc,
      "order-flow",
      &h,
      "./diagrams",
      &variants,
      EmbedMode::Picture,
    );
    assert!(embed.contains("<picture>"));
    assert!(embed.contains("./diagrams/order-flow.dark.svg"));
    assert!(embed.contains("./diagrams/order-flow.light.svg"));

    let dp_embed = build_managed_embed(
      &doc,
      "order-flow",
      &h,
      "./diagrams",
      &variants,
      EmbedMode::DioxusPress,
    );
    assert!(dp_embed.contains("](./diagrams/order-flow.light.svg \""));
  }
}
