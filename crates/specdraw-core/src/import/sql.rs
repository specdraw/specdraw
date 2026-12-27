//! Zero-dependency deterministic SQL DDL -> IR v0.1 [`ErDiagram`] importer.
//!
//! Supports PostgreSQL, MySQL / MariaDB, and SQLite DDL (`CREATE TABLE`, `ALTER TABLE`,
//! `CREATE UNIQUE INDEX`, MySQL `COMMENT`, and PostgreSQL `COMMENT ON TABLE/COLUMN`),
//! automatically inferring Crow's-Foot cardinality (`1:1`, `1:0..1`, `0..1:0..1`, `1:0..*`,
//! `0..1:0..*`), identifying constraints, multi-schema grouping, and M:N join tables.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::ir::{
  CanvasConfig, Cardinality, Diagram, DiagramKind, Document, ErColumn, ErDiagram, ErEntity,
  ErGroup, ErKeyKind, ErRelation, FlowDirection, Meta, Overrides, ThemeConfig, Tone,
  default_ir_version,
};

use super::mermaid::{GROUP_TONES, sanitize_id};
use super::{
  ImportError, ImportOptions, ImportResult, ImportSourceFormat, ImportWarning, derive_import_slug,
  ensure_compatible_target,
};

// ============================================================================
// Public Entry Point
// ============================================================================

/// Imports PostgreSQL / MySQL / SQLite SQL DDL into a canonical [`ErDiagram`] [`Document`].
pub fn import_sql(input: &str, options: &ImportOptions) -> Result<ImportResult, ImportError> {
  if input.trim().is_empty() {
    return Err(ImportError::EmptyInput);
  }
  ensure_compatible_target(
    ImportSourceFormat::Sql,
    DiagramKind::Er,
    options.target_kind,
  )?;

  let tokens = tokenize_sql(input);
  let statements = split_sql_statements(&tokens);

  let mut state = SqlParseState::default();
  for stmt in statements {
    if stmt.is_empty() {
      continue;
    }
    state.process_statement(stmt);
  }

  if state.tables.is_empty() {
    return Err(ImportError::ParseError {
      line: 1,
      message: "SQL input contains no CREATE TABLE statements".to_owned(),
    });
  }

  let dialect_label = state.dialect.label();
  let (document, warnings) = build_er_document(state, options, dialect_label);

  Ok(ImportResult {
    document,
    source_format: ImportSourceFormat::Sql,
    source_kind: "sql_ddl".to_owned(),
    warnings,
  })
}

// ============================================================================
// SQL Dialect & AST State
// ============================================================================

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum SqlDialectHint {
  #[default]
  Generic,
  Postgres,
  Mysql,
  Sqlite,
}

impl SqlDialectHint {
  const fn label(self) -> &'static str {
    match self {
      Self::Generic => "SQL DDL",
      Self::Postgres => "PostgreSQL DDL",
      Self::Mysql => "MySQL DDL",
      Self::Sqlite => "SQLite DDL",
    }
  }
}

#[derive(Debug, Clone)]
struct ParsedColumn {
  name: String,
  data_type: String,
  is_pk: bool,
  is_unique: bool,
  not_null: bool,
  note: Option<String>,
}

#[derive(Debug, Clone)]
struct ParsedForeignKey {
  src_cols: Vec<String>,
  ref_schema: Option<String>,
  ref_table: String,
  ref_cols: Vec<String>,
  line: usize,
}

#[derive(Debug, Clone)]
struct ParsedTable {
  schema: Option<String>,
  name: String,
  comment: Option<String>,
  columns: Vec<ParsedColumn>,
  pk_cols: Vec<String>,
  unique_sets: Vec<Vec<String>>,
  foreign_keys: Vec<ParsedForeignKey>,
}

impl ParsedTable {
  fn find_col_mut(&mut self, name: &str) -> Option<&mut ParsedColumn> {
    self
      .columns
      .iter_mut()
      .find(|c| c.name.eq_ignore_ascii_case(name))
  }

  fn find_col(&self, name: &str) -> Option<&ParsedColumn> {
    self
      .columns
      .iter()
      .find(|c| c.name.eq_ignore_ascii_case(name))
  }

  fn add_pk_cols(&mut self, cols: &[String]) {
    for c in cols {
      if let Some(col) = self.find_col_mut(c) {
        col.is_pk = true;
        col.not_null = true;
      }
      if !self.pk_cols.iter().any(|p| p.eq_ignore_ascii_case(c)) {
        self.pk_cols.push(c.clone());
      }
    }
  }

  fn add_unique_set(&mut self, cols: Vec<String>) {
    if cols.is_empty() {
      return;
    }
    if cols.len() == 1
      && let Some(col) = self.find_col_mut(&cols[0])
    {
      col.is_unique = true;
    }
    self.unique_sets.push(cols);
  }
}

#[derive(Default)]
struct SqlParseState {
  tables: Vec<ParsedTable>,
  /// Lookup from lowercase `"schema.table"` or `"table"` -> index in `tables`.
  table_lookup: HashMap<String, usize>,
  warnings: Vec<ImportWarning>,
  dialect: SqlDialectHint,
}

impl SqlParseState {
  fn record_dialect(&mut self, hint: SqlDialectHint) {
    if self.dialect == SqlDialectHint::Generic && hint != SqlDialectHint::Generic {
      self.dialect = hint;
    }
  }

  fn find_table_idx(&self, schema: Option<&str>, name: &str) -> Option<usize> {
    let lower_name = name.to_ascii_lowercase();
    if let Some(s) = schema {
      let full = format!("{}.{lower_name}", s.to_ascii_lowercase());
      if let Some(&idx) = self.table_lookup.get(&full) {
        return Some(idx);
      }
    }
    self.table_lookup.get(&lower_name).copied()
  }

  fn register_table(&mut self, table: ParsedTable) {
    let idx = self.tables.len();
    let lower_name = table.name.to_ascii_lowercase();
    if let Some(schema) = &table.schema {
      let full = format!("{}.{lower_name}", schema.to_ascii_lowercase());
      self.table_lookup.insert(full, idx);
    }
    self.table_lookup.entry(lower_name).or_insert(idx);
    self.tables.push(table);
  }

  fn process_statement(&mut self, stmt: &[SqlToken]) {
    if stmt.is_empty() {
      return;
    }
    if stmt[0].is_kw("CREATE") {
      self.parse_create(stmt);
    } else if stmt[0].is_kw("ALTER") {
      self.parse_alter(stmt);
    } else if stmt[0].is_kw("COMMENT") {
      self.parse_comment_on(stmt);
    } else if stmt[0].is_kw("PRAGMA") {
      self.record_dialect(SqlDialectHint::Sqlite);
    }
  }

  fn parse_create(&mut self, stmt: &[SqlToken]) {
    let mut i = 1usize;
    let mut is_unique = false;
    while i < stmt.len() {
      if stmt[i].is_kw("UNIQUE") {
        is_unique = true;
        i += 1;
      } else if stmt[i].is_kw("UNLOGGED") {
        self.record_dialect(SqlDialectHint::Postgres);
        i += 1;
      } else if matches_any_kw(
        &stmt[i],
        &[
          "OR",
          "REPLACE",
          "TEMP",
          "TEMPORARY",
          "GLOBAL",
          "LOCAL",
          "EXTERNAL",
        ],
      ) {
        i += 1;
      } else {
        break;
      }
    }

    if i >= stmt.len() {
      return;
    }

    if stmt[i].is_kw("TABLE") {
      self.parse_create_table(stmt, i + 1);
    } else if stmt[i].is_kw("INDEX") && is_unique {
      self.parse_create_unique_index(stmt, i + 1);
    }
  }

  fn parse_create_table(&mut self, stmt: &[SqlToken], mut i: usize) {
    // Skip optional `IF NOT EXISTS`.
    if i + 2 < stmt.len()
      && stmt[i].is_kw("IF")
      && stmt[i + 1].is_kw("NOT")
      && stmt[i + 2].is_kw("EXISTS")
    {
      i += 3;
    }

    let Some((schema, name, next_i)) = parse_qualified_name(stmt, i) else {
      return;
    };
    i = next_i;

    // Detect backtick identifier usage as MySQL hint.
    if stmt
      .get(i.saturating_sub(1))
      .is_some_and(|t| t.quote == QuoteStyle::Backtick)
    {
      self.record_dialect(SqlDialectHint::Mysql);
    }

    // Locate the opening `(` of the column/constraint list.
    let Some(open_idx) = stmt[i..]
      .iter()
      .position(|t| t.is_punct('('))
      .map(|p| i + p)
    else {
      return;
    };
    let Some(close_idx) = find_matching_paren(stmt, open_idx) else {
      self.warnings.push(ImportWarning::new(
        stmt[open_idx].line,
        "SQL_UNCLOSED_TABLE",
        format!("Table '{name}' has an unclosed column list."),
      ));
      return;
    };

    let mut table = ParsedTable {
      schema,
      name,
      comment: None,
      columns: Vec::new(),
      pk_cols: Vec::new(),
      unique_sets: Vec::new(),
      foreign_keys: Vec::new(),
    };

    let body = &stmt[open_idx + 1..close_idx];
    for item in split_top_level_commas(body) {
      if item.is_empty() {
        continue;
      }
      self.parse_table_item(&mut table, item);
    }

    // Parse trailing table options (e.g., MySQL `ENGINE=InnoDB COMMENT='...'`, SQLite `STRICT`).
    let tail = &stmt[close_idx + 1..];
    self.parse_table_options(&mut table, tail);

    // Ensure any single-column inline PK also lives in `table.pk_cols`.
    let inline_pks: Vec<String> = table
      .columns
      .iter()
      .filter(|c| c.is_pk)
      .map(|c| c.name.clone())
      .collect();
    for pk in inline_pks {
      if !table.pk_cols.iter().any(|p| p.eq_ignore_ascii_case(&pk)) {
        table.pk_cols.push(pk);
      }
    }

    self.register_table(table);
  }

  fn parse_table_options(&mut self, table: &mut ParsedTable, tail: &[SqlToken]) {
    let mut i = 0usize;
    while i < tail.len() {
      if tail[i].is_kw("ENGINE") || tail[i].is_kw("AUTO_INCREMENT") || tail[i].is_kw("CHARSET") {
        self.record_dialect(SqlDialectHint::Mysql);
      } else if tail[i].is_kw("STRICT") || tail[i].is_kw("WITHOUT") {
        self.record_dialect(SqlDialectHint::Sqlite);
      } else if tail[i].is_kw("COMMENT") {
        self.record_dialect(SqlDialectHint::Mysql);
        let mut j = i + 1;
        if j < tail.len() && tail[j].is_punct('=') {
          j += 1;
        }
        if let Some(SqlToken {
          kind: SqlTokenKind::StringLit(text),
          ..
        }) = tail.get(j)
        {
          let cleaned = text.trim();
          if !cleaned.is_empty() {
            table.comment = Some(cleaned.to_owned());
          }
          i = j + 1;
          continue;
        }
      }
      i += 1;
    }
  }

  fn parse_table_item(&mut self, table: &mut ParsedTable, item: &[SqlToken]) {
    let mut i = 0usize;

    // Optional `CONSTRAINT <name>` prefix for table-level constraints.
    let has_constraint_prefix = item[0].is_kw("CONSTRAINT");
    if has_constraint_prefix {
      i += 1;
      if i < item.len() && item[i].as_ident().is_some() && !is_table_constraint_start(&item[i]) {
        i += 1;
      }
    }

    if i >= item.len() {
      return;
    }

    // Table-level constraints & indexes.
    if item[i].is_kw("PRIMARY") && item.get(i + 1).is_some_and(|t| t.is_kw("KEY")) {
      if let Some((cols, _)) = parse_parenthesized_ident_list(item, i + 2) {
        table.add_pk_cols(&cols);
      }
      return;
    }

    if item[i].is_kw("UNIQUE") {
      let mut j = i + 1;
      if j < item.len() && (item[j].is_kw("KEY") || item[j].is_kw("INDEX")) {
        j += 1;
      }
      // Skip optional index/constraint name before `(`.
      while j < item.len() && !item[j].is_punct('(') {
        j += 1;
      }
      if let Some((cols, _)) = parse_parenthesized_ident_list(item, j) {
        table.add_unique_set(cols);
      }
      return;
    }

    if item[i].is_kw("FOREIGN") && item.get(i + 1).is_some_and(|t| t.is_kw("KEY")) {
      if let Some(fk) = parse_foreign_key_clause(item, i + 2) {
        table.foreign_keys.push(fk);
      }
      return;
    }

    if has_constraint_prefix
      || matches_any_kw(
        &item[i],
        &[
          "CHECK", "KEY", "INDEX", "FULLTEXT", "SPATIAL", "EXCLUDE", "LIKE", "PERIOD",
        ],
      )
    {
      return;
    }

    // Otherwise: column definition `<col_name> <data_type> [constraints...]`.
    let Some(col_name) = item[0].as_ident() else {
      return;
    };
    if item[0].quote == QuoteStyle::Backtick {
      self.record_dialect(SqlDialectHint::Mysql);
    }

    let (data_type, mut pos, type_dialect) = parse_column_type(item, 1);
    self.record_dialect(type_dialect);

    let mut col = ParsedColumn {
      name: col_name.to_owned(),
      data_type,
      is_pk: false,
      is_unique: false,
      not_null: false,
      note: None,
    };

    // SERIAL / BIGSERIAL / SMALLSERIAL imply NOT NULL in PostgreSQL.
    let upper_dt = col.data_type.to_ascii_uppercase();
    if matches!(upper_dt.as_str(), "SERIAL" | "BIGSERIAL" | "SMALLSERIAL") {
      col.not_null = true;
      self.record_dialect(SqlDialectHint::Postgres);
    }

    // Parse inline column constraints.
    while pos < item.len() {
      if item[pos].is_kw("CONSTRAINT") {
        pos += 1;
        if pos < item.len() && item[pos].as_ident().is_some() {
          pos += 1;
        }
        continue;
      }
      if item[pos].is_kw("PRIMARY") && item.get(pos + 1).is_some_and(|t| t.is_kw("KEY")) {
        col.is_pk = true;
        col.not_null = true;
        col.is_unique = true;
        pos += 2;
        continue;
      }
      if item[pos].is_kw("NOT") && item.get(pos + 1).is_some_and(|t| t.is_kw("NULL")) {
        col.not_null = true;
        pos += 2;
        continue;
      }
      if item[pos].is_kw("NULL") {
        col.not_null = false;
        pos += 1;
        continue;
      }
      if item[pos].is_kw("UNIQUE") {
        col.is_unique = true;
        pos += 1;
        if pos < item.len() && item[pos].is_kw("KEY") {
          pos += 1;
        }
        continue;
      }
      if item[pos].is_kw("AUTOINCREMENT") {
        self.record_dialect(SqlDialectHint::Sqlite);
        pos += 1;
        continue;
      }
      if item[pos].is_kw("AUTO_INCREMENT") {
        self.record_dialect(SqlDialectHint::Mysql);
        pos += 1;
        continue;
      }
      if item[pos].is_kw("COMMENT") {
        self.record_dialect(SqlDialectHint::Mysql);
        if let Some(SqlToken {
          kind: SqlTokenKind::StringLit(text),
          ..
        }) = item.get(pos + 1)
        {
          let cleaned = text.trim();
          if !cleaned.is_empty() {
            col.note = Some(cleaned.to_owned());
          }
          pos += 2;
          continue;
        }
        pos += 1;
        continue;
      }
      if item[pos].is_kw("REFERENCES") {
        let line = item[pos].line;
        if let Some((ref_schema, ref_table, ref_cols, next_pos)) =
          parse_references_target(item, pos + 1)
        {
          table.foreign_keys.push(ParsedForeignKey {
            src_cols: vec![col.name.clone()],
            ref_schema,
            ref_table,
            ref_cols,
            line,
          });
          pos = next_pos;
          continue;
        }
        pos += 1;
        continue;
      }
      if item[pos].is_kw("CHECK") {
        pos += 1;
        if pos < item.len()
          && item[pos].is_punct('(')
          && let Some(close) = find_matching_paren(item, pos)
        {
          pos = close + 1;
        }
        continue;
      }
      if item[pos].is_kw("DEFAULT") {
        pos = skip_default_expr(item, pos + 1);
        continue;
      }
      if item[pos].is_kw("GENERATED") || item[pos].is_kw("AS") {
        pos = skip_generated_clause(item, pos);
        continue;
      }
      pos += 1;
    }

    table.columns.push(col);
  }

  fn parse_alter(&mut self, stmt: &[SqlToken]) {
    if !stmt.get(1).is_some_and(|t| t.is_kw("TABLE")) {
      return;
    }
    let mut i = 2usize;
    if i + 1 < stmt.len() && stmt[i].is_kw("IF") && stmt[i + 1].is_kw("EXISTS") {
      i += 2;
    }
    if i < stmt.len() && stmt[i].is_kw("ONLY") {
      self.record_dialect(SqlDialectHint::Postgres);
      i += 1;
    }
    let Some((schema, name, next_i)) = parse_qualified_name(stmt, i) else {
      return;
    };
    let Some(table_idx) = self.find_table_idx(schema.as_deref(), &name) else {
      return;
    };

    for action in split_top_level_commas(&stmt[next_i..]) {
      if action.is_empty() || !action[0].is_kw("ADD") {
        continue;
      }
      let mut j = 1usize;
      if j < action.len() && action[j].is_kw("CONSTRAINT") {
        j += 1;
        if j < action.len()
          && action[j].as_ident().is_some()
          && !is_table_constraint_start(&action[j])
        {
          j += 1;
        }
      }
      if j >= action.len() {
        continue;
      }
      if action[j].is_kw("FOREIGN") && action.get(j + 1).is_some_and(|t| t.is_kw("KEY")) {
        if let Some(fk) = parse_foreign_key_clause(action, j + 2) {
          self.tables[table_idx].foreign_keys.push(fk);
        }
      } else if action[j].is_kw("PRIMARY") && action.get(j + 1).is_some_and(|t| t.is_kw("KEY")) {
        if let Some((cols, _)) = parse_parenthesized_ident_list(action, j + 2) {
          self.tables[table_idx].add_pk_cols(&cols);
        }
      } else if action[j].is_kw("UNIQUE") {
        let mut k = j + 1;
        if k < action.len() && (action[k].is_kw("KEY") || action[k].is_kw("INDEX")) {
          k += 1;
        }
        while k < action.len() && !action[k].is_punct('(') {
          k += 1;
        }
        if let Some((cols, _)) = parse_parenthesized_ident_list(action, k) {
          self.tables[table_idx].add_unique_set(cols);
        }
      }
    }
  }

  fn parse_comment_on(&mut self, stmt: &[SqlToken]) {
    if !stmt.get(1).is_some_and(|t| t.is_kw("ON")) {
      return;
    }
    self.record_dialect(SqlDialectHint::Postgres);
    let Some(target_kind) = stmt.get(2) else {
      return;
    };
    if target_kind.is_kw("TABLE") {
      let Some((schema, name, next_i)) = parse_qualified_name(stmt, 3) else {
        return;
      };
      if stmt.get(next_i).is_some_and(|t| t.is_kw("IS"))
        && let Some(SqlToken {
          kind: SqlTokenKind::StringLit(text),
          ..
        }) = stmt.get(next_i + 1)
        && let Some(idx) = self.find_table_idx(schema.as_deref(), &name)
      {
        let cleaned = text.trim();
        if !cleaned.is_empty() {
          self.tables[idx].comment = Some(cleaned.to_owned());
        }
      }
    } else if target_kind.is_kw("COLUMN") {
      // `[schema.]table.column IS '...'`
      let mut parts = Vec::new();
      let mut i = 3usize;
      while i < stmt.len() {
        let Some(ident) = stmt[i].as_ident() else {
          break;
        };
        parts.push(ident.to_owned());
        i += 1;
        if i < stmt.len() && stmt[i].is_punct('.') {
          i += 1;
        } else {
          break;
        }
      }
      if parts.len() >= 2
        && stmt.get(i).is_some_and(|t| t.is_kw("IS"))
        && let Some(SqlToken {
          kind: SqlTokenKind::StringLit(text),
          ..
        }) = stmt.get(i + 1)
      {
        let col_name = parts.pop().unwrap_or_default();
        let table_name = parts.pop().unwrap_or_default();
        let schema = parts.pop();
        if let Some(idx) = self.find_table_idx(schema.as_deref(), &table_name)
          && let Some(col) = self.tables[idx].find_col_mut(&col_name)
        {
          let cleaned = text.trim();
          if !cleaned.is_empty() {
            col.note = Some(cleaned.to_owned());
          }
        }
      }
    }
  }

  fn parse_create_unique_index(&mut self, stmt: &[SqlToken], mut i: usize) {
    // Skip `CONCURRENTLY`, `IF NOT EXISTS`, index name, until `ON`.
    while i < stmt.len() && !stmt[i].is_kw("ON") {
      if stmt[i].is_kw("CONCURRENTLY") {
        self.record_dialect(SqlDialectHint::Postgres);
      }
      i += 1;
    }
    if i >= stmt.len() {
      return;
    }
    i += 1; // skip `ON`
    if i < stmt.len() && stmt[i].is_kw("ONLY") {
      i += 1;
    }
    let Some((schema, name, next_i)) = parse_qualified_name(stmt, i) else {
      return;
    };
    let Some(table_idx) = self.find_table_idx(schema.as_deref(), &name) else {
      return;
    };
    // Skip optional `USING btree` before `(`.
    let mut j = next_i;
    while j < stmt.len() && !stmt[j].is_punct('(') {
      j += 1;
    }
    let Some((cols, after_paren)) = parse_parenthesized_ident_list(stmt, j) else {
      return;
    };
    // Partial unique indexes (`WHERE ...`) do not enforce unconditional 1:1 cardinality.
    if stmt[after_paren..].iter().any(|t| t.is_kw("WHERE")) {
      return;
    }
    self.tables[table_idx].add_unique_set(cols);
  }
}

// ============================================================================
// ER Document Construction, Cardinality Inference & Join-Table Detection
// ============================================================================

fn build_er_document(
  mut state: SqlParseState,
  options: &ImportOptions,
  dialect_label: &'static str,
) -> (Document, Vec<ImportWarning>) {
  let mut warnings = std::mem::take(&mut state.warnings);
  let mut seq = 0usize;

  // Assign stable, unique entity IDs for every declared table.
  let mut used_ids: HashSet<String> = HashSet::new();
  let mut table_ids: Vec<String> = Vec::with_capacity(state.tables.len());
  let mut id_by_key: HashMap<String, usize> = HashMap::new();

  // Check whether multiple distinct non-empty schemas exist to decide on `ErGroup` framing.
  let distinct_schemas: BTreeSet<String> = state
    .tables
    .iter()
    .filter_map(|t| t.schema.as_deref())
    .map(str::to_ascii_lowercase)
    .collect();
  let use_schema_groups = distinct_schemas.len() >= 2
    || distinct_schemas
      .iter()
      .any(|s| s != "public" && s != "main" && s != "dbo");

  for (idx, table) in state.tables.iter().enumerate() {
    let raw_id = if use_schema_groups {
      match &table.schema {
        Some(s) => format!("{s}_{}", table.name),
        None => table.name.clone(),
      }
    } else {
      table.name.clone()
    };
    let mut id = sanitize_id(&raw_id, "table", &mut seq).to_ascii_lowercase();
    while !used_ids.insert(id.clone()) {
      seq += 1;
      id = format!("{id}_{seq}");
    }
    if let Some(s) = &table.schema {
      id_by_key.insert(
        format!(
          "{}.{}",
          s.to_ascii_lowercase(),
          table.name.to_ascii_lowercase()
        ),
        idx,
      );
    }
    id_by_key
      .entry(table.name.to_ascii_lowercase())
      .or_insert(idx);
    table_ids.push(id);
  }

  // Synthesize stub entities for any external FK target tables not declared in this script.
  let mut external_stubs: Vec<ParsedTable> = Vec::new();
  let mut external_stub_ids: Vec<String> = Vec::new();
  let mut external_stub_lookup: HashMap<String, usize> = HashMap::new();

  for table in &state.tables {
    for fk in &table.foreign_keys {
      let ref_idx = resolve_table_index(&id_by_key, fk.ref_schema.as_deref(), &fk.ref_table);
      if ref_idx.is_none() {
        let key = match &fk.ref_schema {
          Some(s) => format!(
            "{}.{}",
            s.to_ascii_lowercase(),
            fk.ref_table.to_ascii_lowercase()
          ),
          None => fk.ref_table.to_ascii_lowercase(),
        };
        if let std::collections::hash_map::Entry::Vacant(entry) = external_stub_lookup.entry(key) {
          let stub_idx = external_stubs.len();
          let mut stub_id = sanitize_id(&fk.ref_table, "ext_table", &mut seq).to_ascii_lowercase();
          while !used_ids.insert(stub_id.clone()) {
            seq += 1;
            stub_id = format!("{stub_id}_{seq}");
          }
          let stub_cols: Vec<ParsedColumn> = if fk.ref_cols.is_empty() {
            vec![ParsedColumn {
              name: "id".to_owned(),
              data_type: "bigint".to_owned(),
              is_pk: true,
              is_unique: true,
              not_null: true,
              note: None,
            }]
          } else {
            fk.ref_cols
              .iter()
              .map(|c| ParsedColumn {
                name: c.clone(),
                data_type: "bigint".to_owned(),
                is_pk: true,
                is_unique: true,
                not_null: true,
                note: None,
              })
              .collect()
          };
          external_stubs.push(ParsedTable {
            schema: fk.ref_schema.clone(),
            name: fk.ref_table.clone(),
            comment: Some("External table".to_owned()),
            columns: stub_cols,
            pk_cols: fk.ref_cols.clone(),
            unique_sets: Vec::new(),
            foreign_keys: Vec::new(),
          });
          external_stub_ids.push(stub_id);
          entry.insert(stub_idx);
          warnings.push(ImportWarning::new(
            fk.line,
            "EXTERNAL_REFERENCE",
            format!(
              "Table '{}' references undeclared table '{}'; synthesized stub entity.",
              table.name, fk.ref_table
            ),
          ));
        }
      }
    }
  }

  let declared_count = state.tables.len();
  for (stub, stub_id) in external_stubs.into_iter().zip(external_stub_ids) {
    let idx = state.tables.len();
    if let Some(s) = &stub.schema {
      id_by_key.insert(
        format!(
          "{}.{}",
          s.to_ascii_lowercase(),
          stub.name.to_ascii_lowercase()
        ),
        idx,
      );
    }
    id_by_key
      .entry(stub.name.to_ascii_lowercase())
      .or_insert(idx);
    state.tables.push(stub);
    table_ids.push(stub_id);
  }

  // Count incoming references per table & collect FK column sets per table.
  let total_tables = state.tables.len();
  let mut incoming_count = vec![0usize; total_tables];
  let mut fk_col_sets: Vec<HashSet<String>> = vec![HashSet::new(); total_tables];
  let mut distinct_fk_targets: Vec<HashSet<usize>> = vec![HashSet::new(); total_tables];

  for (child_idx, table) in state.tables.iter().enumerate() {
    for fk in &table.foreign_keys {
      for c in &fk.src_cols {
        fk_col_sets[child_idx].insert(c.to_ascii_lowercase());
      }
      if let Some(parent_idx) =
        resolve_table_index(&id_by_key, fk.ref_schema.as_deref(), &fk.ref_table)
        && parent_idx != child_idx
      {
        incoming_count[parent_idx] += 1;
        distinct_fk_targets[child_idx].insert(parent_idx);
      }
    }
  }

  // Detect M:N associative / join tables deterministically.
  let is_join_table: Vec<bool> = (0..total_tables)
    .map(|idx| {
      if idx >= declared_count {
        return false;
      }
      detect_join_table(
        &state.tables[idx],
        &fk_col_sets[idx],
        distinct_fk_targets[idx].len(),
        incoming_count[idx],
      )
    })
    .collect();

  // Build optional schema `ErGroup`s when multiple/custom schemas exist.
  let mut groups: Vec<ErGroup> = Vec::new();
  let mut group_id_by_schema: BTreeMap<String, String> = BTreeMap::new();
  if use_schema_groups {
    for (gi, schema_lower) in distinct_schemas.iter().enumerate() {
      let gid = format!("schema_{}", sanitize_id(schema_lower, "s", &mut seq));
      groups.push(ErGroup {
        id: gid.clone(),
        title: format!("schema: {schema_lower}"),
        parent: None,
        tone: Some(GROUP_TONES[gi % GROUP_TONES.len()]),
      });
      group_id_by_schema.insert(schema_lower.clone(), gid);
    }
  }

  // Build `ErEntity` nodes.
  let mut entities: Vec<ErEntity> = Vec::with_capacity(total_tables);
  for (idx, table) in state.tables.iter().enumerate() {
    let fk_cols = &fk_col_sets[idx];
    let columns: Vec<ErColumn> = table
      .columns
      .iter()
      .map(|c| {
        let is_fk = fk_cols.contains(&c.name.to_ascii_lowercase());
        let key = if c.is_pk {
          Some(ErKeyKind::Pk)
        } else if is_fk {
          Some(ErKeyKind::Fk)
        } else if c.is_unique {
          Some(ErKeyKind::Uk)
        } else {
          None
        };
        let note = match (&c.note, c.is_pk && is_fk) {
          (Some(n), _) => Some(truncate_label(n, 36)),
          (None, true) => Some("FK".to_owned()),
          (None, false) => None,
        };
        ErColumn {
          name: c.name.clone(),
          data_type: c.data_type.clone(),
          key,
          nullable: !c.not_null && !c.is_pk,
          note,
        }
      })
      .collect();

    let subtitle = table
      .comment
      .as_deref()
      .map(|c| truncate_label(c, 44))
      .or_else(|| {
        if is_join_table[idx] {
          Some("Join Table (M:N)".to_owned())
        } else {
          None
        }
      });

    let group = table
      .schema
      .as_deref()
      .map(str::to_ascii_lowercase)
      .and_then(|s| group_id_by_schema.get(&s).cloned());

    let tone = if idx >= declared_count {
      Some(Tone::Slate)
    } else if is_join_table[idx] {
      Some(Tone::Amber)
    } else if !options.enhance {
      Some(if fk_cols.is_empty() {
        Tone::Blue
      } else if fk_cols.len() >= 2 {
        Tone::Purple
      } else {
        Tone::Teal
      })
    } else {
      None
    };

    entities.push(ErEntity {
      id: table_ids[idx].clone(),
      name: table.name.clone(),
      subtitle,
      group,
      tone,
      columns,
    });
  }

  // Build `ErRelation` edges with Crow's-Foot cardinality inference.
  let mut relations: Vec<ErRelation> = Vec::new();
  let mut seen_relations: HashSet<(usize, usize, Vec<String>)> = HashSet::new();

  for (child_idx, table) in state.tables.iter().enumerate() {
    let pk_set: HashSet<String> = table
      .pk_cols
      .iter()
      .map(|c| c.to_ascii_lowercase())
      .collect();
    let unique_sets_lower: Vec<HashSet<String>> = table
      .unique_sets
      .iter()
      .map(|set| set.iter().map(|c| c.to_ascii_lowercase()).collect())
      .collect();

    for fk in &table.foreign_keys {
      let Some(parent_idx) =
        resolve_table_index(&id_by_key, fk.ref_schema.as_deref(), &fk.ref_table)
      else {
        continue;
      };
      let mut normalized_cols: Vec<String> =
        fk.src_cols.iter().map(|c| c.to_ascii_lowercase()).collect();
      normalized_cols.sort();
      if !seen_relations.insert((parent_idx, child_idx, normalized_cols)) {
        continue;
      }

      let fk_set: HashSet<String> = fk.src_cols.iter().map(|c| c.to_ascii_lowercase()).collect();

      let all_not_null = !fk.src_cols.is_empty()
        && fk.src_cols.iter().all(|col_name| {
          table
            .find_col(col_name)
            .is_some_and(|c| c.not_null || c.is_pk)
        });

      let is_shared_pk = !pk_set.is_empty() && fk_set == pk_set;
      let is_pk_subset = !pk_set.is_empty() && !fk_set.is_empty() && fk_set.is_subset(&pk_set);
      let is_single_unique = fk.src_cols.len() == 1
        && table
          .find_col(&fk.src_cols[0])
          .is_some_and(|c| c.is_unique || (c.is_pk && pk_set.len() == 1));
      let matches_unique_set = unique_sets_lower
        .iter()
        .any(|u| !u.is_empty() && u == &fk_set);
      let is_unique_fk = is_shared_pk || is_single_unique || matches_unique_set;

      let (from_card, to_card, identifying) = if is_shared_pk && all_not_null {
        // Strict shared-PK 1:1 extension table (e.g. `user_profiles.user_id PK FK`).
        (Cardinality::One, Cardinality::One, true)
      } else if is_unique_fk {
        // Unique FK: 1:0..1 (when NOT NULL) or 0..1:0..1 (when nullable).
        let from_c = if all_not_null {
          Cardinality::One
        } else {
          Cardinality::ZeroOrOne
        };
        (from_c, Cardinality::ZeroOrOne, is_shared_pk)
      } else {
        // Standard 1:N relationship; identifying when FK is part of composite PK or join table.
        let from_c = if all_not_null {
          Cardinality::One
        } else {
          Cardinality::ZeroOrOne
        };
        let ident = is_pk_subset || is_join_table[child_idx];
        (from_c, Cardinality::ZeroOrMore, ident)
      };

      let label = if fk.src_cols.is_empty() {
        None
      } else {
        Some(fk.src_cols.join(", "))
      };

      relations.push(ErRelation {
        id: None,
        from: table_ids[parent_idx].clone(),
        to: table_ids[child_idx].clone(),
        from_card,
        to_card,
        label,
        identifying,
        from_side: None,
        to_side: None,
        corridor: None,
        tone: None,
        color: None,
        animated: None,
        line_style: None,
        start_marker: None,
        end_marker: None,
      });
    }
  }

  let direction = choose_balanced_er_direction(&entities, &relations);

  let title = options
    .title
    .clone()
    .or_else(|| {
      options
        .source_name
        .as_deref()
        .and_then(|p| std::path::Path::new(p).file_stem()?.to_str())
        .filter(|s| !s.is_empty() && *s != "-")
        .map(|stem| format!("{} — ER Schema", title_case_slug(stem)))
    })
    .unwrap_or_else(|| format!("Imported {dialect_label} ER Schema"));
  let slug = derive_import_slug(options, "sql-er-schema");

  let document = Document {
    version: default_ir_version(),
    meta: Meta {
      slug,
      title,
      subtitle: Some(format!(
        "Generated from {dialect_label} ({} tables, {} relations)",
        entities.len(),
        relations.len()
      )),
      domain: None,
      stack: dialect_label.to_owned(),
      caption: None,
      alt: None,
      forbidden: Vec::new(),
    },
    theme: ThemeConfig {
      preset: options.theme,
      ..ThemeConfig::default()
    },
    canvas: CanvasConfig::default(),
    diagram: Diagram::Er(ErDiagram {
      direction,
      groups,
      entities,
      relations,
    }),
    overrides: Overrides::default(),
  };

  (document, warnings)
}

fn resolve_table_index(
  id_by_key: &HashMap<String, usize>,
  schema: Option<&str>,
  name: &str,
) -> Option<usize> {
  let lower = name.to_ascii_lowercase();
  if let Some(s) = schema {
    let full = format!("{}.{lower}", s.to_ascii_lowercase());
    if let Some(&idx) = id_by_key.get(&full) {
      return Some(idx);
    }
  }
  id_by_key.get(&lower).copied()
}

fn detect_join_table(
  table: &ParsedTable,
  fk_cols: &HashSet<String>,
  distinct_fk_targets: usize,
  incoming_fks: usize,
) -> bool {
  if distinct_fk_targets < 2 {
    return false;
  }
  // Classic M:N join table: composite PK composed entirely of FK columns (e.g. `user_roles(user_id, role_id)`).
  if table.pk_cols.len() >= 2
    && table
      .pk_cols
      .iter()
      .all(|pk| fk_cols.contains(&pk.to_ascii_lowercase()))
  {
    return true;
  }
  // Surrogate-PK join table with unique constraint covering >= 2 FK columns and no incoming FKs.
  if incoming_fks == 0 {
    let has_composite_fk_unique = table.unique_sets.iter().any(|set| {
      set.len() >= 2
        && set
          .iter()
          .all(|c| fk_cols.contains(&c.to_ascii_lowercase()))
    });
    if has_composite_fk_unique && table.columns.len() <= fk_cols.len() + 3 {
      return true;
    }
  }
  false
}

/// Chooses `Tb` vs `Lr` layout direction based on longest dependency chain depth so
/// tall ER tables stay well within the `0.45..=2.60` aspect ratio lint gate.
fn choose_balanced_er_direction(entities: &[ErEntity], relations: &[ErRelation]) -> FlowDirection {
  if entities.len() <= 2 {
    return FlowDirection::Lr;
  }
  let idx_map: HashMap<&str, usize> = entities
    .iter()
    .enumerate()
    .map(|(i, e)| (e.id.as_str(), i))
    .collect();
  let mut adj: Vec<Vec<usize>> = vec![Vec::new(); entities.len()];
  let mut indeg = vec![0usize; entities.len()];
  for rel in relations {
    if let (Some(&u), Some(&v)) = (idx_map.get(rel.from.as_str()), idx_map.get(rel.to.as_str()))
      && u != v
    {
      adj[u].push(v);
      indeg[v] += 1;
    }
  }
  let mut depth = vec![0usize; entities.len()];
  let mut queue: Vec<usize> = (0..entities.len()).filter(|&i| indeg[i] == 0).collect();
  let mut cursor = 0usize;
  while cursor < queue.len() {
    let u = queue[cursor];
    cursor += 1;
    for &v in &adj[u] {
      depth[v] = depth[v].max(depth[u] + 1);
      indeg[v] = indeg[v].saturating_sub(1);
      if indeg[v] == 0 {
        queue.push(v);
      }
    }
  }
  let max_depth = depth.iter().copied().max().unwrap_or(0);
  let mut rank_counts: HashMap<usize, usize> = HashMap::new();
  for &d in &depth {
    *rank_counts.entry(d).or_insert(0) += 1;
  }
  let max_rank_w = rank_counts.values().copied().max().unwrap_or(1);

  // Tall linear chains look much better left-to-right; wide/multi-branch schemas look great top-to-bottom.
  if max_depth >= 3 && max_rank_w <= 2 {
    FlowDirection::Lr
  } else {
    FlowDirection::Tb
  }
}

fn title_case_slug(stem: &str) -> String {
  stem
    .split(|c: char| c == '-' || c == '_' || c.is_whitespace())
    .filter(|p| !p.is_empty())
    .map(|word| {
      let mut chars = word.chars();
      match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
      }
    })
    .collect::<Vec<_>>()
    .join(" ")
}

fn truncate_label(raw: &str, max_chars: usize) -> String {
  let clean = raw.split_whitespace().collect::<Vec<_>>().join(" ");
  if clean.chars().count() <= max_chars {
    clean
  } else {
    let prefix: String = clean.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{}…", prefix.trim_end())
  }
}

// ============================================================================
// Parsing Helpers (SQL Types, Qualified Names, Foreign Keys, Default Exprs)
// ============================================================================

fn parse_qualified_name(stmt: &[SqlToken], i: usize) -> Option<(Option<String>, String, usize)> {
  let first = stmt.get(i)?.as_ident()?.to_owned();
  if stmt.get(i + 1).is_some_and(|t| t.is_punct('.'))
    && let Some(second) = stmt.get(i + 2).and_then(SqlToken::as_ident)
  {
    return Some((Some(first), second.to_owned(), i + 3));
  }
  Some((None, first, i + 1))
}

fn parse_parenthesized_ident_list(stmt: &[SqlToken], i: usize) -> Option<(Vec<String>, usize)> {
  if !stmt.get(i).is_some_and(|t| t.is_punct('(')) {
    return None;
  }
  let close = find_matching_paren(stmt, i)?;
  let mut cols = Vec::new();
  for chunk in split_top_level_commas(&stmt[i + 1..close]) {
    if let Some(col) = chunk.first().and_then(SqlToken::as_ident) {
      cols.push(col.to_owned());
    }
  }
  Some((cols, close + 1))
}

fn parse_foreign_key_clause(tokens: &[SqlToken], mut i: usize) -> Option<ParsedForeignKey> {
  // Skip optional MySQL index name before `(src_cols...)`.
  while i < tokens.len() && !tokens[i].is_punct('(') {
    i += 1;
  }
  let line = tokens.get(i).map_or(1, |t| t.line);
  let (src_cols, next_i) = parse_parenthesized_ident_list(tokens, i)?;
  let mut j = next_i;
  while j < tokens.len() && !tokens[j].is_kw("REFERENCES") {
    j += 1;
  }
  if j >= tokens.len() {
    return None;
  }
  let (ref_schema, ref_table, ref_cols, _) = parse_references_target(tokens, j + 1)?;
  Some(ParsedForeignKey {
    src_cols,
    ref_schema,
    ref_table,
    ref_cols,
    line,
  })
}

fn parse_references_target(
  tokens: &[SqlToken],
  i: usize,
) -> Option<(Option<String>, String, Vec<String>, usize)> {
  let (ref_schema, ref_table, mut j) = parse_qualified_name(tokens, i)?;
  let ref_cols = if let Some((cols, after)) = parse_parenthesized_ident_list(tokens, j) {
    j = after;
    cols
  } else {
    Vec::new()
  };
  // Consume optional `MATCH ...`, `ON DELETE ...`, `ON UPDATE ...`, `[NOT] DEFERRABLE`, `INITIALLY ...`.
  while j < tokens.len() {
    if tokens[j].is_kw("ON")
      && tokens
        .get(j + 1)
        .is_some_and(|t| t.is_kw("DELETE") || t.is_kw("UPDATE"))
    {
      j += 2;
      if j < tokens.len()
        && (tokens[j].is_kw("SET") || tokens[j].is_kw("NO"))
        && j + 1 < tokens.len()
      {
        j += 2;
      } else if j < tokens.len() {
        j += 1;
      }
      continue;
    }
    if tokens[j].is_kw("MATCH") || tokens[j].is_kw("INITIALLY") {
      j = (j + 2).min(tokens.len());
      continue;
    }
    if tokens[j].is_kw("NOT") && tokens.get(j + 1).is_some_and(|t| t.is_kw("DEFERRABLE")) {
      j += 2;
      continue;
    }
    if tokens[j].is_kw("DEFERRABLE") {
      j += 1;
      continue;
    }
    break;
  }
  Some((ref_schema, ref_table, ref_cols, j))
}

fn parse_column_type(item: &[SqlToken], mut i: usize) -> (String, usize, SqlDialectHint) {
  let mut dialect = SqlDialectHint::Generic;
  if i >= item.len() {
    return ("text".to_owned(), i, dialect);
  }

  let mut parts: Vec<String> = Vec::new();
  if let Some(first) = item[i].as_ident() {
    let lower = first.to_ascii_lowercase();
    if matches!(
      lower.as_str(),
      "jsonb" | "timestamptz" | "uuid" | "serial" | "bigserial" | "smallserial" | "bytea" | "inet"
    ) {
      dialect = SqlDialectHint::Postgres;
    } else if matches!(
      lower.as_str(),
      "tinyint" | "mediumint" | "longtext" | "mediumtext" | "enum" | "datetime"
    ) {
      dialect = SqlDialectHint::Mysql;
    }
    parts.push(lower);
    i += 1;
  }

  // Handle multi-word base types: `DOUBLE PRECISION`, `CHARACTER VARYING`, `BIT VARYING`.
  if i < item.len()
    && let Some(next_w) = item[i].as_word()
  {
    let next_l = next_w.to_ascii_lowercase();
    let first_l = parts.first().map(String::as_str).unwrap_or("");
    if (first_l == "double" && next_l == "precision")
      || ((first_l == "character" || first_l == "char" || first_l == "bit") && next_l == "varying")
    {
      parts.push(next_l);
      i += 1;
    }
  }

  // Optional parenthesized type arguments: `(255)`, `(12, 2)`, `('a', 'b')`.
  let mut type_args: Option<String> = None;
  if i < item.len()
    && item[i].is_punct('(')
    && let Some(close) = find_matching_paren(item, i)
  {
    let inner = format_type_args(&item[i + 1..close]);
    type_args = Some(inner);
    i = close + 1;
  }

  // Handle `TIMESTAMP [WITH|WITHOUT] TIME ZONE` / `TIME [WITH|WITHOUT] TIME ZONE`.
  if i + 2 < item.len()
    && (item[i].is_kw("WITH") || item[i].is_kw("WITHOUT"))
    && item[i + 1].is_kw("TIME")
    && item[i + 2].is_kw("ZONE")
  {
    let with_tz = item[i].is_kw("WITH");
    if with_tz {
      dialect = SqlDialectHint::Postgres;
    }
    parts.push(if with_tz {
      "with time zone".to_owned()
    } else {
      "without time zone".to_owned()
    });
    i += 3;
  }

  // Handle trailing MySQL `UNSIGNED` / `SIGNED` / `ZEROFILL`.
  while i < item.len() && matches_any_kw(&item[i], &["UNSIGNED", "SIGNED", "ZEROFILL"]) {
    if item[i].is_kw("UNSIGNED") {
      dialect = SqlDialectHint::Mysql;
    }
    i += 1;
  }

  // Handle PostgreSQL array brackets `[]`.
  let mut is_array = false;
  while i + 1 < item.len() && item[i].is_punct('[') && item[i + 1].is_punct(']') {
    is_array = true;
    dialect = SqlDialectHint::Postgres;
    i += 2;
  }

  let base = parts.join(" ");
  let normalized = normalize_sql_type(&base, type_args.as_deref(), is_array);
  (normalized, i, dialect)
}

fn format_type_args(tokens: &[SqlToken]) -> String {
  let mut out = String::new();
  for tok in tokens {
    match &tok.kind {
      SqlTokenKind::Number(n) | SqlTokenKind::Word(n) | SqlTokenKind::Ident(n) => {
        out.push_str(n);
      }
      SqlTokenKind::StringLit(s) => {
        out.push('\'');
        out.push_str(s);
        out.push('\'');
      }
      SqlTokenKind::Punct(',') => out.push(','),
      SqlTokenKind::Punct(c) => out.push(*c),
    }
  }
  out
}

fn normalize_sql_type(base: &str, args: Option<&str>, is_array: bool) -> String {
  let core = match base {
    "character varying" | "char varying" => match args {
      Some(a) if !a.is_empty() => format!("varchar({a})"),
      _ => "varchar".to_owned(),
    },
    "timestamp with time zone" => "timestamptz".to_owned(),
    "timestamp without time zone" => "timestamp".to_owned(),
    "time with time zone" => "timetz".to_owned(),
    "time without time zone" => "time".to_owned(),
    "double precision" => "double".to_owned(),
    "integer" => "int".to_owned(),
    "bool" => "boolean".to_owned(),
    "enum" | "set" => match args {
      Some(a) if !a.is_empty() && a.len() <= 14 => format!("{base}({a})"),
      _ => base.to_owned(),
    },
    other => match args {
      Some(a) if !a.is_empty() && a.len() <= 14 => format!("{other}({a})"),
      _ => other.to_owned(),
    },
  };
  if is_array { format!("{core}[]") } else { core }
}

fn skip_default_expr(item: &[SqlToken], mut i: usize) -> usize {
  while i < item.len() {
    if is_column_constraint_keyword(&item[i]) {
      break;
    }
    if item[i].is_punct('(')
      && let Some(close) = find_matching_paren(item, i)
    {
      i = close + 1;
      continue;
    }
    i += 1;
  }
  i
}

fn skip_generated_clause(item: &[SqlToken], mut i: usize) -> usize {
  while i < item.len() {
    if item[i].is_punct('(')
      && let Some(close) = find_matching_paren(item, i)
    {
      i = close + 1;
      if i < item.len() && (item[i].is_kw("STORED") || item[i].is_kw("VIRTUAL")) {
        i += 1;
      }
      break;
    }
    if i > 0 && is_column_constraint_keyword(&item[i]) && !item[i].is_kw("GENERATED") {
      break;
    }
    i += 1;
  }
  i
}

fn is_table_constraint_start(tok: &SqlToken) -> bool {
  matches_any_kw(
    tok,
    &[
      "PRIMARY", "UNIQUE", "FOREIGN", "CHECK", "EXCLUDE", "KEY", "INDEX", "FULLTEXT", "SPATIAL",
    ],
  )
}

fn is_column_constraint_keyword(tok: &SqlToken) -> bool {
  matches_any_kw(
    tok,
    &[
      "CONSTRAINT",
      "PRIMARY",
      "NOT",
      "NULL",
      "UNIQUE",
      "REFERENCES",
      "CHECK",
      "DEFAULT",
      "COMMENT",
      "GENERATED",
      "AUTO_INCREMENT",
      "AUTOINCREMENT",
      "COLLATE",
      "ON",
    ],
  )
}

fn matches_any_kw(tok: &SqlToken, kws: &[&str]) -> bool {
  kws.iter().any(|kw| tok.is_kw(kw))
}

fn find_matching_paren(tokens: &[SqlToken], open_idx: usize) -> Option<usize> {
  let mut depth = 0usize;
  for (offset, tok) in tokens[open_idx..].iter().enumerate() {
    if tok.is_punct('(') {
      depth += 1;
    } else if tok.is_punct(')') {
      depth = depth.saturating_sub(1);
      if depth == 0 {
        return Some(open_idx + offset);
      }
    }
  }
  None
}

fn split_top_level_commas(tokens: &[SqlToken]) -> Vec<&[SqlToken]> {
  let mut out = Vec::new();
  let mut depth = 0usize;
  let mut start = 0usize;
  for (idx, tok) in tokens.iter().enumerate() {
    if tok.is_punct('(') {
      depth += 1;
    } else if tok.is_punct(')') {
      depth = depth.saturating_sub(1);
    } else if tok.is_punct(',') && depth == 0 {
      out.push(&tokens[start..idx]);
      start = idx + 1;
    }
  }
  if start < tokens.len() {
    out.push(&tokens[start..]);
  }
  out
}

fn split_sql_statements(tokens: &[SqlToken]) -> Vec<&[SqlToken]> {
  let mut out = Vec::new();
  let mut depth = 0usize;
  let mut start = 0usize;
  for (idx, tok) in tokens.iter().enumerate() {
    if tok.is_punct('(') {
      depth += 1;
    } else if tok.is_punct(')') {
      depth = depth.saturating_sub(1);
    } else if tok.is_punct(';') && depth == 0 {
      if start < idx {
        out.push(&tokens[start..idx]);
      }
      start = idx + 1;
    }
  }
  if start < tokens.len() {
    out.push(&tokens[start..]);
  }
  out
}

// ============================================================================
// Zero-Dependency SQL Lexer
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuoteStyle {
  None,
  Double,
  Backtick,
  Bracket,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SqlTokenKind {
  Word(String),
  Ident(String),
  StringLit(String),
  Number(String),
  Punct(char),
}

#[derive(Debug, Clone)]
struct SqlToken {
  line: usize,
  quote: QuoteStyle,
  kind: SqlTokenKind,
}

impl SqlToken {
  fn is_kw(&self, kw: &str) -> bool {
    matches!(&self.kind, SqlTokenKind::Word(w) if w.eq_ignore_ascii_case(kw))
  }

  fn is_punct(&self, ch: char) -> bool {
    matches!(self.kind, SqlTokenKind::Punct(c) if c == ch)
  }

  fn as_word(&self) -> Option<&str> {
    match &self.kind {
      SqlTokenKind::Word(w) => Some(w.as_str()),
      _ => None,
    }
  }

  fn as_ident(&self) -> Option<&str> {
    match &self.kind {
      SqlTokenKind::Word(w) | SqlTokenKind::Ident(w) => Some(w.as_str()),
      _ => None,
    }
  }
}

fn tokenize_sql(input: &str) -> Vec<SqlToken> {
  let chars: Vec<char> = input.chars().collect();
  let len = chars.len();
  let mut i = 0usize;
  let mut line = 1usize;
  let mut tokens = Vec::new();

  while i < len {
    let ch = chars[i];
    if ch == '\n' {
      line += 1;
      i += 1;
      continue;
    }
    if ch.is_whitespace() {
      i += 1;
      continue;
    }

    // Line comments: `-- ...` or MySQL `# ...`.
    if (ch == '-' && i + 1 < len && chars[i + 1] == '-') || ch == '#' {
      while i < len && chars[i] != '\n' {
        i += 1;
      }
      continue;
    }

    // Block comments: `/* ... */` (including MySQL `/*!...*/`).
    if ch == '/' && i + 1 < len && chars[i + 1] == '*' {
      i += 2;
      while i + 1 < len && !(chars[i] == '*' && chars[i + 1] == '/') {
        if chars[i] == '\n' {
          line += 1;
        }
        i += 1;
      }
      i = (i + 2).min(len);
      continue;
    }

    // PostgreSQL dollar-quoted strings: `$$...$$` or `$tag$...$tag$`.
    if ch == '$'
      && let Some((tag_end, tag)) = parse_dollar_tag(&chars, i)
    {
      let start_line = line;
      i = tag_end;
      let mut body = String::new();
      while i < len {
        if chars[i] == '$'
          && let Some((close_end, close_tag)) = parse_dollar_tag(&chars, i)
          && close_tag == tag
        {
          i = close_end;
          break;
        }
        if chars[i] == '\n' {
          line += 1;
        }
        body.push(chars[i]);
        i += 1;
      }
      tokens.push(SqlToken {
        line: start_line,
        quote: QuoteStyle::None,
        kind: SqlTokenKind::StringLit(body),
      });
      continue;
    }

    // Single-quoted string literal `'...'`.
    if ch == '\'' {
      let start_line = line;
      i += 1;
      let mut s = String::new();
      while i < len {
        let c = chars[i];
        if c == '\'' {
          if i + 1 < len && chars[i + 1] == '\'' {
            s.push('\'');
            i += 2;
            continue;
          }
          i += 1;
          break;
        }
        if c == '\\' && i + 1 < len {
          s.push(chars[i + 1]);
          i += 2;
          continue;
        }
        if c == '\n' {
          line += 1;
        }
        s.push(c);
        i += 1;
      }
      tokens.push(SqlToken {
        line: start_line,
        quote: QuoteStyle::None,
        kind: SqlTokenKind::StringLit(s),
      });
      continue;
    }

    // Double-quoted or backtick-quoted identifier.
    if ch == '"' || ch == '`' {
      let quote_char = ch;
      let quote = if ch == '"' {
        QuoteStyle::Double
      } else {
        QuoteStyle::Backtick
      };
      let start_line = line;
      i += 1;
      let mut ident = String::new();
      while i < len {
        let c = chars[i];
        if c == quote_char {
          if i + 1 < len && chars[i + 1] == quote_char {
            ident.push(quote_char);
            i += 2;
            continue;
          }
          i += 1;
          break;
        }
        if c == '\n' {
          line += 1;
        }
        ident.push(c);
        i += 1;
      }
      tokens.push(SqlToken {
        line: start_line,
        quote,
        kind: SqlTokenKind::Ident(ident),
      });
      continue;
    }

    // SQLite / T-SQL `[identifier]` when content is non-empty (keep `[]` as array punctuation).
    if ch == '[' && i + 1 < len && chars[i + 1] != ']' {
      let start_line = line;
      let mut j = i + 1;
      let mut ident = String::new();
      let mut closed = false;
      while j < len && chars[j] != '\n' {
        if chars[j] == ']' {
          closed = true;
          j += 1;
          break;
        }
        ident.push(chars[j]);
        j += 1;
      }
      if closed && !ident.is_empty() {
        i = j;
        tokens.push(SqlToken {
          line: start_line,
          quote: QuoteStyle::Bracket,
          kind: SqlTokenKind::Ident(ident),
        });
        continue;
      }
    }

    // Numbers.
    if ch.is_ascii_digit() {
      let start_line = line;
      let mut num = String::new();
      while i < len && (chars[i].is_ascii_digit() || chars[i] == '.') {
        num.push(chars[i]);
        i += 1;
      }
      tokens.push(SqlToken {
        line: start_line,
        quote: QuoteStyle::None,
        kind: SqlTokenKind::Number(num),
      });
      continue;
    }

    // Unquoted keywords / identifiers.
    if ch.is_ascii_alphabetic() || ch == '_' {
      let start_line = line;
      let mut word = String::new();
      while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '$') {
        word.push(chars[i]);
        i += 1;
      }
      tokens.push(SqlToken {
        line: start_line,
        quote: QuoteStyle::None,
        kind: SqlTokenKind::Word(word),
      });
      continue;
    }

    // Single-character punctuation.
    tokens.push(SqlToken {
      line,
      quote: QuoteStyle::None,
      kind: SqlTokenKind::Punct(ch),
    });
    i += 1;
  }

  tokens
}

fn parse_dollar_tag(chars: &[char], start: usize) -> Option<(usize, String)> {
  if chars.get(start) != Some(&'$') {
    return None;
  }
  let mut j = start + 1;
  let mut tag = String::new();
  while j < chars.len() {
    let c = chars[j];
    if c == '$' {
      return Some((j + 1, tag));
    }
    if c.is_ascii_alphanumeric() || c == '_' {
      tag.push(c);
      j += 1;
    } else {
      return None;
    }
  }
  None
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::import::{ImportFormat, ImportTargetKind, import_source};
  use crate::render::Engine;

  #[test]
  fn infers_all_crows_foot_cardinalities_and_join_tables_accurately() {
    let ddl = r#"
      CREATE TABLE users (
        id BIGSERIAL PRIMARY KEY,
        email VARCHAR(255) NOT NULL UNIQUE
      );

      -- Shared-PK 1:1 extension table
      CREATE TABLE user_profiles (
        user_id BIGINT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
        bio TEXT
      );

      -- Unique NOT NULL FK -> 1:0..1
      CREATE TABLE user_wallets (
        id BIGSERIAL PRIMARY KEY,
        user_id BIGINT NOT NULL UNIQUE REFERENCES users(id),
        balance NUMERIC(12, 2) NOT NULL DEFAULT 0.00
      );

      -- Standard 1:N (NOT NULL FK) + optional 0..1:N (nullable FK)
      CREATE TABLE orders (
        id BIGSERIAL PRIMARY KEY,
        user_id BIGINT NOT NULL REFERENCES users(id),
        referrer_id BIGINT REFERENCES users(id)
      );

      -- M:N join table with composite PK
      CREATE TABLE roles (
        id SERIAL PRIMARY KEY,
        name VARCHAR(64) NOT NULL UNIQUE
      );

      CREATE TABLE user_roles (
        user_id BIGINT NOT NULL REFERENCES users(id),
        role_id INTEGER NOT NULL REFERENCES roles(id),
        granted_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        PRIMARY KEY (user_id, role_id)
      );
    "#;

    let res = import_source(
      ddl,
      &ImportOptions {
        from: ImportFormat::Auto,
        source_name: Some("auth_billing.sql".to_owned()),
        ..ImportOptions::default()
      },
    )
    .expect("import sql");

    assert_eq!(res.source_format, ImportSourceFormat::Sql);
    assert_eq!(res.source_kind, "sql_ddl");
    let Diagram::Er(er) = &res.document.diagram else {
      panic!("expected ErDiagram");
    };
    assert_eq!(er.entities.len(), 6);

    // Join table `user_roles` recognized with Amber tone & subtitle.
    let join = er
      .entities
      .iter()
      .find(|e| e.id == "user_roles")
      .expect("user_roles entity");
    assert_eq!(join.tone, Some(Tone::Amber));
    assert_eq!(join.subtitle.as_deref(), Some("Join Table (M:N)"));

    // 1:1 shared PK
    let r_profile = er
      .relations
      .iter()
      .find(|r| r.from == "users" && r.to == "user_profiles")
      .expect("profile rel");
    assert_eq!(r_profile.from_card, Cardinality::One);
    assert_eq!(r_profile.to_card, Cardinality::One);
    assert!(r_profile.identifying);

    // 1:0..1 unique FK
    let r_wallet = er
      .relations
      .iter()
      .find(|r| r.from == "users" && r.to == "user_wallets")
      .expect("wallet rel");
    assert_eq!(r_wallet.from_card, Cardinality::One);
    assert_eq!(r_wallet.to_card, Cardinality::ZeroOrOne);
    assert!(!r_wallet.identifying);

    // 1:0..* NOT NULL FK and 0..1:0..* nullable FK
    let r_order_owner = er
      .relations
      .iter()
      .find(|r| r.from == "users" && r.to == "orders" && r.label.as_deref() == Some("user_id"))
      .expect("order owner rel");
    assert_eq!(r_order_owner.from_card, Cardinality::One);
    assert_eq!(r_order_owner.to_card, Cardinality::ZeroOrMore);

    let r_order_ref = er
      .relations
      .iter()
      .find(|r| r.from == "users" && r.to == "orders" && r.label.as_deref() == Some("referrer_id"))
      .expect("order referrer rel");
    assert_eq!(r_order_ref.from_card, Cardinality::ZeroOrOne);
    assert_eq!(r_order_ref.to_card, Cardinality::ZeroOrMore);

    // Strict geometric + semantic validation must pass with 0 errors and 0 warnings.
    let mut engine = Engine::bundled();
    let report = engine.validate(&res.document);
    assert!(
      report.ok && report.warning_count == 0,
      "SQL ER failed strict lint: {:?}",
      report.diagnostics
    );
  }

  #[test]
  fn imports_all_three_sql_dialect_golden_fixtures_with_zero_lint_errors_and_warnings() {
    let mut engine = Engine::bundled();
    for (name, sql) in [
      (
        "postgres-saas.sql",
        include_str!("../../../../fixtures/sql/postgres-saas.sql"),
      ),
      (
        "mysql-ecommerce.sql",
        include_str!("../../../../fixtures/sql/mysql-ecommerce.sql"),
      ),
      (
        "sqlite-blog.sql",
        include_str!("../../../../fixtures/sql/sqlite-blog.sql"),
      ),
    ] {
      let res = import_source(
        sql,
        &ImportOptions {
          from: ImportFormat::Auto,
          source_name: Some(name.to_owned()),
          ..ImportOptions::default()
        },
      )
      .unwrap_or_else(|e| panic!("failed importing {name}: {e}"));
      assert_eq!(res.source_format, ImportSourceFormat::Sql);
      assert!(
        res.warnings.is_empty(),
        "unexpected import warnings for {name}: {:?}",
        res.warnings
      );
      let report = engine.validate(&res.document);
      assert!(
        report.ok && report.warning_count == 0,
        "strict lint failed for {name}: {:?}",
        report.diagnostics
      );
    }
  }

  #[test]
  fn rejects_sql_without_tables_and_incompatible_target_kind() {
    let err = import_sql("SELECT 1; -- no create table", &ImportOptions::default())
      .expect_err("SQL without CREATE TABLE must fail");
    assert!(err.to_string().contains("CREATE TABLE"));

    let bad_target = import_sql(
      "CREATE TABLE a (id INT PRIMARY KEY);",
      &ImportOptions {
        target_kind: ImportTargetKind::Sequence,
        ..ImportOptions::default()
      },
    )
    .expect_err("SQL -> sequence must be rejected");
    assert!(bad_target.to_string().contains("not supported"));
  }
}
