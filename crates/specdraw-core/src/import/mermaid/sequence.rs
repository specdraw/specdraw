//! Mermaid `sequenceDiagram` importer to IR v0.1 [`SequenceDiagram`].

use std::collections::HashMap;

use crate::ir::{
  CanvasConfig, Diagram, Document, EdgeMarker, MessageKind, Meta, NotePosition, Overrides,
  Participant, ParticipantKind, SeqBranch, SeqDivider, SeqEvent, SeqGroup, SeqGroupKind,
  SeqMessage, SeqNote, SequenceDiagram, ThemeConfig, Tone, default_ir_version,
};

use super::{
  ImportError, ImportWarning, MermaidImportOptions, MermaidImportResult, MermaidKind, SourceLine,
  normalize_multiline_text, slugify, split_label_and_subtitle, strip_prefix_ci, unquote_label,
};

enum SeqFrame {
  Group {
    kind: SeqGroupKind,
    label: String,
    main_events: Vec<SeqEvent>,
    else_branches: Vec<SeqBranch>,
    in_branch: bool,
  },
  /// Flattened container (`rect` or `box`) whose contents remain in the parent scope.
  Passthrough,
}

const SEQ_TONES: [Tone; 6] = [
  Tone::Slate,
  Tone::Blue,
  Tone::Purple,
  Tone::Green,
  Tone::Amber,
  Tone::Teal,
];

pub(super) fn parse_sequence(
  body: &[SourceLine],
  frontmatter_title: Option<String>,
  options: &MermaidImportOptions,
) -> Result<MermaidImportResult, ImportError> {
  let mut warnings = Vec::new();
  let mut doc_title = frontmatter_title;
  let mut autonumber = false;

  let mut participants: Vec<Participant> = Vec::new();
  let mut participant_idx: HashMap<String, usize> = HashMap::new();
  let mut root_events: Vec<SeqEvent> = Vec::new();
  let mut stack: Vec<SeqFrame> = Vec::new();

  for src_line in body {
    let trimmed = src_line.text.trim();
    if trimmed.is_empty() {
      continue;
    }

    if trimmed.eq_ignore_ascii_case("autonumber") {
      autonumber = true;
      continue;
    }

    if let Some(rest) =
      strip_prefix_ci(trimmed, "title:").or_else(|| strip_prefix_ci(trimmed, "acctitle:"))
    {
      let val = unquote_label(rest);
      if doc_title.is_none() && !val.is_empty() {
        doc_title = Some(val);
      }
      continue;
    }
    if strip_prefix_ci(trimmed, "accdescr:").is_some() {
      continue;
    }

    if trimmed.starts_with("==") && trimmed.ends_with("==") && trimmed.len() > 4 {
      let label = trimmed[2..trimmed.len() - 2].trim().to_owned();
      if !label.is_empty() {
        push_seq_event(
          &mut root_events,
          &mut stack,
          SeqEvent::Divider(SeqDivider { label }),
        );
      }
      continue;
    }

    if strip_prefix_ci(trimmed, "box ").is_some() || trimmed.eq_ignore_ascii_case("box") {
      warnings.push(ImportWarning::new(
        src_line.line_no,
        "SEQUENCE_BOX_UNWRAPPED",
        "Mermaid `box` grouping is unwrapped; participants are preserved in order.",
      ));
      stack.push(SeqFrame::Passthrough);
      continue;
    }

    if strip_prefix_ci(trimmed, "rect ").is_some() || trimmed.eq_ignore_ascii_case("rect") {
      warnings.push(ImportWarning::new(
        src_line.line_no,
        "SEQUENCE_RECT_FLATTENED",
        "Mermaid `rect` background highlight is flattened; nested events are preserved.",
      ));
      stack.push(SeqFrame::Passthrough);
      continue;
    }

    let decl_line = strip_prefix_ci(trimmed, "create ").map_or(trimmed, str::trim);
    if let Some(rest) = strip_prefix_ci(decl_line, "participant ") {
      register_declared_participant(
        rest,
        ParticipantKind::Service,
        &mut participants,
        &mut participant_idx,
      );
      continue;
    }
    if let Some(rest) = strip_prefix_ci(decl_line, "actor ") {
      register_declared_participant(
        rest,
        ParticipantKind::Actor,
        &mut participants,
        &mut participant_idx,
      );
      continue;
    }
    if let Some(rest) = strip_prefix_ci(decl_line, "database ") {
      register_declared_participant(
        rest,
        ParticipantKind::Database,
        &mut participants,
        &mut participant_idx,
      );
      continue;
    }
    if let Some(rest) = strip_prefix_ci(decl_line, "queue ") {
      register_declared_participant(
        rest,
        ParticipantKind::Queue,
        &mut participants,
        &mut participant_idx,
      );
      continue;
    }
    if strip_prefix_ci(trimmed, "destroy ").is_some()
      || strip_prefix_ci(trimmed, "link ").is_some()
      || strip_prefix_ci(trimmed, "links ").is_some()
      || strip_prefix_ci(trimmed, "properties ").is_some()
    {
      warnings.push(ImportWarning::new(
        src_line.line_no,
        "SEQUENCE_DIRECTIVE_SKIPPED",
        format!(
          "Skipped unsupported sequence directive `{}`.",
          trimmed.split_whitespace().next().unwrap_or("directive")
        ),
      ));
      continue;
    }

    if let Some(rest) = strip_prefix_ci(trimmed, "activate ") {
      let target = rest.trim();
      ensure_participant(target, &mut participants, &mut participant_idx);
      if !attach_activation_flag(&mut root_events, &mut stack, target, true) {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "ORPHAN_ACTIVATE",
          format!("`activate {target}` had no immediately preceding message to attach to."),
        ));
      }
      continue;
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "deactivate ") {
      let target = rest.trim();
      ensure_participant(target, &mut participants, &mut participant_idx);
      if !attach_activation_flag(&mut root_events, &mut stack, target, false) {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "ORPHAN_DEACTIVATE",
          format!("`deactivate {target}` had no immediately preceding message to attach to."),
        ));
      }
      continue;
    }

    if let Some((kind, label)) = parse_seq_group_open(trimmed) {
      stack.push(SeqFrame::Group {
        kind,
        label,
        main_events: Vec::new(),
        else_branches: Vec::new(),
        in_branch: false,
      });
      continue;
    }

    if let Some(branch_label) = parse_seq_branch(trimmed) {
      if let Some(SeqFrame::Group {
        else_branches,
        in_branch,
        ..
      }) = stack.last_mut()
      {
        else_branches.push(SeqBranch {
          label: branch_label,
          events: Vec::new(),
        });
        *in_branch = true;
      } else {
        warnings.push(ImportWarning::new(
          src_line.line_no,
          "UNMATCHED_BRANCH",
          format!("Ignoring `{trimmed}` outside a combined fragment."),
        ));
      }
      continue;
    }

    if trimmed.eq_ignore_ascii_case("end") {
      match stack.pop() {
        Some(SeqFrame::Group {
          kind,
          label,
          main_events,
          else_branches,
          ..
        }) => {
          let non_empty_branches: Vec<SeqBranch> = else_branches
            .into_iter()
            .filter(|b| !b.events.is_empty())
            .collect();
          if main_events.is_empty() && non_empty_branches.is_empty() {
            warnings.push(ImportWarning::new(
              src_line.line_no,
              "EMPTY_GROUP_DROPPED",
              format!("Dropped empty sequence fragment '{label}'."),
            ));
          } else {
            push_seq_event(
              &mut root_events,
              &mut stack,
              SeqEvent::Group(SeqGroup {
                id: None,
                kind,
                label,
                events: main_events,
                else_branches: non_empty_branches,
              }),
            );
          }
        }
        Some(SeqFrame::Passthrough) => {}
        None => {
          warnings.push(ImportWarning::new(
            src_line.line_no,
            "UNMATCHED_END",
            "Ignoring stray `end` with no matching sequence block.",
          ));
        }
      }
      continue;
    }

    if let Some(note) = parse_seq_note(trimmed) {
      for p in &note.over {
        ensure_participant(p, &mut participants, &mut participant_idx);
      }
      push_seq_event(&mut root_events, &mut stack, SeqEvent::Note(note));
      continue;
    }

    if let Some(msg) = parse_seq_message(trimmed) {
      ensure_participant(&msg.from, &mut participants, &mut participant_idx);
      ensure_participant(&msg.to, &mut participants, &mut participant_idx);
      push_seq_event(&mut root_events, &mut stack, SeqEvent::Message(msg));
      continue;
    }

    warnings.push(ImportWarning::new(
      src_line.line_no,
      "UNPARSED_STATEMENT",
      format!("Skipped unrecognized sequence statement: `{trimmed}`"),
    ));
  }

  while let Some(frame) = stack.pop() {
    if let SeqFrame::Group {
      kind,
      label,
      main_events,
      else_branches,
      ..
    } = frame
    {
      warnings.push(ImportWarning::new(
        body.last().map_or(1, |l| l.line_no),
        "UNCLOSED_GROUP",
        format!("Auto-closed unclosed sequence fragment '{label}'."),
      ));
      let non_empty_branches: Vec<SeqBranch> = else_branches
        .into_iter()
        .filter(|b| !b.events.is_empty())
        .collect();
      if !main_events.is_empty() || !non_empty_branches.is_empty() {
        push_seq_event(
          &mut root_events,
          &mut stack,
          SeqEvent::Group(SeqGroup {
            id: None,
            kind,
            label,
            events: main_events,
            else_branches: non_empty_branches,
          }),
        );
      }
    }
  }

  if participants.is_empty() || root_events.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "sequenceDiagram must contain at least one participant and one event".into(),
    });
  }

  if !options.enhance {
    for (i, p) in participants.iter_mut().enumerate() {
      if p.tone.is_none() {
        p.tone = Some(SEQ_TONES[i % SEQ_TONES.len()]);
      }
    }
  }

  let title = options
    .title
    .clone()
    .or(doc_title)
    .unwrap_or_else(|| "Imported Mermaid Sequence Diagram".to_owned());
  let slug = options
    .slug
    .clone()
    .unwrap_or_else(|| slugify(&title, "mermaid-sequence"));

  let document = Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some("Imported from Mermaid sequenceDiagram".to_owned()),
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
    diagram: Diagram::Sequence(SequenceDiagram {
      autonumber,
      participants,
      events: root_events,
    }),
    overrides: Overrides::default(),
  };

  Ok(MermaidImportResult {
    document,
    source_kind: MermaidKind::Sequence,
    warnings,
  })
}

fn register_declared_participant(
  rest: &str,
  default_kind: ParticipantKind,
  participants: &mut Vec<Participant>,
  participant_idx: &mut HashMap<String, usize>,
) {
  let mut kind = default_kind;
  let core = if let Some(meta_pos) = rest.find("@{") {
    let meta_str = rest[meta_pos..].to_ascii_lowercase();
    if meta_str.contains("database") || meta_str.contains("db") {
      kind = ParticipantKind::Database;
    } else if meta_str.contains("queue") {
      kind = ParticipantKind::Queue;
    } else if meta_str.contains("actor") {
      kind = ParticipantKind::Actor;
    } else if meta_str.contains("boundary") || meta_str.contains("client") {
      kind = ParticipantKind::Client;
    }
    rest[..meta_pos].trim()
  } else {
    rest.trim()
  };

  let (id, raw_label) = split_participant_as(core);
  if id.is_empty() {
    return;
  }
  let (label, subtitle) = split_label_and_subtitle(&raw_label);
  let final_label = if label.is_empty() { id.clone() } else { label };

  if let Some(&idx) = participant_idx.get(&id) {
    participants[idx].label = final_label;
    if subtitle.is_some() {
      participants[idx].subtitle = subtitle;
    }
    participants[idx].kind = kind;
  } else {
    let idx = participants.len();
    participant_idx.insert(id.clone(), idx);
    participants.push(Participant {
      id,
      label: final_label,
      subtitle,
      kind,
      tone: None,
    });
  }
}

fn split_participant_as(s: &str) -> (String, String) {
  let lower = s.to_ascii_lowercase();
  if let Some(pos) = lower.find(" as ") {
    let id = unquote_label(&s[..pos]);
    let alias = s[pos + 4..].trim().to_owned();
    (id, alias)
  } else {
    let id = unquote_label(s);
    (id.clone(), id)
  }
}

fn ensure_participant(
  id: &str,
  participants: &mut Vec<Participant>,
  participant_idx: &mut HashMap<String, usize>,
) {
  let clean = id.trim();
  if clean.is_empty() || participant_idx.contains_key(clean) {
    return;
  }
  let idx = participants.len();
  participant_idx.insert(clean.to_owned(), idx);
  participants.push(Participant {
    id: clean.to_owned(),
    label: clean.to_owned(),
    subtitle: None,
    kind: ParticipantKind::Service,
    tone: None,
  });
}

fn current_seq_events_mut<'a>(
  root_events: &'a mut Vec<SeqEvent>,
  stack: &'a mut [SeqFrame],
) -> &'a mut Vec<SeqEvent> {
  for frame in stack.iter_mut().rev() {
    if let SeqFrame::Group {
      main_events,
      else_branches,
      in_branch,
      ..
    } = frame
    {
      if *in_branch && let Some(last_branch) = else_branches.last_mut() {
        return &mut last_branch.events;
      }
      return main_events;
    }
  }
  root_events
}

fn push_seq_event(root_events: &mut Vec<SeqEvent>, stack: &mut [SeqFrame], ev: SeqEvent) {
  current_seq_events_mut(root_events, stack).push(ev);
}

fn attach_activation_flag(
  root_events: &mut Vec<SeqEvent>,
  stack: &mut [SeqFrame],
  target: &str,
  activate: bool,
) -> bool {
  let events = current_seq_events_mut(root_events, stack);
  for ev in events.iter_mut().rev() {
    if let SeqEvent::Message(msg) = ev {
      if activate && msg.to == target {
        msg.activate = true;
        return true;
      }
      if !activate && (msg.from == target || msg.to == target) {
        msg.deactivate = true;
        return true;
      }
      break;
    }
  }
  false
}

fn parse_seq_group_open(line: &str) -> Option<(SeqGroupKind, String)> {
  let keywords: &[(&str, SeqGroupKind)] = &[
    ("alt", SeqGroupKind::Alt),
    ("opt", SeqGroupKind::Opt),
    ("loop", SeqGroupKind::Loop),
    ("par", SeqGroupKind::Par),
    ("critical", SeqGroupKind::Critical),
    ("break", SeqGroupKind::Break),
  ];
  for &(kw, kind) in keywords {
    if let Some(rest) = strip_prefix_ci(line, kw)
      && (rest.is_empty() || rest.starts_with(char::is_whitespace))
    {
      let lbl = rest.trim();
      let label = if lbl.is_empty() {
        kw.to_owned()
      } else {
        lbl.to_owned()
      };
      return Some((kind, label));
    }
  }
  None
}

fn parse_seq_branch(line: &str) -> Option<String> {
  for kw in ["else", "and", "option"] {
    if let Some(rest) = strip_prefix_ci(line, kw)
      && (rest.is_empty() || rest.starts_with(char::is_whitespace))
    {
      let lbl = rest.trim();
      let label = if lbl.is_empty() {
        kw.to_owned()
      } else {
        lbl.to_owned()
      };
      return Some(label);
    }
  }
  None
}

fn parse_seq_note(line: &str) -> Option<SeqNote> {
  let rest = strip_prefix_ci(line, "note ")?.trim();
  let (position, after_pos) = if let Some(r) = strip_prefix_ci(rest, "over ") {
    (NotePosition::Over, r)
  } else if let Some(r) = strip_prefix_ci(rest, "left of ") {
    (NotePosition::Left, r)
  } else {
    let r = strip_prefix_ci(rest, "right of ")?;
    (NotePosition::Right, r)
  };

  let (targets_raw, text_raw) = after_pos.split_once(':')?;
  let over: Vec<String> = targets_raw
    .split(',')
    .map(|s| s.trim().to_owned())
    .filter(|s| !s.is_empty())
    .collect();
  if over.is_empty() {
    return None;
  }
  let lines = normalize_multiline_text(text_raw);
  let text = if lines.is_empty() {
    text_raw.trim().to_owned()
  } else {
    lines.join("\n")
  };
  Some(SeqNote {
    over,
    position,
    text,
  })
}

fn parse_seq_message(line: &str) -> Option<SeqMessage> {
  let (arrow_part, label_part) = match line.split_once(':') {
    Some((lhs, rhs)) => (lhs.trim(), rhs.trim()),
    None => (line.trim(), ""),
  };

  let arrows: &[(&str, MessageKind, Option<EdgeMarker>)] = &[
    ("<<-->>", MessageKind::Return, Some(EdgeMarker::Arrow)),
    ("<<->>", MessageKind::Sync, Some(EdgeMarker::Arrow)),
    ("-->>", MessageKind::Return, None),
    ("->>", MessageKind::Sync, None),
    ("--)", MessageKind::Async, None),
    ("-)", MessageKind::Async, None),
    ("--x", MessageKind::Error, None),
    ("-x", MessageKind::Error, None),
    ("-->", MessageKind::Return, None),
    ("->", MessageKind::Sync, None),
  ];

  let mut best: Option<(usize, &str, MessageKind, Option<EdgeMarker>)> = None;
  for &(tok, kind, start_marker) in arrows {
    if let Some(pos) = arrow_part.find(tok) {
      let better = match best {
        None => true,
        Some((best_pos, best_tok, _, _)) => {
          pos < best_pos || (pos == best_pos && tok.len() > best_tok.len())
        }
      };
      if better {
        best = Some((pos, tok, kind, start_marker));
      }
    }
  }

  let (pos, tok, kind, start_marker) = best?;
  let from = arrow_part[..pos].trim().to_owned();
  let mut rhs = arrow_part[pos + tok.len()..].trim();
  let mut activate = false;
  let mut deactivate = false;
  if let Some(stripped) = rhs.strip_prefix('+') {
    activate = true;
    rhs = stripped.trim();
  } else if let Some(stripped) = rhs.strip_prefix('-') {
    deactivate = true;
    rhs = stripped.trim();
  }
  let to = rhs.to_owned();
  if from.is_empty() || to.is_empty() {
    return None;
  }

  let lines = normalize_multiline_text(label_part);
  let label = if lines.is_empty() {
    String::new()
  } else {
    lines.join(" / ")
  };

  Some(SeqMessage {
    id: None,
    from,
    to,
    label,
    kind,
    activate,
    deactivate,
    tone: None,
    color: None,
    animated: None,
    line_style: None,
    start_marker,
    end_marker: None,
  })
}
