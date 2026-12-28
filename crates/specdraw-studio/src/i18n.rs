//! Zero-dependency compile-time bilingual localization (`en` / `zh-CN`) for `specdraw-studio`.
//!
//! `specdraw-core`, CLI, and MCP keep English JSON diagnostics for deterministic AI agent
//! consumption; localization is intentionally scoped to Desktop Studio's presentation layer.

use specdraw_core::diagnostics::{Diagnostic, DiagnosticCode};
use specdraw_core::ir::{
  ArchShape, C4ElementKind, C4Level, Cardinality, ClassRelationKind, ClassStereotype, Corridor,
  DiagramKind, EdgeKind, EdgeLineStyle, EdgeMarker, ErKeyKind, FlowDirection, FlowShape,
  GanttTaskStatus, GanttTickUnit, MessageKind, MindmapLayout, MindmapSide, ParticipantKind, Side,
  StateKind, ThemePreset, Tone, Visibility,
};
use specdraw_core::render::icons::IconCategory;

use crate::preferences::{CodeFontPreset, LocalePreference, UiAppearance};
use crate::state::{
  BuiltInSample, EntityKind, ExportThemeMode, FlowPreviewMode, NodeAlignKind, NodeDistributeAxis,
  SingleExportFormat, ThemeTokenField,
};

/// Active resolved UI language for Studio presentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UiLocale {
  #[default]
  En,
  ZhCn,
}

impl UiLocale {
  /// BCP-47 `lang` attribute value for HTML accessibility (WCAG 3.1.1).
  #[must_use]
  pub const fn html_lang(self) -> &'static str {
    match self {
      Self::En => "en",
      Self::ZhCn => "zh-CN",
    }
  }

  /// Returns `true` when Simplified Chinese UI is active.
  #[must_use]
  pub const fn is_zh(self) -> bool {
    matches!(self, Self::ZhCn)
  }

  /// Selects an inline static string for the active locale so every UI string
  /// carries both English and Simplified Chinese side-by-side at compile time.
  #[must_use]
  pub const fn t(self, en: &'static str, zh: &'static str) -> &'static str {
    match self {
      Self::En => en,
      Self::ZhCn => zh,
    }
  }
}

/// Localized view of a `specdraw-core` diagnostic for the Studio Lint tab.
///
/// The original English `DiagnosticCode` badge is always preserved alongside
/// the localized title/message/suggestion so users and AI agents share the exact code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalizedDiagnostic {
  pub title: &'static str,
  pub message: String,
  pub suggestion: String,
}

#[must_use]
pub const fn locale_preference_label(locale: UiLocale, pref: LocalePreference) -> &'static str {
  match (locale, pref) {
    (UiLocale::En, LocalePreference::System) => "System Default",
    (UiLocale::En, LocalePreference::En) => "English",
    (UiLocale::En, LocalePreference::ZhCn) => "简体中文 (Simplified Chinese)",
    (UiLocale::ZhCn, LocalePreference::System) => "跟随系统",
    (UiLocale::ZhCn, LocalePreference::En) => "English (英文)",
    (UiLocale::ZhCn, LocalePreference::ZhCn) => "简体中文",
  }
}

#[must_use]
pub const fn ui_appearance_label(locale: UiLocale, appearance: UiAppearance) -> &'static str {
  match (locale, appearance) {
    (UiLocale::En, UiAppearance::FollowDocument) => "Follow Document",
    (UiLocale::En, UiAppearance::Light) => "Light",
    (UiLocale::En, UiAppearance::Dark) => "Dark",
    (UiLocale::ZhCn, UiAppearance::FollowDocument) => "跟随当前图表主题",
    (UiLocale::ZhCn, UiAppearance::Light) => "浅色界面",
    (UiLocale::ZhCn, UiAppearance::Dark) => "深色界面",
  }
}

#[must_use]
pub const fn ui_appearance_desc(locale: UiLocale, appearance: UiAppearance) -> &'static str {
  match (locale, appearance) {
    (UiLocale::En, UiAppearance::FollowDocument) => {
      "Window chrome mirrors the active diagram's Light/Dark preset."
    }
    (UiLocale::En, UiAppearance::Light) => {
      "Keep Studio chrome light even when editing dark-theme diagrams."
    }
    (UiLocale::En, UiAppearance::Dark) => {
      "Keep Studio chrome dark even when editing light Academic/Editorial diagrams."
    }
    (UiLocale::ZhCn, UiAppearance::FollowDocument) => "窗口外观随当前图表的浅色/深色预设自动切换。",
    (UiLocale::ZhCn, UiAppearance::Light) => "即使编辑深色主题图表，也保持浅色工作台界面。",
    (UiLocale::ZhCn, UiAppearance::Dark) => "即使编辑学术/浅色主题图表，也保持深色工作台界面。",
  }
}

#[must_use]
pub const fn code_font_preset_label(locale: UiLocale, preset: CodeFontPreset) -> &'static str {
  match (locale, preset) {
    (UiLocale::En, CodeFontPreset::MapleMonoCn) => "Maple Mono CN (Built-in CJK 2:1)",
    (UiLocale::En, CodeFontPreset::JetBrainsMono) => "JetBrains Mono (Built-in)",
    (UiLocale::En, CodeFontPreset::Monaco) => "Monaco (System)",
    (UiLocale::En, CodeFontPreset::SfMono) => "SF Mono (System)",
    (UiLocale::En, CodeFontPreset::Menlo) => "Menlo (System)",
    (UiLocale::En, CodeFontPreset::SystemMono) => "System Monospace",
    (UiLocale::En, CodeFontPreset::Custom) => "Custom Font Family…",
    (UiLocale::ZhCn, CodeFontPreset::MapleMonoCn) => "Maple Mono CN（内置中英 2:1 等宽）",
    (UiLocale::ZhCn, CodeFontPreset::JetBrainsMono) => "JetBrains Mono（内置）",
    (UiLocale::ZhCn, CodeFontPreset::Monaco) => "Monaco（系统字体）",
    (UiLocale::ZhCn, CodeFontPreset::SfMono) => "SF Mono（系统字体）",
    (UiLocale::ZhCn, CodeFontPreset::Menlo) => "Menlo（系统字体）",
    (UiLocale::ZhCn, CodeFontPreset::SystemMono) => "系统默认等宽字体",
    (UiLocale::ZhCn, CodeFontPreset::Custom) => "自定义字体族…",
  }
}

#[must_use]
pub const fn diagram_kind_label(locale: UiLocale, kind: DiagramKind) -> &'static str {
  match (locale, kind) {
    (UiLocale::En, DiagramKind::Arch) => "Layered Architecture",
    (UiLocale::En, DiagramKind::Mindmap) => "Mindmap",
    (UiLocale::En, DiagramKind::Sequence) => "UML Sequence",
    (UiLocale::En, DiagramKind::Flowchart) => "Flowchart",
    (UiLocale::En, DiagramKind::Class) => "UML Class",
    (UiLocale::En, DiagramKind::Er) => "ER Schema",
    (UiLocale::En, DiagramKind::State) => "State Machine",
    (UiLocale::En, DiagramKind::C4) => "C4 Model",
    (UiLocale::En, DiagramKind::Gantt) => "Gantt Roadmap",
    (UiLocale::ZhCn, DiagramKind::Arch) => "分层架构图",
    (UiLocale::ZhCn, DiagramKind::Mindmap) => "思维导图",
    (UiLocale::ZhCn, DiagramKind::Sequence) => "UML 时序图",
    (UiLocale::ZhCn, DiagramKind::Flowchart) => "流程图",
    (UiLocale::ZhCn, DiagramKind::Class) => "UML 类图",
    (UiLocale::ZhCn, DiagramKind::Er) => "ER 实体关系图",
    (UiLocale::ZhCn, DiagramKind::State) => "状态机图",
    (UiLocale::ZhCn, DiagramKind::C4) => "C4 软件架构图",
    (UiLocale::ZhCn, DiagramKind::Gantt) => "甘特图 / 路线图",
  }
}

#[must_use]
pub const fn diagram_kind_desc(locale: UiLocale, kind: DiagramKind) -> &'static str {
  match (locale, kind) {
    (UiLocale::En, _) => kind.description(),
    (UiLocale::ZhCn, DiagramKind::Arch) => "12 列分层泳道架构与正交数据流向",
    (UiLocale::ZhCn, DiagramKind::Mindmap) => "左右平衡树状导图与分支色系自动继承",
    (UiLocale::ZhCn, DiagramKind::Sequence) => "生命线、激活条、alt/loop 组合片段与自动编号",
    (UiLocale::ZhCn, DiagramKind::Flowchart) => "分层拓扑、嵌套子图、条件判断与重试回环",
    (UiLocale::ZhCn, DiagramKind::Class) => "UML 包分组、构造型、属性方法与 7 类结构关系",
    (UiLocale::ZhCn, DiagramKind::Er) => "数据表字段、PK/FK/UK 约束与乌鸦脚基数标注",
    (UiLocale::ZhCn, DiagramKind::State) => "有限状态转移、守卫条件、入出动作与自环",
    (UiLocale::ZhCn, DiagramKind::C4) => "C4 上下文/容器/组件模型、虚线边界与协议连线",
    (UiLocale::ZhCn, DiagramKind::Gantt) => "分组泳道、进度条、里程碑菱形、前置依赖与今日基线",
  }
}

#[must_use]
pub const fn kind_short_badge(locale: UiLocale, kind: DiagramKind) -> &'static str {
  match (locale, kind) {
    (UiLocale::En, DiagramKind::Arch) => "arch",
    (UiLocale::En, DiagramKind::Mindmap) => "mindmap",
    (UiLocale::En, DiagramKind::Sequence) => "sequence",
    (UiLocale::En, DiagramKind::Flowchart) => "flowchart",
    (UiLocale::En, DiagramKind::Class) => "class",
    (UiLocale::En, DiagramKind::Er) => "er",
    (UiLocale::En, DiagramKind::State) => "state",
    (UiLocale::En, DiagramKind::C4) => "c4",
    (UiLocale::En, DiagramKind::Gantt) => "gantt",
    (UiLocale::ZhCn, DiagramKind::Arch) => "分层架构",
    (UiLocale::ZhCn, DiagramKind::Mindmap) => "思维导图",
    (UiLocale::ZhCn, DiagramKind::Sequence) => "时序图",
    (UiLocale::ZhCn, DiagramKind::Flowchart) => "流程图",
    (UiLocale::ZhCn, DiagramKind::Class) => "UML 类图",
    (UiLocale::ZhCn, DiagramKind::Er) => "ER 图",
    (UiLocale::ZhCn, DiagramKind::State) => "状态机",
    (UiLocale::ZhCn, DiagramKind::C4) => "C4 架构",
    (UiLocale::ZhCn, DiagramKind::Gantt) => "甘特图",
  }
}

#[must_use]
pub const fn sample_label(locale: UiLocale, sample: BuiltInSample) -> &'static str {
  match (locale, sample) {
    (UiLocale::En, BuiltInSample::Arch) => "Architecture",
    (UiLocale::En, BuiltInSample::Mindmap) => "Mindmap",
    (UiLocale::En, BuiltInSample::Sequence) => "Sequence",
    (UiLocale::En, BuiltInSample::Flowchart) => "Flowchart",
    (UiLocale::En, BuiltInSample::Class) => "UML Class",
    (UiLocale::En, BuiltInSample::Er) => "ER Schema",
    (UiLocale::En, BuiltInSample::State) => "State Machine",
    (UiLocale::En, BuiltInSample::C4) => "C4 Model",
    (UiLocale::En, BuiltInSample::Gantt) => "Gantt Roadmap",
    (UiLocale::ZhCn, BuiltInSample::Arch) => "分层架构图",
    (UiLocale::ZhCn, BuiltInSample::Mindmap) => "思维导图",
    (UiLocale::ZhCn, BuiltInSample::Sequence) => "UML 时序图",
    (UiLocale::ZhCn, BuiltInSample::Flowchart) => "流程图",
    (UiLocale::ZhCn, BuiltInSample::Class) => "UML 类图",
    (UiLocale::ZhCn, BuiltInSample::Er) => "ER 关系图",
    (UiLocale::ZhCn, BuiltInSample::State) => "状态机图",
    (UiLocale::ZhCn, BuiltInSample::C4) => "C4 软件架构图",
    (UiLocale::ZhCn, BuiltInSample::Gantt) => "甘特图路线图",
  }
}

#[must_use]
pub const fn theme_preset_label(locale: UiLocale, preset: ThemePreset) -> &'static str {
  match (locale, preset) {
    (UiLocale::En, ThemePreset::EditorialLight) => "Editorial Light",
    (UiLocale::En, ThemePreset::EditorialDark) => "Editorial Dark",
    (UiLocale::En, ThemePreset::Blueprint) => "Blueprint",
    (UiLocale::En, ThemePreset::Academic) => "Academic",
    (UiLocale::En, ThemePreset::Sketch) => "Sketch",
    (UiLocale::ZhCn, ThemePreset::EditorialLight) => "编辑浅色 (Editorial Light)",
    (UiLocale::ZhCn, ThemePreset::EditorialDark) => "编辑深色 (Editorial Dark)",
    (UiLocale::ZhCn, ThemePreset::Blueprint) => "工程蓝图 (Blueprint)",
    (UiLocale::ZhCn, ThemePreset::Academic) => "学术论文 (Academic)",
    (UiLocale::ZhCn, ThemePreset::Sketch) => "手绘草图 (Sketch)",
  }
}

#[must_use]
pub const fn theme_preset_short_label(locale: UiLocale, preset: ThemePreset) -> &'static str {
  match (locale, preset) {
    (UiLocale::En, ThemePreset::EditorialLight) => "Editorial Light",
    (UiLocale::En, ThemePreset::EditorialDark) => "Editorial Dark",
    (UiLocale::En, ThemePreset::Blueprint) => "Blueprint",
    (UiLocale::En, ThemePreset::Academic) => "Academic",
    (UiLocale::En, ThemePreset::Sketch) => "Sketch",
    (UiLocale::ZhCn, ThemePreset::EditorialLight) => "编辑浅色",
    (UiLocale::ZhCn, ThemePreset::EditorialDark) => "编辑深色",
    (UiLocale::ZhCn, ThemePreset::Blueprint) => "工程蓝图",
    (UiLocale::ZhCn, ThemePreset::Academic) => "学术论文",
    (UiLocale::ZhCn, ThemePreset::Sketch) => "手绘草图",
  }
}

#[must_use]
pub const fn flow_mode_label(locale: UiLocale, mode: FlowPreviewMode) -> &'static str {
  match (locale, mode) {
    (UiLocale::En, FlowPreviewMode::Hover) => "Flow: Hover",
    (UiLocale::En, FlowPreviewMode::Auto) => "Flow: Auto",
    (UiLocale::En, FlowPreviewMode::All) => "Flow: All",
    (UiLocale::En, FlowPreviewMode::Marked) => "Flow: Marked",
    (UiLocale::En, FlowPreviewMode::Off) => "Flow: Off",
    (UiLocale::ZhCn, FlowPreviewMode::Hover) => "流动：悬停",
    (UiLocale::ZhCn, FlowPreviewMode::Auto) => "流动：自动",
    (UiLocale::ZhCn, FlowPreviewMode::All) => "流动：全部",
    (UiLocale::ZhCn, FlowPreviewMode::Marked) => "流动：仅标记",
    (UiLocale::ZhCn, FlowPreviewMode::Off) => "流动：关闭",
  }
}

#[must_use]
pub const fn flow_mode_option_label(locale: UiLocale, mode: FlowPreviewMode) -> &'static str {
  match (locale, mode) {
    (UiLocale::En, FlowPreviewMode::Hover) => "On Hover (0% Idle CPU)",
    (UiLocale::En, FlowPreviewMode::Auto) => "Auto (Flowchart & Class)",
    (UiLocale::En, FlowPreviewMode::All) => "All Edges",
    (UiLocale::En, FlowPreviewMode::Marked) => "Marked Edges Only",
    (UiLocale::En, FlowPreviewMode::Off) => "Off (Pause All)",
    (UiLocale::ZhCn, FlowPreviewMode::Hover) => "悬停流动（空闲 0% CPU）",
    (UiLocale::ZhCn, FlowPreviewMode::Auto) => "自动（流程图与类图）",
    (UiLocale::ZhCn, FlowPreviewMode::All) => "全部连线流动",
    (UiLocale::ZhCn, FlowPreviewMode::Marked) => "仅标记 animated 的连线",
    (UiLocale::ZhCn, FlowPreviewMode::Off) => "关闭（暂停全部动画）",
  }
}

#[must_use]
pub const fn export_theme_mode_label(locale: UiLocale, mode: ExportThemeMode) -> &'static str {
  match (locale, mode) {
    (UiLocale::En, ExportThemeMode::Both) => "Editorial Light + Dark",
    (UiLocale::En, ExportThemeMode::Light) => "Editorial Light Only",
    (UiLocale::En, ExportThemeMode::Dark) => "Editorial Dark Only",
    (UiLocale::En, ExportThemeMode::Current) => "Active Theme Preset Only",
    (UiLocale::En, ExportThemeMode::All) => "All 5 Themes Bundle",
    (UiLocale::ZhCn, ExportThemeMode::Both) => "浅色 + 深色双主题",
    (UiLocale::ZhCn, ExportThemeMode::Light) => "仅浅色主题 (Editorial Light)",
    (UiLocale::ZhCn, ExportThemeMode::Dark) => "仅深色主题 (Editorial Dark)",
    (UiLocale::ZhCn, ExportThemeMode::Current) => "仅当前激活主题",
    (UiLocale::ZhCn, ExportThemeMode::All) => "全部 5 套主题打包",
  }
}

#[must_use]
pub fn export_button_label(locale: UiLocale, mode: ExportThemeMode, active: ThemePreset) -> String {
  match (locale, mode) {
    (UiLocale::En, ExportThemeMode::Both) => "Export Light + Dark Bundle".to_owned(),
    (UiLocale::En, ExportThemeMode::Light) => "Export Editorial Light".to_owned(),
    (UiLocale::En, ExportThemeMode::Dark) => "Export Editorial Dark".to_owned(),
    (UiLocale::En, ExportThemeMode::Current) => format!("Export {}", active.label()),
    (UiLocale::En, ExportThemeMode::All) => "Export All 5 Themes".to_owned(),
    (UiLocale::ZhCn, ExportThemeMode::Both) => "导出浅色 + 深色双主题".to_owned(),
    (UiLocale::ZhCn, ExportThemeMode::Light) => "导出浅色主题".to_owned(),
    (UiLocale::ZhCn, ExportThemeMode::Dark) => "导出深色主题".to_owned(),
    (UiLocale::ZhCn, ExportThemeMode::Current) => {
      format!("导出 {}", theme_preset_short_label(locale, active))
    }
    (UiLocale::ZhCn, ExportThemeMode::All) => "导出全部 5 套主题".to_owned(),
  }
}

#[must_use]
pub const fn png_scale_label(locale: UiLocale, scale: u8) -> &'static str {
  match (locale, scale) {
    (UiLocale::En, 1) => "1x (Standard)",
    (UiLocale::En, 2) => "2x (Retina)",
    (UiLocale::En, _) => "3x (Print)",
    (UiLocale::ZhCn, 1) => "1x（标准）",
    (UiLocale::ZhCn, 2) => "2x（高清 Retina）",
    (UiLocale::ZhCn, _) => "3x（印刷超清）",
  }
}

#[must_use]
pub const fn entity_kind_label(locale: UiLocale, kind: EntityKind) -> &'static str {
  match (locale, kind) {
    (UiLocale::En, EntityKind::Node) => "Node",
    (UiLocale::En, EntityKind::Edge) => "Edge",
    (UiLocale::En, EntityKind::Group) => "Group",
    (UiLocale::En, EntityKind::Layer) => "Layer",
    (UiLocale::En, EntityKind::Label) => "Label",
    (UiLocale::ZhCn, EntityKind::Node) => "节点",
    (UiLocale::ZhCn, EntityKind::Edge) => "连线",
    (UiLocale::ZhCn, EntityKind::Group) => "分组",
    (UiLocale::ZhCn, EntityKind::Layer) => "泳道层",
    (UiLocale::ZhCn, EntityKind::Label) => "标签",
  }
}

#[must_use]
pub fn entity_field_title(locale: UiLocale, english_title: &'static str) -> &'static str {
  if !locale.is_zh() {
    return english_title;
  }
  match english_title {
    "Node Title" => "节点标题",
    "Subtitle" => "副标题",
    "Node Label" => "节点名称",
    "Participant Label" => "参与者名称",
    "Class Name" => "类名",
    "Entity Name" => "实体名称",
    "State Label" => "状态名称",
    "Layer Name" => "泳道层名称",
    "Group Label" => "分组名称",
    "Edge Label" => "连线标签",
    "Message Label" => "消息标签",
    "Relation Label" => "关系标签",
    "Transition Event" => "触发事件",
    "Guard" => "守卫条件",
    "Element Name" => "元素名称",
    "Description" => "职责说明",
    "Boundary Title" => "边界名称",
    "Protocol / Technology" => "协议 / 技术栈",
    "Task Label" => "任务名称",
    "Owner / Tag" => "负责人 / 标签",
    "Section Title" => "泳道分组名",
    "Dependency Label" => "依赖说明",
    _ => english_title,
  }
}

#[must_use]
pub const fn gantt_tick_unit_label(locale: UiLocale, unit: GanttTickUnit) -> &'static str {
  match (locale, unit) {
    (UiLocale::En, GanttTickUnit::Auto) => "Auto",
    (UiLocale::En, GanttTickUnit::Day) => "Day",
    (UiLocale::En, GanttTickUnit::Week) => "Week",
    (UiLocale::En, GanttTickUnit::Month) => "Month",
    (UiLocale::En, GanttTickUnit::Quarter) => "Quarter",
    (UiLocale::ZhCn, GanttTickUnit::Auto) => "自动",
    (UiLocale::ZhCn, GanttTickUnit::Day) => "按天",
    (UiLocale::ZhCn, GanttTickUnit::Week) => "按周",
    (UiLocale::ZhCn, GanttTickUnit::Month) => "按月",
    (UiLocale::ZhCn, GanttTickUnit::Quarter) => "按季",
  }
}

#[must_use]
pub const fn gantt_task_status_label(locale: UiLocale, status: GanttTaskStatus) -> &'static str {
  match (locale, status) {
    (UiLocale::En, GanttTaskStatus::Planned) => "Planned",
    (UiLocale::En, GanttTaskStatus::Active) => "Active",
    (UiLocale::En, GanttTaskStatus::Done) => "Done",
    (UiLocale::En, GanttTaskStatus::Critical) => "Critical",
    (UiLocale::En, GanttTaskStatus::Milestone) => "Milestone",
    (UiLocale::ZhCn, GanttTaskStatus::Planned) => "计划中 (Planned)",
    (UiLocale::ZhCn, GanttTaskStatus::Active) => "进行中 (Active)",
    (UiLocale::ZhCn, GanttTaskStatus::Done) => "已完成 (Done)",
    (UiLocale::ZhCn, GanttTaskStatus::Critical) => "关键路径 (Critical)",
    (UiLocale::ZhCn, GanttTaskStatus::Milestone) => "里程碑 (Milestone)",
  }
}

#[must_use]
pub const fn c4_level_label(locale: UiLocale, level: C4Level) -> &'static str {
  match (locale, level) {
    (UiLocale::En, C4Level::Context) => "Context",
    (UiLocale::En, C4Level::Container) => "Container",
    (UiLocale::En, C4Level::Component) => "Component",
    (UiLocale::ZhCn, C4Level::Context) => "系统上下文",
    (UiLocale::ZhCn, C4Level::Container) => "容器视图",
    (UiLocale::ZhCn, C4Level::Component) => "组件视图",
  }
}

#[must_use]
pub const fn c4_element_kind_label(locale: UiLocale, kind: C4ElementKind) -> &'static str {
  match (locale, kind) {
    (UiLocale::En, C4ElementKind::Person) => "Person",
    (UiLocale::En, C4ElementKind::ExternalPerson) => "External Person",
    (UiLocale::En, C4ElementKind::System) => "Software System",
    (UiLocale::En, C4ElementKind::ExternalSystem) => "External System",
    (UiLocale::En, C4ElementKind::Container) => "Container",
    (UiLocale::En, C4ElementKind::Component) => "Component",
    (UiLocale::En, C4ElementKind::Database) => "Database",
    (UiLocale::En, C4ElementKind::Queue) => "Queue / Broker",
    (UiLocale::ZhCn, C4ElementKind::Person) => "人物角色 (Person)",
    (UiLocale::ZhCn, C4ElementKind::ExternalPerson) => "外部人物 (External Person)",
    (UiLocale::ZhCn, C4ElementKind::System) => "软件系统 (System)",
    (UiLocale::ZhCn, C4ElementKind::ExternalSystem) => "外部系统 (External System)",
    (UiLocale::ZhCn, C4ElementKind::Container) => "应用容器 (Container)",
    (UiLocale::ZhCn, C4ElementKind::Component) => "内部组件 (Component)",
    (UiLocale::ZhCn, C4ElementKind::Database) => "数据库 (Database)",
    (UiLocale::ZhCn, C4ElementKind::Queue) => "消息队列 (Queue)",
  }
}

#[must_use]
pub const fn theme_token_label(locale: UiLocale, field: ThemeTokenField) -> &'static str {
  match (locale, field) {
    (UiLocale::En, ThemeTokenField::Bg) => "Background",
    (UiLocale::En, ThemeTokenField::Surface) => "Surface",
    (UiLocale::En, ThemeTokenField::Border) => "Border",
    (UiLocale::En, ThemeTokenField::Ink) => "Ink",
    (UiLocale::En, ThemeTokenField::Muted) => "Muted",
    (UiLocale::En, ThemeTokenField::Accent) => "Accent",
    (UiLocale::ZhCn, ThemeTokenField::Bg) => "画布背景",
    (UiLocale::ZhCn, ThemeTokenField::Surface) => "卡片表面",
    (UiLocale::ZhCn, ThemeTokenField::Border) => "边框线条",
    (UiLocale::ZhCn, ThemeTokenField::Ink) => "主文字色",
    (UiLocale::ZhCn, ThemeTokenField::Muted) => "次文字色",
    (UiLocale::ZhCn, ThemeTokenField::Accent) => "强调主色",
  }
}

#[must_use]
pub const fn edge_line_style_label(locale: UiLocale, style: EdgeLineStyle) -> &'static str {
  match (locale, style) {
    (UiLocale::En, EdgeLineStyle::Solid) => "Solid",
    (UiLocale::En, EdgeLineStyle::Dashed) => "Dashed",
    (UiLocale::En, EdgeLineStyle::Dotted) => "Dotted",
    (UiLocale::En, EdgeLineStyle::Thick) => "Thick",
    (UiLocale::ZhCn, EdgeLineStyle::Solid) => "实线",
    (UiLocale::ZhCn, EdgeLineStyle::Dashed) => "虚线",
    (UiLocale::ZhCn, EdgeLineStyle::Dotted) => "点线",
    (UiLocale::ZhCn, EdgeLineStyle::Thick) => "粗线",
  }
}

#[must_use]
pub const fn icon_category_label(locale: UiLocale, cat: IconCategory) -> &'static str {
  match (locale, cat) {
    (UiLocale::En, IconCategory::Language) => "Language",
    (UiLocale::En, IconCategory::Database) => "Database",
    (UiLocale::En, IconCategory::Messaging) => "Messaging",
    (UiLocale::En, IconCategory::Cloud) => "Cloud",
    (UiLocale::En, IconCategory::Network) => "Network",
    (UiLocale::En, IconCategory::Client) => "Client",
    (UiLocale::En, IconCategory::AiInfra) => "AI & Infra",
    (UiLocale::ZhCn, IconCategory::Language) => "语言",
    (UiLocale::ZhCn, IconCategory::Database) => "数据库",
    (UiLocale::ZhCn, IconCategory::Messaging) => "消息/RPC",
    (UiLocale::ZhCn, IconCategory::Cloud) => "云原生",
    (UiLocale::ZhCn, IconCategory::Network) => "网关/安全",
    (UiLocale::ZhCn, IconCategory::Client) => "终端",
    (UiLocale::ZhCn, IconCategory::AiInfra) => "AI/算力",
  }
}

#[must_use]
pub const fn edge_marker_label(locale: UiLocale, marker: EdgeMarker) -> &'static str {
  match (locale, marker) {
    (UiLocale::En, EdgeMarker::None) => "None",
    (UiLocale::En, EdgeMarker::Arrow) => "Filled Arrow",
    (UiLocale::En, EdgeMarker::OpenArrow) => "Open Arrow",
    (UiLocale::En, EdgeMarker::HollowTriangle) => "Hollow Triangle",
    (UiLocale::En, EdgeMarker::FilledDiamond) => "Filled Diamond",
    (UiLocale::En, EdgeMarker::HollowDiamond) => "Hollow Diamond",
    (UiLocale::En, EdgeMarker::Cross) => "Cross",
    (UiLocale::En, EdgeMarker::Dot) => "Dot",
    (UiLocale::En, EdgeMarker::ErOne) => "One (1)",
    (UiLocale::En, EdgeMarker::ErZeroOne) => "Zero or One (0..1)",
    (UiLocale::En, EdgeMarker::ErOneMore) => "One or More (1..*)",
    (UiLocale::En, EdgeMarker::ErZeroMore) => "Zero or More (0..*)",
    (UiLocale::ZhCn, EdgeMarker::None) => "无端头",
    (UiLocale::ZhCn, EdgeMarker::Arrow) => "实心箭头",
    (UiLocale::ZhCn, EdgeMarker::OpenArrow) => "开放箭头",
    (UiLocale::ZhCn, EdgeMarker::HollowTriangle) => "空心三角（继承）",
    (UiLocale::ZhCn, EdgeMarker::FilledDiamond) => "实心菱形（组合）",
    (UiLocale::ZhCn, EdgeMarker::HollowDiamond) => "空心菱形（聚合）",
    (UiLocale::ZhCn, EdgeMarker::Cross) => "叉号（中断）",
    (UiLocale::ZhCn, EdgeMarker::Dot) => "圆点",
    (UiLocale::ZhCn, EdgeMarker::ErOne) => "唯一 (1)",
    (UiLocale::ZhCn, EdgeMarker::ErZeroOne) => "零或一 (0..1)",
    (UiLocale::ZhCn, EdgeMarker::ErOneMore) => "一或多 (1..*)",
    (UiLocale::ZhCn, EdgeMarker::ErZeroMore) => "零或多 (0..*)",
  }
}

#[must_use]
pub const fn edge_marker_short_label(locale: UiLocale, marker: EdgeMarker) -> &'static str {
  match (locale, marker) {
    (UiLocale::En, EdgeMarker::None) => "None",
    (UiLocale::En, EdgeMarker::Arrow) => "Filled",
    (UiLocale::En, EdgeMarker::OpenArrow) => "Open",
    (UiLocale::En, EdgeMarker::HollowTriangle) => "Inherit",
    (UiLocale::En, EdgeMarker::FilledDiamond) => "Comp",
    (UiLocale::En, EdgeMarker::HollowDiamond) => "Aggr",
    (UiLocale::En, EdgeMarker::Cross) => "Cross",
    (UiLocale::En, EdgeMarker::Dot) => "Dot",
    (UiLocale::En, EdgeMarker::ErOne) => "1",
    (UiLocale::En, EdgeMarker::ErZeroOne) => "0..1",
    (UiLocale::En, EdgeMarker::ErOneMore) => "1..*",
    (UiLocale::En, EdgeMarker::ErZeroMore) => "0..*",
    (UiLocale::ZhCn, EdgeMarker::None) => "无",
    (UiLocale::ZhCn, EdgeMarker::Arrow) => "实箭",
    (UiLocale::ZhCn, EdgeMarker::OpenArrow) => "开箭",
    (UiLocale::ZhCn, EdgeMarker::HollowTriangle) => "继承",
    (UiLocale::ZhCn, EdgeMarker::FilledDiamond) => "组合",
    (UiLocale::ZhCn, EdgeMarker::HollowDiamond) => "聚合",
    (UiLocale::ZhCn, EdgeMarker::Cross) => "叉号",
    (UiLocale::ZhCn, EdgeMarker::Dot) => "圆点",
    (UiLocale::ZhCn, EdgeMarker::ErOne) => "1",
    (UiLocale::ZhCn, EdgeMarker::ErZeroOne) => "0..1",
    (UiLocale::ZhCn, EdgeMarker::ErOneMore) => "1..*",
    (UiLocale::ZhCn, EdgeMarker::ErZeroMore) => "0..*",
  }
}

#[must_use]
pub const fn edge_kind_label(locale: UiLocale, kind: EdgeKind) -> &'static str {
  match (locale, kind) {
    (UiLocale::En, EdgeKind::Normal) => "Normal",
    (UiLocale::En, EdgeKind::Main) => "Main Path",
    (UiLocale::En, EdgeKind::Dashed) => "Dashed",
    (UiLocale::En, EdgeKind::Error) => "Error",
    (UiLocale::ZhCn, EdgeKind::Normal) => "普通",
    (UiLocale::ZhCn, EdgeKind::Main) => "主链路",
    (UiLocale::ZhCn, EdgeKind::Dashed) => "虚线",
    (UiLocale::ZhCn, EdgeKind::Error) => "异常",
  }
}

#[must_use]
pub const fn class_relation_label(locale: UiLocale, kind: ClassRelationKind) -> &'static str {
  match (locale, kind) {
    (UiLocale::En, ClassRelationKind::Inheritance) => "Inheritance",
    (UiLocale::En, ClassRelationKind::Realization) => "Realization",
    (UiLocale::En, ClassRelationKind::Composition) => "Composition",
    (UiLocale::En, ClassRelationKind::Aggregation) => "Aggregation",
    (UiLocale::En, ClassRelationKind::Association) => "Association",
    (UiLocale::En, ClassRelationKind::Link) => "Plain Link",
    (UiLocale::En, ClassRelationKind::Dependency) => "Dependency",
    (UiLocale::ZhCn, ClassRelationKind::Inheritance) => "继承",
    (UiLocale::ZhCn, ClassRelationKind::Realization) => "实现",
    (UiLocale::ZhCn, ClassRelationKind::Composition) => "组合",
    (UiLocale::ZhCn, ClassRelationKind::Aggregation) => "聚合",
    (UiLocale::ZhCn, ClassRelationKind::Association) => "关联",
    (UiLocale::ZhCn, ClassRelationKind::Link) => "无向连接",
    (UiLocale::ZhCn, ClassRelationKind::Dependency) => "依赖",
  }
}

#[must_use]
pub const fn cardinality_label(locale: UiLocale, card: Cardinality) -> &'static str {
  match (locale, card) {
    (UiLocale::En, Cardinality::One) => "One (1)",
    (UiLocale::En, Cardinality::ZeroOrOne) => "Zero or One (0..1)",
    (UiLocale::En, Cardinality::OneOrMore) => "One or More (1..*)",
    (UiLocale::En, Cardinality::ZeroOrMore) => "Zero or More (0..*)",
    (UiLocale::ZhCn, Cardinality::One) => "唯一 (1)",
    (UiLocale::ZhCn, Cardinality::ZeroOrOne) => "零或一 (0..1)",
    (UiLocale::ZhCn, Cardinality::OneOrMore) => "一或多 (1..*)",
    (UiLocale::ZhCn, Cardinality::ZeroOrMore) => "零或多 (0..*)",
  }
}

#[must_use]
pub const fn message_kind_label(locale: UiLocale, kind: MessageKind) -> &'static str {
  match (locale, kind) {
    (UiLocale::En, MessageKind::Sync) => "Sync",
    (UiLocale::En, MessageKind::Async) => "Async",
    (UiLocale::En, MessageKind::Return) => "Return",
    (UiLocale::En, MessageKind::Error) => "Error",
    (UiLocale::ZhCn, MessageKind::Sync) => "同步调用",
    (UiLocale::ZhCn, MessageKind::Async) => "异步消息",
    (UiLocale::ZhCn, MessageKind::Return) => "返回",
    (UiLocale::ZhCn, MessageKind::Error) => "异常中断",
  }
}

#[must_use]
pub const fn arch_shape_label(locale: UiLocale, shape: ArchShape) -> &'static str {
  match (locale, shape) {
    (UiLocale::En, ArchShape::Auto) => "Auto",
    (UiLocale::En, ArchShape::Card) => "Card",
    (UiLocale::En, ArchShape::Queue) => "Queue",
    (UiLocale::En, ArchShape::Macro) => "Macro",
    (UiLocale::En, ArchShape::Kernel) => "Kernel",
    (UiLocale::En, ArchShape::Database) => "Database",
    (UiLocale::En, ArchShape::Container) => "Container",
    (UiLocale::En, ArchShape::Cloud) => "Cloud",
    (UiLocale::En, ArchShape::Gateway) => "Gateway",
    (UiLocale::En, ArchShape::Cache) => "Cache",
    (UiLocale::En, ArchShape::User) => "User",
    (UiLocale::ZhCn, ArchShape::Auto) => "自动",
    (UiLocale::ZhCn, ArchShape::Card) => "卡片",
    (UiLocale::ZhCn, ArchShape::Queue) => "队列",
    (UiLocale::ZhCn, ArchShape::Macro) => "宏组件",
    (UiLocale::ZhCn, ArchShape::Kernel) => "内核",
    (UiLocale::ZhCn, ArchShape::Database) => "数据库",
    (UiLocale::ZhCn, ArchShape::Container) => "容器",
    (UiLocale::ZhCn, ArchShape::Cloud) => "云服务",
    (UiLocale::ZhCn, ArchShape::Gateway) => "网关",
    (UiLocale::ZhCn, ArchShape::Cache) => "缓存",
    (UiLocale::ZhCn, ArchShape::User) => "用户",
  }
}

#[must_use]
pub const fn flow_shape_label(locale: UiLocale, shape: FlowShape) -> &'static str {
  match (locale, shape) {
    (UiLocale::En, FlowShape::Start) => "Start",
    (UiLocale::En, FlowShape::End) => "End",
    (UiLocale::En, FlowShape::Process) => "Process",
    (UiLocale::En, FlowShape::Decision) => "Decision",
    (UiLocale::En, FlowShape::Io) => "I/O",
    (UiLocale::En, FlowShape::Database) => "Database",
    (UiLocale::En, FlowShape::Queue) => "Queue",
    (UiLocale::En, FlowShape::Subroutine) => "Subroutine",
    (UiLocale::En, FlowShape::Cloud) => "Cloud",
    (UiLocale::En, FlowShape::Gateway) => "Gateway",
    (UiLocale::En, FlowShape::Cache) => "Cache",
    (UiLocale::En, FlowShape::User) => "User",
    (UiLocale::ZhCn, FlowShape::Start) => "开始",
    (UiLocale::ZhCn, FlowShape::End) => "结束",
    (UiLocale::ZhCn, FlowShape::Process) => "处理步骤",
    (UiLocale::ZhCn, FlowShape::Decision) => "条件分支",
    (UiLocale::ZhCn, FlowShape::Io) => "输入/输出",
    (UiLocale::ZhCn, FlowShape::Database) => "数据库",
    (UiLocale::ZhCn, FlowShape::Queue) => "消息队列",
    (UiLocale::ZhCn, FlowShape::Subroutine) => "子流程",
    (UiLocale::ZhCn, FlowShape::Cloud) => "云服务",
    (UiLocale::ZhCn, FlowShape::Gateway) => "网关",
    (UiLocale::ZhCn, FlowShape::Cache) => "缓存",
    (UiLocale::ZhCn, FlowShape::User) => "用户",
  }
}

#[must_use]
pub const fn state_kind_label(locale: UiLocale, kind: StateKind) -> &'static str {
  match (locale, kind) {
    (UiLocale::En, StateKind::Initial) => "Initial",
    (UiLocale::En, StateKind::Final) => "Final",
    (UiLocale::En, StateKind::Normal) => "State",
    (UiLocale::En, StateKind::Choice) => "Choice",
    (UiLocale::En, StateKind::ForkJoin) => "Fork / Join",
    (UiLocale::ZhCn, StateKind::Initial) => "初始状态",
    (UiLocale::ZhCn, StateKind::Final) => "终止状态",
    (UiLocale::ZhCn, StateKind::Normal) => "普通状态",
    (UiLocale::ZhCn, StateKind::Choice) => "条件判断",
    (UiLocale::ZhCn, StateKind::ForkJoin) => "并发分叉/汇合",
  }
}

#[must_use]
pub const fn participant_kind_label(locale: UiLocale, kind: ParticipantKind) -> &'static str {
  match (locale, kind) {
    (UiLocale::En, ParticipantKind::Actor) => "Actor",
    (UiLocale::En, ParticipantKind::Client) => "Client",
    (UiLocale::En, ParticipantKind::Service) => "Service",
    (UiLocale::En, ParticipantKind::Database) => "Database",
    (UiLocale::En, ParticipantKind::Queue) => "Queue",
    (UiLocale::En, ParticipantKind::External) => "External",
    (UiLocale::ZhCn, ParticipantKind::Actor) => "用户角色",
    (UiLocale::ZhCn, ParticipantKind::Client) => "客户端",
    (UiLocale::ZhCn, ParticipantKind::Service) => "服务端",
    (UiLocale::ZhCn, ParticipantKind::Database) => "数据库",
    (UiLocale::ZhCn, ParticipantKind::Queue) => "队列",
    (UiLocale::ZhCn, ParticipantKind::External) => "外部系统",
  }
}

#[must_use]
pub const fn class_stereotype_label(locale: UiLocale, st: ClassStereotype) -> &'static str {
  match (locale, st) {
    (UiLocale::En, ClassStereotype::Class) => "Class",
    (UiLocale::En, ClassStereotype::Interface) => "Interface",
    (UiLocale::En, ClassStereotype::Abstract) => "Abstract",
    (UiLocale::En, ClassStereotype::Enum) => "Enum",
    (UiLocale::En, ClassStereotype::Struct) => "Struct",
    (UiLocale::En, ClassStereotype::Trait) => "Trait",
    (UiLocale::En, ClassStereotype::Service) => "Service",
    (UiLocale::ZhCn, ClassStereotype::Class) => "类 (Class)",
    (UiLocale::ZhCn, ClassStereotype::Interface) => "接口 (Interface)",
    (UiLocale::ZhCn, ClassStereotype::Abstract) => "抽象类 (Abstract)",
    (UiLocale::ZhCn, ClassStereotype::Enum) => "枚举 (Enum)",
    (UiLocale::ZhCn, ClassStereotype::Struct) => "结构体 (Struct)",
    (UiLocale::ZhCn, ClassStereotype::Trait) => "特征 (Trait)",
    (UiLocale::ZhCn, ClassStereotype::Service) => "服务 (Service)",
  }
}

#[must_use]
pub const fn visibility_label(locale: UiLocale, vis: Visibility) -> &'static str {
  match (locale, vis) {
    (UiLocale::En, Visibility::Public) => "+ Public",
    (UiLocale::En, Visibility::Private) => "- Private",
    (UiLocale::En, Visibility::Protected) => "# Protected",
    (UiLocale::En, Visibility::Package) => "~ Package",
    (UiLocale::ZhCn, Visibility::Public) => "+ 公开",
    (UiLocale::ZhCn, Visibility::Private) => "- 私有",
    (UiLocale::ZhCn, Visibility::Protected) => "# 受保护",
    (UiLocale::ZhCn, Visibility::Package) => "~ 包内",
  }
}

#[must_use]
pub const fn er_key_kind_label(locale: UiLocale, key: ErKeyKind) -> &'static str {
  match (locale, key) {
    (UiLocale::En, ErKeyKind::Pk) => "PK (Primary)",
    (UiLocale::En, ErKeyKind::Fk) => "FK (Foreign)",
    (UiLocale::En, ErKeyKind::Uk) => "UK (Unique)",
    (UiLocale::ZhCn, ErKeyKind::Pk) => "PK（主键）",
    (UiLocale::ZhCn, ErKeyKind::Fk) => "FK（外键）",
    (UiLocale::ZhCn, ErKeyKind::Uk) => "UK（唯一）",
  }
}

#[must_use]
pub const fn tone_label(locale: UiLocale, tone: Tone) -> &'static str {
  match (locale, tone) {
    (UiLocale::En, Tone::Blue) => "Blue",
    (UiLocale::En, Tone::Green) => "Green",
    (UiLocale::En, Tone::Purple) => "Purple",
    (UiLocale::En, Tone::Amber) => "Amber",
    (UiLocale::En, Tone::Red) => "Red",
    (UiLocale::En, Tone::Teal) => "Teal",
    (UiLocale::En, Tone::Slate) => "Slate",
    (UiLocale::En, Tone::Neutral) => "Neutral",
    (UiLocale::ZhCn, Tone::Blue) => "靛蓝",
    (UiLocale::ZhCn, Tone::Green) => "翠绿",
    (UiLocale::ZhCn, Tone::Purple) => "紫罗兰",
    (UiLocale::ZhCn, Tone::Amber) => "琥珀橙",
    (UiLocale::ZhCn, Tone::Red) => "绯红",
    (UiLocale::ZhCn, Tone::Teal) => "青碧",
    (UiLocale::ZhCn, Tone::Slate) => "石板灰",
    (UiLocale::ZhCn, Tone::Neutral) => "中性灰",
  }
}

#[must_use]
pub const fn side_label(locale: UiLocale, side: Side) -> &'static str {
  match (locale, side) {
    (UiLocale::En, Side::Top) => "Top",
    (UiLocale::En, Side::Bottom) => "Bottom",
    (UiLocale::En, Side::Left) => "Left",
    (UiLocale::En, Side::Right) => "Right",
    (UiLocale::ZhCn, Side::Top) => "顶部",
    (UiLocale::ZhCn, Side::Bottom) => "底部",
    (UiLocale::ZhCn, Side::Left) => "左侧",
    (UiLocale::ZhCn, Side::Right) => "右侧",
  }
}

#[must_use]
pub const fn corridor_label(locale: UiLocale, corridor: Corridor) -> &'static str {
  match (locale, corridor) {
    (UiLocale::En, Corridor::Left) => "Left Outer Corridor",
    (UiLocale::En, Corridor::Right) => "Right Outer Corridor",
    (UiLocale::En, Corridor::Top) => "Top Outer Corridor",
    (UiLocale::En, Corridor::Bottom) => "Bottom Outer Corridor",
    (UiLocale::ZhCn, Corridor::Left) => "左侧外走廊",
    (UiLocale::ZhCn, Corridor::Right) => "右侧外走廊",
    (UiLocale::ZhCn, Corridor::Top) => "顶部外走廊",
    (UiLocale::ZhCn, Corridor::Bottom) => "底部外走廊",
  }
}

#[must_use]
pub const fn flow_direction_label(locale: UiLocale, dir: FlowDirection) -> &'static str {
  match (locale, dir) {
    (UiLocale::En, FlowDirection::Tb) => "Top → Bottom (TB)",
    (UiLocale::En, FlowDirection::Lr) => "Left → Right (LR)",
    (UiLocale::En, FlowDirection::Bt) => "Bottom → Top (BT)",
    (UiLocale::En, FlowDirection::Rl) => "Right → Left (RL)",
    (UiLocale::ZhCn, FlowDirection::Tb) => "从上到下 (TB)",
    (UiLocale::ZhCn, FlowDirection::Lr) => "从左到右 (LR)",
    (UiLocale::ZhCn, FlowDirection::Bt) => "从下到上 (BT)",
    (UiLocale::ZhCn, FlowDirection::Rl) => "从右到左 (RL)",
  }
}

#[must_use]
pub const fn mindmap_layout_label(locale: UiLocale, layout: MindmapLayout) -> &'static str {
  match (locale, layout) {
    (UiLocale::En, MindmapLayout::Balanced) => "Balanced",
    (UiLocale::En, MindmapLayout::Right) => "Right Only",
    (UiLocale::En, MindmapLayout::Left) => "Left Only",
    (UiLocale::ZhCn, MindmapLayout::Balanced) => "左右平衡",
    (UiLocale::ZhCn, MindmapLayout::Right) => "仅向右展开",
    (UiLocale::ZhCn, MindmapLayout::Left) => "仅向左展开",
  }
}

#[must_use]
pub const fn mindmap_side_label(locale: UiLocale, side: MindmapSide) -> &'static str {
  match (locale, side) {
    (UiLocale::En, MindmapSide::Left) => "Left",
    (UiLocale::En, MindmapSide::Right) => "Right",
    (UiLocale::ZhCn, MindmapSide::Left) => "左侧分支",
    (UiLocale::ZhCn, MindmapSide::Right) => "右侧分支",
  }
}

#[must_use]
pub const fn align_label(locale: UiLocale, kind: NodeAlignKind) -> &'static str {
  match (locale, kind) {
    (UiLocale::En, NodeAlignKind::Left) => "Align Left",
    (UiLocale::En, NodeAlignKind::CenterX) => "Align Center",
    (UiLocale::En, NodeAlignKind::Right) => "Align Right",
    (UiLocale::En, NodeAlignKind::Top) => "Align Top",
    (UiLocale::En, NodeAlignKind::MiddleY) => "Align Middle",
    (UiLocale::En, NodeAlignKind::Bottom) => "Align Bottom",
    (UiLocale::ZhCn, NodeAlignKind::Left) => "左对齐",
    (UiLocale::ZhCn, NodeAlignKind::CenterX) => "水平居中",
    (UiLocale::ZhCn, NodeAlignKind::Right) => "右对齐",
    (UiLocale::ZhCn, NodeAlignKind::Top) => "顶对齐",
    (UiLocale::ZhCn, NodeAlignKind::MiddleY) => "垂直居中",
    (UiLocale::ZhCn, NodeAlignKind::Bottom) => "底对齐",
  }
}

#[must_use]
pub const fn distribute_label(locale: UiLocale, axis: NodeDistributeAxis) -> &'static str {
  match (locale, axis) {
    (UiLocale::En, NodeDistributeAxis::Horizontal) => "Distribute Horizontally",
    (UiLocale::En, NodeDistributeAxis::Vertical) => "Distribute Vertically",
    (UiLocale::ZhCn, NodeDistributeAxis::Horizontal) => "水平等距分布",
    (UiLocale::ZhCn, NodeDistributeAxis::Vertical) => "垂直等距分布",
  }
}

#[must_use]
pub const fn single_export_filter_name(locale: UiLocale, fmt: SingleExportFormat) -> &'static str {
  match (locale, fmt) {
    (UiLocale::En, SingleExportFormat::Svg) => "Scalable Vector Graphics (.svg)",
    (UiLocale::En, SingleExportFormat::Png) => "Portable Network Graphics (.png)",
    (UiLocale::En, SingleExportFormat::Pdf) => "Vector PDF Document (.pdf)",
    (UiLocale::En, SingleExportFormat::Pptx) => "Editable PowerPoint Slide (.pptx)",
    (UiLocale::ZhCn, SingleExportFormat::Svg) => "SVG 矢量图 (.svg)",
    (UiLocale::ZhCn, SingleExportFormat::Png) => "PNG 位图 (.png)",
    (UiLocale::ZhCn, SingleExportFormat::Pdf) => "PDF 矢量文档 (.pdf)",
    (UiLocale::ZhCn, SingleExportFormat::Pptx) => "可编辑 PPTX 幻灯片 (.pptx)",
  }
}

#[must_use]
pub fn warnings_badge(locale: UiLocale, errors: usize, warnings: usize) -> String {
  match locale {
    UiLocale::En => {
      if errors > 0 {
        if errors == 1 {
          "1 error".to_owned()
        } else {
          format!("{errors} errors")
        }
      } else if warnings > 0 {
        if warnings == 1 {
          "1 warning".to_owned()
        } else {
          format!("{warnings} warnings")
        }
      } else {
        "0 issues".to_owned()
      }
    }
    UiLocale::ZhCn => {
      if errors > 0 {
        format!("{errors} 条错误")
      } else if warnings > 0 {
        format!("{warnings} 条警告")
      } else {
        "0 告警".to_owned()
      }
    }
  }
}

#[must_use]
pub fn lint_tab_label(locale: UiLocale, count: usize) -> String {
  match locale {
    UiLocale::En => format!("Lint ({count})"),
    UiLocale::ZhCn => format!("质检 ({count})"),
  }
}

#[must_use]
pub fn nodes_selected_label(locale: UiLocale, count: usize) -> String {
  match locale {
    UiLocale::En => format!("{count} nodes selected"),
    UiLocale::ZhCn => format!("已选中 {count} 个节点"),
  }
}

#[must_use]
pub fn window_title(locale: UiLocale, file_label: &str, dirty: bool) -> String {
  let trimmed = file_label.trim();
  if trimmed.is_empty() {
    return "SpecDraw".to_owned();
  }
  let clean_label = match locale {
    UiLocale::En => trimmed.to_owned(),
    UiLocale::ZhCn => trimmed.replace(" (sample)", "（示例）"),
  };
  if dirty {
    format!("• {clean_label} — SpecDraw")
  } else {
    format!("{clean_label} — SpecDraw")
  }
}

#[must_use]
pub fn file_chip_label(locale: UiLocale, file_label: &str) -> String {
  match locale {
    UiLocale::En => file_label.to_owned(),
    UiLocale::ZhCn => file_label.replace(" (sample)", "（示例）"),
  }
}

/// Localizes the concise visual connector badge produced by `state::describe_edge_visual_badge`.
#[must_use]
pub fn localize_edge_visual_badge(locale: UiLocale, badge: &str) -> String {
  if !locale.is_zh() {
    return badge.to_owned();
  }
  badge
    .replace("Sequence · ", "时序 · ")
    .replace(" (Reversed)", "（反向）")
    .replace("Inheritance", "继承")
    .replace("Realization", "实现")
    .replace("Composition", "组合")
    .replace("Aggregation", "聚合")
    .replace("Association", "关联")
    .replace("Plain Link", "无向连接")
    .replace("Dependency", "依赖")
    .replace("Main Path", "主链路")
    .replace("Bidirectional", "双向")
    .replace("Custom", "自定义")
    .replace("Normal", "普通")
    .replace("Solid", "实线")
    .replace("Dashed", "虚线")
    .replace("Dotted", "点线")
    .replace("Thick", "粗线")
    .replace("Sync", "同步")
    .replace("Async", "异步")
    .replace("Return", "返回")
    .replace("Error", "异常")
}

/// Returns a localized diagnostic presentation while keeping `specdraw-core`'s
/// canonical English `DiagnosticCode` badge untouched for cross-tool consistency.
#[must_use]
pub fn localize_diagnostic(locale: UiLocale, diag: &Diagnostic) -> LocalizedDiagnostic {
  if !locale.is_zh() {
    return LocalizedDiagnostic {
      title: "",
      message: diag.message.clone(),
      suggestion: diag.suggestion.clone(),
    };
  }

  let (title, summary, suggestion) = match diag.code {
    DiagnosticCode::IrSyntaxError => (
      "IR 语法错误",
      format!("源码解析失败：{}", diag.message),
      if diag.suggestion.contains("Did you mean")
        || diag.suggestion.contains("Add required field")
        || diag.suggestion.contains("Tab")
        || diag.suggestion.contains("trailing comma")
      {
        format!(
          "{}（修正后保存或点击「应用」即可重新渲染。）",
          diag.suggestion
        )
      } else {
        "请修正左侧 IR 中的 YAML/JSON 语法错误，保存或点击「应用」即可重新渲染。".to_owned()
      },
    ),
    DiagnosticCode::DuplicateId => (
      "实体 ID 重复",
      format!("检测到重复的稳定 ID：{}", diag.message),
      "请为每个节点、分组或泳道层分配唯一的 `id`。".to_owned(),
    ),
    DiagnosticCode::UnknownRef => (
      "引用目标不存在",
      format!("连线或分组引用了未定义的 ID：{}", diag.message),
      "请核对 `from`/`to` 或 `parent` 字段是否与已声明节点 ID 一致。".to_owned(),
    ),
    DiagnosticCode::GroupCycle => (
      "分组存在循环嵌套",
      format!("检测到分组循环父子引用：{}", diag.message),
      "请打破 `groups` 中的循环 `parent` 链路，使其形成有向无环树。".to_owned(),
    ),
    DiagnosticCode::EmptyDiagram => (
      "空图表",
      "当前图表没有任何可渲染的节点或参与者。".to_owned(),
      "请至少添加一个节点/参与者，或从模板新建图表。".to_owned(),
    ),
    DiagnosticCode::TextOverflow => (
      "文字溢出边界",
      format!("节点或标签文字超出容器可用空间：{}", diag.message),
      "建议精简文案、手动插入换行，或在检查器中加宽该节点（`width`）。".to_owned(),
    ),
    DiagnosticCode::NodeOverlap => (
      "节点发生重叠",
      format!("两个节点包围盒存在重叠：{}", diag.message),
      "可拖动重叠节点拉开间距，或点击底部「自动重排」恢复干净间距。".to_owned(),
    ),
    DiagnosticCode::EdgeThroughNode => (
      "连线穿越节点",
      format!("路由线段穿过了非端点节点区域：{}", diag.message),
      "可在连线检查器中调整 `from_side`/`to_side` 端口或指定外走廊 `corridor`。".to_owned(),
    ),
    DiagnosticCode::LabelCollision => (
      "标签碰撞重叠",
      format!("连线胶囊标签与节点或其他标签发生重叠：{}", diag.message),
      "建议缩短连线标签文字，或拉开相连节点距离让路由留出标注空间。".to_owned(),
    ),
    DiagnosticCode::SubgraphBoundaryViolation => (
      "子图边界越界",
      format!("子节点超出所属分组/泳道边界：{}", diag.message),
      "请将越界节点拖回分组内部，或执行「自动重排」重新计算容器边界。".to_owned(),
    ),
    DiagnosticCode::ForbiddenToken => (
      "命中禁用词",
      format!(
        "图表文本包含 `meta.forbidden` 中声明的禁用词：{}",
        diag.message
      ),
      "请修改对应节点或标题文案，或从 `meta.forbidden` 中移除该词条。".to_owned(),
    ),
    DiagnosticCode::MissingGlyph => (
      "内置字体缺字形",
      format!(
        "文本包含内置字体未覆盖的字符（会渲染为方框）：{}",
        diag.message
      ),
      "请将缺失字符替换为 ASCII 或内置字体支持的数学/希腊符号（例如用 `^T` 替代 `ᵀ`）。".to_owned(),
    ),
    DiagnosticCode::AspectRatioOutOfRange => (
      "画布长宽比失衡",
      format!(
        "当前画布长宽比超出推荐区间（0.45..=2.60）：{}",
        diag.message
      ),
      "可切换流向 `direction`（`tb` ↔ `lr`）、将宽流程图升格为分层架构图，或平衡导图分支。"
        .to_owned(),
    ),
    DiagnosticCode::RoutingFallback => (
      "正交路由触发回退",
      format!(
        "A* 避障网格未找到无碰撞路径，已回退为折线连接：{}",
        diag.message
      ),
      "建议调整节点间距或为长跨度回边指定外走廊 `corridor`（如 `left`/`right`）。".to_owned(),
    ),
    DiagnosticCode::OrphanOverride => (
      "存在孤立视觉覆写",
      format!(
        "`overrides` 中存在已删除节点/边的残留记录：{}",
        diag.message
      ),
      "点击上方「清理孤立覆写」一键移除无效条目，不影响当前图元样式。".to_owned(),
    ),
    DiagnosticCode::DisconnectedNode => (
      "孤立无连线节点",
      format!("节点未与任何连线相连：{}", diag.message),
      "请将该节点接入主流程连线，或删除未使用的冗余节点。".to_owned(),
    ),
    DiagnosticCode::DuplicateEdge => (
      "重复平行连线",
      format!("检测到起止节点与标签完全相同的平行边：{}", diag.message),
      "建议合并重复连线，或为不同语义的平行边设置区分性标签。".to_owned(),
    ),
    DiagnosticCode::IncompleteDecision => (
      "决策分支不完整",
      format!("判断节点出边少于 2 条：{}", diag.message),
      "请补全至少 2 条带标签的条件分支（如「是 / 否」），或改为普通处理节点。".to_owned(),
    ),
    DiagnosticCode::UnusedParticipant => (
      "未参与交互的参与者",
      format!("时序图参与者未发送或接收任何消息：{}", diag.message),
      "请在 `events` 中补充与该参与者相关的消息交互，或移除该参与者。".to_owned(),
    ),
    DiagnosticCode::PlaceholderText => (
      "包含占位符文案",
      format!("文案中残留未填写的占位词：{}", diag.message),
      "请将 `TODO` / `TBD` / `FIXME` / `...` 等占位词替换为真实业务名称。".to_owned(),
    ),
    DiagnosticCode::HighEdgeCrossings => (
      "连线交叉过多",
      format!("当前图交叉边数偏高，影响可读性：{}", diag.message),
      "建议调整节点/分组顺序、切换布局方向（`tb` ↔ `lr`）、为长跨度跳线指定目的端外侧走廊 `corridor`（`left`/`right`），或改用 `layer:<id>` 泳道锚点。"
        .to_owned(),
    ),
  };

  LocalizedDiagnostic {
    title,
    message: summary,
    suggestion,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn html_lang_and_inline_selector_match_locale() {
    assert_eq!(UiLocale::En.html_lang(), "en");
    assert_eq!(UiLocale::ZhCn.html_lang(), "zh-CN");
    assert!(!UiLocale::En.is_zh());
    assert!(UiLocale::ZhCn.is_zh());
    assert_eq!(UiLocale::En.t("Settings", "设置"), "Settings");
    assert_eq!(UiLocale::ZhCn.t("Settings", "设置"), "设置");
  }

  #[test]
  fn warnings_badge_handles_singular_plural_and_chinese() {
    assert_eq!(warnings_badge(UiLocale::En, 0, 0), "0 issues");
    assert_eq!(warnings_badge(UiLocale::En, 0, 1), "1 warning");
    assert_eq!(warnings_badge(UiLocale::En, 0, 3), "3 warnings");
    assert_eq!(warnings_badge(UiLocale::En, 1, 2), "1 error");
    assert_eq!(warnings_badge(UiLocale::En, 2, 0), "2 errors");

    assert_eq!(warnings_badge(UiLocale::ZhCn, 0, 0), "0 告警");
    assert_eq!(warnings_badge(UiLocale::ZhCn, 0, 1), "1 条警告");
    assert_eq!(warnings_badge(UiLocale::ZhCn, 2, 1), "2 条错误");
  }

  #[test]
  fn all_domain_enums_produce_non_empty_bilingual_labels() {
    for locale in [UiLocale::En, UiLocale::ZhCn] {
      for pref in LocalePreference::ALL {
        assert!(!locale_preference_label(locale, pref).is_empty());
      }
      for app in UiAppearance::ALL {
        assert!(!ui_appearance_label(locale, app).is_empty());
        assert!(!ui_appearance_desc(locale, app).is_empty());
      }
      for font in CodeFontPreset::ALL {
        assert!(!code_font_preset_label(locale, *font).is_empty());
      }
      for kind in DiagramKind::ALL {
        assert!(!diagram_kind_label(locale, kind).is_empty());
      }
      for sample in BuiltInSample::ALL {
        assert!(!sample_label(locale, sample).is_empty());
      }
      for preset in ThemePreset::ALL {
        assert!(!theme_preset_label(locale, preset).is_empty());
        assert!(!theme_preset_short_label(locale, preset).is_empty());
      }
      for mode in FlowPreviewMode::ALL {
        assert!(!flow_mode_label(locale, mode).is_empty());
        assert!(!flow_mode_option_label(locale, mode).is_empty());
      }
      for style in EdgeLineStyle::ALL {
        assert!(!edge_line_style_label(locale, style).is_empty());
      }
      for marker in EdgeMarker::ALL {
        assert!(!edge_marker_label(locale, marker).is_empty());
        assert!(!edge_marker_short_label(locale, marker).is_empty());
      }
      for kind in EdgeKind::ALL {
        assert!(!edge_kind_label(locale, kind).is_empty());
      }
      for kind in ClassRelationKind::ALL {
        assert!(!class_relation_label(locale, kind).is_empty());
      }
      for card in Cardinality::ALL {
        assert!(!cardinality_label(locale, card).is_empty());
      }
      for kind in MessageKind::ALL {
        assert!(!message_kind_label(locale, kind).is_empty());
      }
      for shape in ArchShape::ALL {
        assert!(!arch_shape_label(locale, shape).is_empty());
      }
      for shape in FlowShape::ALL {
        assert!(!flow_shape_label(locale, shape).is_empty());
      }
      for kind in StateKind::ALL {
        assert!(!state_kind_label(locale, kind).is_empty());
      }
      for kind in ParticipantKind::ALL {
        assert!(!participant_kind_label(locale, kind).is_empty());
      }
      for st in ClassStereotype::ALL {
        assert!(!class_stereotype_label(locale, st).is_empty());
      }
      for vis in Visibility::ALL {
        assert!(!visibility_label(locale, vis).is_empty());
      }
      for key in ErKeyKind::ALL {
        assert!(!er_key_kind_label(locale, key).is_empty());
      }
      for tone in Tone::ALL {
        assert!(!tone_label(locale, tone).is_empty());
      }
      for dir in FlowDirection::ALL {
        assert!(!flow_direction_label(locale, dir).is_empty());
      }
      for layout in MindmapLayout::ALL {
        assert!(!mindmap_layout_label(locale, layout).is_empty());
      }
      for unit in GanttTickUnit::ALL {
        assert!(!gantt_tick_unit_label(locale, unit).is_empty());
      }
      for st in GanttTaskStatus::ALL {
        assert!(!gantt_task_status_label(locale, st).is_empty());
      }
      for scale in [1_u8, 2, 3] {
        assert!(!png_scale_label(locale, scale).is_empty());
      }
    }
  }

  #[test]
  fn localize_diagnostic_covers_all_21_codes_in_en_and_zh() {
    let all_codes = [
      DiagnosticCode::IrSyntaxError,
      DiagnosticCode::DuplicateId,
      DiagnosticCode::UnknownRef,
      DiagnosticCode::GroupCycle,
      DiagnosticCode::EmptyDiagram,
      DiagnosticCode::TextOverflow,
      DiagnosticCode::NodeOverlap,
      DiagnosticCode::EdgeThroughNode,
      DiagnosticCode::LabelCollision,
      DiagnosticCode::SubgraphBoundaryViolation,
      DiagnosticCode::ForbiddenToken,
      DiagnosticCode::MissingGlyph,
      DiagnosticCode::AspectRatioOutOfRange,
      DiagnosticCode::RoutingFallback,
      DiagnosticCode::OrphanOverride,
      DiagnosticCode::DisconnectedNode,
      DiagnosticCode::DuplicateEdge,
      DiagnosticCode::IncompleteDecision,
      DiagnosticCode::UnusedParticipant,
      DiagnosticCode::PlaceholderText,
      DiagnosticCode::HighEdgeCrossings,
    ];
    for code in all_codes {
      let diag = Diagnostic::warning(
        code,
        Some("n1".to_owned()),
        "original english detail",
        "original english fix",
      );
      let en = localize_diagnostic(UiLocale::En, &diag);
      assert_eq!(en.message, "original english detail");
      assert_eq!(en.suggestion, "original english fix");

      let zh = localize_diagnostic(UiLocale::ZhCn, &diag);
      assert!(!zh.title.is_empty(), "missing zh title for {code:?}");
      assert!(!zh.message.is_empty(), "missing zh message for {code:?}");
      assert!(
        !zh.suggestion.is_empty(),
        "missing zh suggestion for {code:?}"
      );
      assert_ne!(
        zh.suggestion, "original english fix",
        "zh suggestion must be localized for {code:?}"
      );
    }
  }
}
