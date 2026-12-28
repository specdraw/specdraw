//! Localized Command Palette action catalog and fuzzy ranking.

use super::*;

impl StudioWorkspace {
  /// Builds the searchable command palette action catalog in English.
  #[must_use]
  pub fn build_command_actions(&self) -> Vec<CommandAction> {
    self.build_command_actions_for_locale(UiLocale::En)
  }

  /// Builds the searchable command palette action catalog localized for `locale`,
  /// keeping English search aliases in `zh-CN` mode so both Chinese and English queries match.
  #[must_use]
  pub fn build_command_actions_for_locale(&self, locale: UiLocale) -> Vec<CommandAction> {
    let mk = |id: &str,
              group: &'static str,
              en: &'static str,
              zh: &'static str,
              shortcut: Option<&'static str>| CommandAction {
      id: id.to_owned(),
      group,
      label: locale.t(en, zh).to_owned(),
      keywords: if locale.is_zh() {
        en.to_owned()
      } else {
        String::new()
      },
      shortcut,
    };

    let mut actions = vec![
      mk(
        "cmd:new-diagram",
        "Actions",
        "New Diagram from Template...",
        "从模板新建图表…",
        Some("⌘N"),
      ),
      mk(
        "cmd:open-file",
        "Actions",
        "Open Diagram File...",
        "打开图表文件…",
        Some("⌘O"),
      ),
      mk(
        "cmd:save-as",
        "Actions",
        "Save Diagram As...",
        "图表另存为…",
        Some("⇧⌘S"),
      ),
      mk(
        "cmd:import-mermaid",
        "Actions",
        "Import Source (Mermaid / SQL / Prisma / Compose / Cargo / OpenAPI)...",
        "导入外部源码（Mermaid / SQL / Prisma / Compose / Cargo / OpenAPI）…",
        Some("⇧⌘M"),
      ),
      mk(
        "cmd:copy-png",
        "Actions",
        "Copy PNG Image (2x) to Clipboard",
        "拷贝 PNG 图片 (2x) 到剪贴板",
        Some("⇧⌘C"),
      ),
      mk(
        "cmd:copy-svg",
        "Actions",
        "Copy Pure SVG to Clipboard",
        "拷贝纯标准 SVG 到剪贴板",
        Some("⌥⌘C"),
      ),
      mk(
        "cmd:copy-ir",
        "Actions",
        "Copy IR Source (YAML/JSON)",
        "拷贝 IR 源码 (YAML/JSON)",
        None,
      ),
      mk(
        "cmd:export-svg-as",
        "Actions",
        "Export SVG As...",
        "导出 SVG 为…",
        None,
      ),
      mk(
        "cmd:export-png-as",
        "Actions",
        "Export PNG As...",
        "导出 PNG 为…",
        None,
      ),
      mk(
        "cmd:export-pdf-as",
        "Actions",
        "Export PDF As...",
        "导出 PDF 为…",
        None,
      ),
      mk(
        "cmd:export-pptx-as",
        "Actions",
        "Export Editable PPTX As...",
        "导出可编辑 PPTX 为…",
        None,
      ),
      mk(
        "cmd:export-dual",
        "Actions",
        "Export Dual-Theme SVG + PNG + PDF",
        "批量导出双主题 SVG + PNG + PDF",
        Some("⇧⌘E"),
      ),
      mk(
        "cmd:export-all",
        "Actions",
        "Export All 5 Themes Bundle",
        "批量导出全部 5 套主题",
        None,
      ),
      mk(
        "cmd:fit",
        "Actions",
        "Fit Canvas to Viewport",
        "画布适配视口",
        Some("⌘0"),
      ),
      mk(
        "cmd:reload-disk",
        "Actions",
        "Reload Active File from Disk",
        "从磁盘重载当前文件",
        Some("⌘R"),
      ),
      mk(
        "cmd:diff-disk",
        "View",
        "Compare with Disk (Visual Diff)",
        "对比磁盘文件（三色架构 Diff）",
        None,
      ),
      mk(
        "cmd:diff-git-head",
        "View",
        "Compare with Git HEAD (Visual Diff)",
        "对比 Git HEAD（三色架构 Diff）",
        None,
      ),
      mk(
        "cmd:exit-diff",
        "View",
        "Exit Visual Diff Mode",
        "退出可视化对比模式",
        None,
      ),
      mk(
        "cmd:toggle-left-panel",
        "View",
        "Toggle Left Sidebar (Outline & IR)",
        "切换左侧栏（大纲与 IR）",
        Some("⌘["),
      ),
      mk(
        "cmd:toggle-right-panel",
        "View",
        "Toggle Right Sidebar (Inspector)",
        "切换右侧栏（属性检查器）",
        Some("⌘]"),
      ),
      mk(
        "cmd:toggle-zen-mode",
        "View",
        "Toggle Zen Focus Mode (Hide Both Sidebars)",
        "切换专注模式（隐藏两侧栏）",
        Some("⌘\\"),
      ),
      mk(
        "cmd:toggle-minimap",
        "View",
        "Toggle Canvas Minimap Navigator",
        "切换画布缩略导览图",
        Some("M"),
      ),
      mk(
        "cmd:shortcuts",
        "View",
        "Keyboard Shortcuts Reference",
        "快捷键速查表",
        Some("?"),
      ),
      mk(
        "cmd:about",
        "View",
        "About SpecDraw (Version & MIT License)",
        "关于 SpecDraw（版本与 MIT 协议）",
        None,
      ),
      mk(
        "cmd:flow-hover",
        "Actions",
        "Flow Animation: On Hover (0% Idle CPU)",
        "连线流动：悬停流动（空闲 0% CPU）",
        None,
      ),
      mk(
        "cmd:flow-auto",
        "Actions",
        "Flow Animation: Auto (Flowchart & Class)",
        "连线流动：自动（流程图与类图）",
        None,
      ),
      mk(
        "cmd:flow-all",
        "Actions",
        "Flow Animation: All Edges",
        "连线流动：全部连线",
        None,
      ),
      mk(
        "cmd:flow-marked",
        "Actions",
        "Flow Animation: Marked Edges Only",
        "连线流动：仅标记连线",
        None,
      ),
      mk(
        "cmd:flow-off",
        "Actions",
        "Flow Animation: Off (Pause All)",
        "连线流动：关闭（暂停全部）",
        None,
      ),
      mk(
        "cmd:theme-light",
        "Actions",
        "Switch Theme: Editorial Light",
        "切换图表主题：编辑浅色 (Editorial Light)",
        None,
      ),
      mk(
        "cmd:theme-dark",
        "Actions",
        "Switch Theme: Editorial Dark",
        "切换图表主题：编辑深色 (Editorial Dark)",
        None,
      ),
      mk(
        "cmd:theme-blueprint",
        "Actions",
        "Switch Theme: Blueprint",
        "切换图表主题：工程蓝图 (Blueprint)",
        None,
      ),
      mk(
        "cmd:theme-academic",
        "Actions",
        "Switch Theme: Academic",
        "切换图表主题：学术论文 (Academic)",
        None,
      ),
      mk(
        "cmd:theme-sketch",
        "Actions",
        "Switch Theme: Sketch",
        "切换图表主题：手绘草图 (Sketch)",
        None,
      ),
      mk(
        "cmd:settings",
        "Actions",
        "Open Studio Settings…",
        "打开应用设置（语言、外观与字体）…",
        Some("⌘,"),
      ),
      mk(
        "cmd:editor-font",
        "Actions",
        "Code Editor Font & Size…",
        "代码编辑器字体与字号…",
        None,
      ),
      mk(
        "cmd:undo",
        "Actions",
        "Undo Last Edit",
        "撤销上一步编辑",
        Some("⌘Z"),
      ),
      mk(
        "cmd:redo",
        "Actions",
        "Redo Last Edit",
        "重做上一步编辑",
        Some("⇧⌘Z"),
      ),
      mk(
        "cmd:add-node",
        "Edit",
        "Add Semantic Node",
        "添加语义节点",
        None,
      ),
      mk(
        "cmd:duplicate-node",
        "Edit",
        "Duplicate Selected Node",
        "复制选中节点",
        Some("⌘D"),
      ),
      mk(
        "cmd:connect-canvas",
        "Edit",
        "Connect from Selected Node on Canvas",
        "在画布上从选中节点开始连线",
        Some("C"),
      ),
      mk(
        "cmd:connect-node",
        "Edit",
        "Connect Selected Node to…",
        "将选中节点连接至…",
        None,
      ),
      mk(
        "cmd:auto-layout",
        "Edit",
        "Auto-Layout Diagram (Clear Pinned Positions)",
        "自动重排图表（清空固定坐标）",
        None,
      ),
      mk(
        "cmd:delete-selected",
        "Actions",
        "Delete Selected Node / Edge",
        "删除选中节点 / 连线",
        Some("⌫"),
      ),
      mk(
        "cmd:auto-fix",
        "Actions",
        "Auto-Fix Safe Lint Issues",
        "一键自动修复质检告警",
        None,
      ),
      mk(
        "cmd:prune-orphans",
        "Actions",
        "Prune Orphan Overrides",
        "清理孤立视觉覆写",
        None,
      ),
      mk(
        "cmd:reset-overrides",
        "Actions",
        "Reset All Visual Overrides",
        "重置全部视觉覆写",
        None,
      ),
    ];

    for kind in DiagramKind::ALL {
      let en_lbl = format!("New Diagram: {}", kind.label());
      actions.push(CommandAction {
        id: format!("new:{}", kind.as_str()),
        group: "Templates",
        label: if locale.is_zh() {
          format!("新建图表：{}", i18n::diagram_kind_label(locale, kind))
        } else {
          en_lbl.clone()
        },
        keywords: if locale.is_zh() {
          en_lbl
        } else {
          String::new()
        },
        shortcut: None,
      });
    }

    for sample in BuiltInSample::ALL {
      let en_lbl = format!("Open Sample: {}", sample.label());
      actions.push(CommandAction {
        id: format!("sample:{}", sample.id()),
        group: "Samples",
        label: if locale.is_zh() {
          format!("打开示例：{}", i18n::sample_label(locale, sample))
        } else {
          en_lbl.clone()
        },
        keywords: if locale.is_zh() {
          en_lbl
        } else {
          String::new()
        },
        shortcut: None,
      });
    }

    collect_outline_actions(&self.outline, locale, &mut actions);
    actions
  }
}

/// Filters and ranks Command Palette actions using `dioxus-shadcn` 0.10
/// [`command_fuzzy_score`](dioxus_shadcn::command_fuzzy_score) (RFC 0085),
/// preserving curated ordering on empty queries and ties.
#[must_use]
pub fn rank_command_actions(
  actions: Vec<CommandAction>,
  query: &str,
  limit: usize,
) -> Vec<CommandAction> {
  if query.trim().is_empty() {
    return actions.into_iter().take(limit).collect();
  }
  let mut scored: Vec<(u32, usize, CommandAction)> = actions
    .into_iter()
    .enumerate()
    .filter_map(|(idx, action)| {
      let primary = dioxus_shadcn::command_fuzzy_score(&action.label, query);
      let alias = if action.keywords.is_empty() {
        None
      } else {
        dioxus_shadcn::command_fuzzy_score(&action.keywords, query)
      };
      primary
        .into_iter()
        .chain(alias)
        .max()
        .map(|score| (score, idx, action))
    })
    .collect();
  scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
  scored
    .into_iter()
    .take(limit)
    .map(|(_, _, action)| action)
    .collect()
}

fn collect_outline_actions(
  entries: &[OutlineEntry],
  locale: UiLocale,
  out: &mut Vec<CommandAction>,
) {
  for entry in entries {
    if !entry.id.starts_with("__") {
      let en_lbl = format!("Focus {} ({})", entry.label, entry.id);
      out.push(CommandAction {
        id: format!("focus:{}", entry.id),
        group: "Entities",
        label: if locale.is_zh() {
          format!("定位 {} ({})", entry.label, entry.id)
        } else {
          en_lbl.clone()
        },
        keywords: if locale.is_zh() {
          en_lbl
        } else {
          String::new()
        },
        shortcut: None,
      });
    }
    collect_outline_actions(&entry.children, locale, out);
  }
}
