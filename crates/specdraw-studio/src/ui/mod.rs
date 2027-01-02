//! Modular Dioxus 0.7 Desktop Studio UI components and shared reactive context.

pub(crate) mod actions;
pub(crate) mod canvas;
pub(crate) mod context_menu;
pub(crate) mod dialogs;
pub(crate) mod diff_panel;
pub(crate) mod export_panel;
pub(crate) mod inspector;
pub(crate) mod lint_panel;
pub(crate) mod settings;
pub(crate) mod sidebar;
pub(crate) mod theme_panel;
pub(crate) mod topbar;
pub(crate) mod widgets;

use std::path::PathBuf;

use dioxus::document::Eval;
use dioxus::prelude::*;
use specdraw_core::import::ImportTargetKind;
use specdraw_core::ir::{ErKeyKind, Visibility};

use crate::i18n::{self, UiLocale};
use crate::preferences::StudioPreferences;
use crate::recent::format_recent_label;
use crate::state::{
  BuiltInSample, DiffBaseSource, EntityKind, EntitySelection, ExportArtifact, ExportThemeMode,
  FlowPreviewMode, StudioNotice, StudioWorkspace,
};

pub(crate) const STUDIO_CSS: &str = include_str!("../../assets/studio.css");
pub(crate) const DEFAULT_VIEWPORT_W: f64 = 840.0;
pub(crate) const DEFAULT_VIEWPORT_H: f64 = 680.0;
pub(crate) const STAGE_ID: &str = "studio-stage-main";
pub(crate) const MERMAID_SAMPLE_FLOW: &str = "flowchart TB\n  start([Start Order]) ==> auth[API Auth]\n  auth -->|OK| risk{Risk Check}\n  risk -->|Low| db[(Orders DB)]\n  risk -.->|High| rev[/Manual Review/]\n  rev --> db\n  db --> done([Complete])";
pub(crate) const MERMAID_SAMPLE_SEQ: &str = "sequenceDiagram\n  autonumber\n  actor User\n  participant API as Gateway\n  participant DB as Postgres\n  User->>API: POST /orders\n  activate API\n  API->>DB: INSERT order\n  DB-->>API: order_id\n  API-->>User: 201 Created\n  deactivate API";
pub(crate) const MERMAID_SAMPLE_MINDMAP: &str =
  include_str!("../../../../fixtures/mermaid/specdraw-mindmap.mmd");
pub(crate) const MERMAID_SAMPLE_CLASS: &str =
  include_str!("../../../../fixtures/mermaid/payment-class.mmd");
pub(crate) const MERMAID_SAMPLE_ER: &str =
  include_str!("../../../../fixtures/mermaid/saas-billing-er.mmd");
pub(crate) const MERMAID_SAMPLE_STATE: &str =
  include_str!("../../../../fixtures/mermaid/order-state.mmd");
pub(crate) const MERMAID_SAMPLE_C4: &str =
  include_str!("../../../../fixtures/mermaid/c4-containers.mmd");
pub(crate) const MERMAID_SAMPLE_GANTT: &str =
  include_str!("../../../../fixtures/mermaid/release-gantt.mmd");
pub(crate) const IMPORT_SAMPLE_SQL: &str =
  include_str!("../../../../fixtures/sql/postgres-saas.sql");
pub(crate) const IMPORT_SAMPLE_CARGO: &str = include_str!("../../../../Cargo.toml");
pub(crate) const IMPORT_SAMPLE_OPENAPI: &str =
  include_str!("../../../../fixtures/openapi/commerce-api.yaml");
pub(crate) const IMPORT_SAMPLE_COMPOSE: &str =
  include_str!("../../../../fixtures/compose/cloud-ai-stack.compose.yaml");
pub(crate) const IMPORT_SAMPLE_PRISMA: &str =
  include_str!("../../../../fixtures/prisma/saas-billing.prisma");
pub(crate) const IMPORT_SAMPLE_K8S: &str =
  include_str!("../../../../fixtures/k8s/cloud-ai-platform.k8s.yaml");
pub(crate) const IMPORT_SAMPLE_PROTO: &str =
  include_str!("../../../../fixtures/proto/orders.proto");
pub(crate) const IMPORT_SAMPLE_GRAPHQL: &str =
  include_str!("../../../../fixtures/graphql/commerce.graphql");
pub(crate) const IMPORT_SAMPLE_TERRAFORM: &str =
  include_str!("../../../../fixtures/terraform/aws-cloud-stack.tf");
pub(crate) const IMPORT_SAMPLE_GHA: &str =
  include_str!("../../../../fixtures/gha/ci-cd-release.yml");

#[derive(Debug, Clone, PartialEq)]
pub struct CanvasContextMenuState {
  pub client_x: f64,
  pub client_y: f64,
  pub svg_x: Option<f64>,
  pub svg_y: Option<f64>,
  pub entity: Option<EntitySelection>,
}

/// Deferred document-replacing action waiting on the unsaved-changes confirmation dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PendingReplaceAction {
  SwitchSample(BuiltInSample),
  OpenNewDialog,
  OpenFileDialog,
  OpenMermaidDialog,
  OpenPath(PathBuf),
  ImportExternalPath(PathBuf),
}

impl PendingReplaceAction {
  pub(crate) fn verb_phrase(&self, locale: UiLocale) -> String {
    match (locale, self) {
      (UiLocale::En, Self::SwitchSample(sample)) => {
        format!("switch to the {} sample", sample.label())
      }
      (UiLocale::En, Self::OpenNewDialog) => "start a new diagram".to_owned(),
      (UiLocale::En, Self::OpenFileDialog) => "open another file".to_owned(),
      (UiLocale::En, Self::OpenMermaidDialog) => "import an external diagram source".to_owned(),
      (UiLocale::En, Self::OpenPath(path)) => format!("open {}", format_recent_label(path)),
      (UiLocale::En, Self::ImportExternalPath(path)) => {
        format!("import {}", format_recent_label(path))
      }
      (UiLocale::ZhCn, Self::SwitchSample(sample)) => {
        format!("切换至「{}」示例", i18n::sample_label(locale, *sample))
      }
      (UiLocale::ZhCn, Self::OpenNewDialog) => "新建图表".to_owned(),
      (UiLocale::ZhCn, Self::OpenFileDialog) => "打开其他文件".to_owned(),
      (UiLocale::ZhCn, Self::OpenMermaidDialog) => "导入外部图表源码".to_owned(),
      (UiLocale::ZhCn, Self::OpenPath(path)) => format!("打开 {}", format_recent_label(path)),
      (UiLocale::ZhCn, Self::ImportExternalPath(path)) => {
        format!("导入 {}", format_recent_label(path))
      }
    }
  }
}

/// Launch parameters for [`crate::app::StudioApp`], supporting both CLI file startup and
/// deterministic `dioxus-ssr` component tests across every workbench state.
#[derive(Debug, Clone, PartialEq)]
pub struct StudioLaunchConfig {
  pub initial_file: Option<PathBuf>,
  pub initial_source: Option<String>,
  pub initial_sample: BuiltInSample,
  pub initial_selected: Option<EntitySelection>,
  pub initial_multi_selected: Vec<String>,
  pub initial_left_tab: Option<String>,
  pub initial_right_tab: Option<String>,
  pub initial_left_collapsed: bool,
  pub initial_right_collapsed: bool,
  pub initial_minimap_open: bool,
  pub initial_context_menu: Option<CanvasContextMenuState>,
  pub initial_command_open: bool,
  pub initial_command_query: Option<String>,
  pub initial_mermaid_open: bool,
  pub initial_new_dialog_open: bool,
  pub initial_unsaved_guard_open: bool,
  pub initial_shortcuts_open: bool,
  pub initial_settings_open: bool,
  pub initial_about_open: bool,
  pub initial_drop_overlay_open: bool,
  pub initial_recent_files: Option<Vec<PathBuf>>,
  pub initial_editor_prefs: Option<StudioPreferences>,
  pub initial_export_in_progress: Option<String>,
  pub initial_diff_base: Option<(DiffBaseSource, String, String)>,
}

impl Default for StudioLaunchConfig {
  fn default() -> Self {
    Self {
      initial_file: None,
      initial_source: None,
      initial_sample: BuiltInSample::Arch,
      initial_selected: None,
      initial_multi_selected: Vec::new(),
      initial_left_tab: None,
      initial_right_tab: None,
      initial_left_collapsed: false,
      initial_right_collapsed: false,
      initial_minimap_open: false,
      initial_context_menu: None,
      initial_command_open: false,
      initial_command_query: None,
      initial_mermaid_open: false,
      initial_new_dialog_open: false,
      initial_unsaved_guard_open: false,
      initial_shortcuts_open: false,
      initial_settings_open: false,
      initial_about_open: false,
      initial_drop_overlay_open: false,
      initial_recent_files: None,
      initial_editor_prefs: None,
      initial_export_in_progress: None,
      initial_diff_base: None,
    }
  }
}

pub(crate) type SyncedExtraFields = Option<(String, (String, String, String))>;
pub(crate) type SyncedEntityText = Option<(String, EntityKind, String, Option<String>)>;

/// Shared `Copy` reactive context provided at the root of [`crate::StudioApp`].
///
/// Each panel and overlay reads only the specific signals it displays so unrelated
/// edits (such as Command Palette queries, Mermaid drafts, or Inspector inputs)
/// never trigger full-workbench re-renders.
#[derive(Clone, Copy)]
pub(crate) struct StudioCtx {
  pub workspace: Signal<StudioWorkspace>,
  pub system_locale: UiLocale,
  pub editor_prefs: Signal<StudioPreferences>,
  pub prefs_store_sig: Signal<Option<PathBuf>>,
  pub custom_font_css: Signal<String>,
  pub left_collapsed: Signal<bool>,
  pub right_collapsed: Signal<bool>,
  pub zen_restore: Signal<Option<(bool, bool)>>,
  pub left_tab: Signal<String>,
  pub right_tab: Signal<String>,
  pub show_grid: Signal<bool>,
  pub minimap_open: Signal<bool>,
  pub flow_mode: Signal<FlowPreviewMode>,
  pub outline_query: Signal<String>,
  pub stage_size: Signal<(f64, f64)>,
  pub has_initial_fit: Signal<bool>,
  pub editor_draft: Signal<String>,
  pub last_synced_source: Signal<String>,
  pub auto_apply: Signal<bool>,
  pub auto_apply_seq: Signal<u64>,
  pub connect_target: Signal<String>,
  pub connect_label: Signal<String>,
  pub connect_style: Signal<String>,
  pub edge_from_card_draft: Signal<String>,
  pub edge_to_card_draft: Signal<String>,
  pub edge_state_action_draft: Signal<String>,
  pub last_synced_edge_extra: Signal<SyncedExtraFields>,
  pub node_state_entry_draft: Signal<String>,
  pub node_state_exit_draft: Signal<String>,
  pub node_mm_badge_draft: Signal<String>,
  pub last_synced_node_extra: Signal<SyncedExtraFields>,
  pub new_attr_vis: Signal<Visibility>,
  pub new_attr_name: Signal<String>,
  pub new_method_vis: Signal<Visibility>,
  pub new_method_name: Signal<String>,
  pub new_er_col_key: Signal<Option<ErKeyKind>>,
  pub new_er_col_name: Signal<String>,
  pub new_er_col_type: Signal<String>,
  pub show_more_start_markers: Signal<bool>,
  pub show_more_end_markers: Signal<bool>,
  pub doc_title_draft: Signal<String>,
  pub last_synced_doc_title: Signal<String>,
  pub entity_label_draft: Signal<String>,
  pub entity_subtitle_draft: Signal<String>,
  pub last_synced_entity_text: Signal<SyncedEntityText>,
  pub ime_composing: Signal<bool>,
  pub expanded_outline: Signal<Vec<String>>,
  pub context_menu: Signal<Option<CanvasContextMenuState>>,
  pub command_open: Signal<bool>,
  pub command_query: Signal<String>,
  pub mermaid_open: Signal<bool>,
  pub mermaid_draft: Signal<String>,
  pub mermaid_enhance: Signal<bool>,
  pub import_target: Signal<ImportTargetKind>,
  pub mermaid_error: Signal<Option<String>>,
  pub new_dialog_open: Signal<bool>,
  pub pending_replace: Signal<Option<PendingReplaceAction>>,
  pub shortcuts_open: Signal<bool>,
  pub settings_open: Signal<bool>,
  pub about_open: Signal<bool>,
  pub file_drop_active: Signal<bool>,
  pub file_drag_depth: Signal<u32>,
  pub recent_files: Signal<Vec<PathBuf>>,
  pub recent_store_sig: Signal<Option<PathBuf>>,
  pub export_dir: Signal<String>,
  pub export_svg: Signal<bool>,
  pub export_png: Signal<bool>,
  pub export_pdf: Signal<bool>,
  pub export_pptx: Signal<bool>,
  pub export_scale: Signal<f32>,
  pub export_themes: Signal<ExportThemeMode>,
  pub last_exports: Signal<Vec<ExportArtifact>>,
  pub export_in_progress: Signal<Option<String>>,
  pub notice_seq: Signal<u64>,
  pub notices: Signal<Vec<StudioNotice>>,
  pub viewport_channel: Signal<Option<Eval>>,
}

impl StudioCtx {
  /// Subscribes to `editor_prefs` and returns the active resolved UI locale.
  pub fn locale(self) -> UiLocale {
    (self.editor_prefs)().effective_locale_with_system(self.system_locale)
  }
}
