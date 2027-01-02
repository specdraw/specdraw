//! Zero-dependency shell completion generators (`bash`, `zsh`, `fish`, `powershell`)
//! for `specdraw completions <SHELL>`.

use std::process::ExitCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShellKind {
  Bash,
  Zsh,
  Fish,
  PowerShell,
}

impl ShellKind {
  pub(crate) fn parse(raw: &str) -> Result<Self, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
      "bash" => Ok(Self::Bash),
      "zsh" => Ok(Self::Zsh),
      "fish" => Ok(Self::Fish),
      "powershell" | "pwsh" => Ok(Self::PowerShell),
      other => Err(format!(
        "unsupported shell '{other}'; expected bash, zsh, fish, or powershell"
      )),
    }
  }
}

pub(crate) fn cmd_completions(args: &[String]) -> Result<ExitCode, String> {
  if let Some(first) = args.first().map(String::as_str)
    && matches!(first, "-h" | "--help")
  {
    println!("Usage: specdraw completions <bash|zsh|fish|powershell>");
    return Ok(ExitCode::SUCCESS);
  }
  if args.len() != 1 {
    return Err("usage: specdraw completions <bash|zsh|fish|powershell>".into());
  }
  let shell = ShellKind::parse(&args[0])?;
  print!("{}", render_completion_script(shell));
  Ok(ExitCode::SUCCESS)
}

#[must_use]
pub(crate) fn render_completion_script(shell: ShellKind) -> &'static str {
  match shell {
    ShellKind::Bash => BASH_COMPLETION,
    ShellKind::Zsh => ZSH_COMPLETION,
    ShellKind::Fish => FISH_COMPLETION,
    ShellKind::PowerShell => POWERSHELL_COMPLETION,
  }
}

const BASH_COMPLETION: &str = r#"# bash completion for specdraw
_specdraw_completions() {
  local cur prev cmd
  COMPREPLY=()
  cur="${COMP_WORDS[COMP_CWORD]}"
  prev="${COMP_WORDS[COMP_CWORD-1]}"

  local subcommands="init import convert fmt migrate validate check-rules diff render md watch schema completions mcp help"
  local kinds="arch c4 gantt mindmap sequence flowchart class er state"
  local formats="yaml json"
  local render_formats="svg png pdf pptx svg,png svg,png,pdf svg,png,pdf,pptx"
  local themes="doc light dark both blueprint academic sketch all"
  local theme_presets="editorial-light editorial-dark light dark blueprint academic sketch"
  local shells="bash zsh fish powershell"

  if [[ ${COMP_CWORD} -eq 1 ]]; then
    COMPREPLY=( $(compgen -W "${subcommands} --help --version" -- "${cur}") )
    return 0
  fi

  cmd="${COMP_WORDS[1]}"
  case "${prev}" in
    --kind|-k)
      COMPREPLY=( $(compgen -W "${kinds}" -- "${cur}") )
      return 0
      ;;
    --format)
      COMPREPLY=( $(compgen -W "${formats}" -- "${cur}") )
      return 0
      ;;
    --formats)
      COMPREPLY=( $(compgen -W "${render_formats}" -- "${cur}") )
      return 0
      ;;
    --themes)
      COMPREPLY=( $(compgen -W "${themes}" -- "${cur}") )
      return 0
      ;;
    --theme)
      COMPREPLY=( $(compgen -W "${theme_presets}" -- "${cur}") )
      return 0
      ;;
    --from)
      COMPREPLY=( $(compgen -W "auto mermaid sql cargo openapi compose prisma k8s proto graphql terraform gha" -- "${cur}") )
      return 0
      ;;
    --to)
      if [[ "${cmd}" == "import" ]]; then
        COMPREPLY=( $(compgen -W "auto arch c4 sequence er class" -- "${cur}") )
      else
        COMPREPLY=( $(compgen -W "arch" -- "${cur}") )
      fi
      return 0
      ;;
    --embed)
      COMPREPLY=( $(compgen -W "picture dioxuspress markdown" -- "${cur}") )
      return 0
      ;;
    --progressive-mode)
      COMPREPLY=( $(compgen -W "auto spotlight cumulative" -- "${cur}") )
      return 0
      ;;
    --out|-o|--out-dir|--render-svg|--render-svg-dir|--repo|--font-dir|--icon-dir|--config|--stages|--rules)
      COMPREPLY=( $(compgen -f -- "${cur}") )
      return 0
      ;;
  esac

  case "${cmd}" in
    init)
      COMPREPLY=( $(compgen -W "--kind --format --slug --out --help" -- "${cur}") )
      ;;
    import)
      if [[ "${cur}" == -* ]]; then
        COMPREPLY=( $(compgen -W "--from --to --format --out --title --slug --theme --font-dir --icon-dir --enhance --as-arch --json --strict --help" -- "${cur}") )
      else
        COMPREPLY=( $(compgen -f -- "${cur}") )
      fi
      ;;
    convert)
      if [[ "${cur}" == -* ]]; then
        COMPREPLY=( $(compgen -W "--to --format --out --json --strict --help" -- "${cur}") )
      else
        COMPREPLY=( $(compgen -f -- "${cur}") )
      fi
      ;;
    fmt)
      if [[ "${cur}" == -* ]]; then
        COMPREPLY=( $(compgen -W "--format --prune-overrides --in-place --out --json --help" -- "${cur}") )
      else
        COMPREPLY=( $(compgen -f -- "${cur}") )
      fi
      ;;
    migrate)
      if [[ "${cur}" == -* ]]; then
        COMPREPLY=( $(compgen -W "--in-place --check --out --json --help" -- "${cur}") )
      else
        COMPREPLY=( $(compgen -f -- "${cur}") )
      fi
      ;;
    validate)
      if [[ "${cur}" == -* ]]; then
        COMPREPLY=( $(compgen -W "--font-dir --icon-dir --json --strict --fix --in-place --dry-run --help" -- "${cur}") )
      else
        COMPREPLY=( $(compgen -f -- "${cur}") )
      fi
      ;;
    check-rules)
      if [[ "${cur}" == -* ]]; then
        COMPREPLY=( $(compgen -W "--rules --config --from --to --format --json --markdown --strict --help" -- "${cur}") )
      else
        COMPREPLY=( $(compgen -f -- "${cur}") )
      fi
      ;;
    render)
      if [[ "${cur}" == -* ]]; then
        COMPREPLY=( $(compgen -W "--out-dir --stem --formats --themes --scale --progressive --progressive-mode --stages --no-overview --font-dir --icon-dir --config --no-config --stdout --json --help" -- "${cur}") )
      else
        COMPREPLY=( $(compgen -f -- "${cur}") )
      fi
      ;;
    md)
      if [[ "${cur}" == -* ]]; then
        COMPREPLY=( $(compgen -W "--out-dir --font-dir --icon-dir --themes --embed --write --check --strict --no-strict --json --help" -- "${cur}") )
      else
        COMPREPLY=( $(compgen -f -- "${cur}") )
      fi
      ;;
    watch)
      if [[ "${cur}" == -* ]]; then
        COMPREPLY=( $(compgen -W "--out-dir --font-dir --icon-dir --stem --formats --themes --scale --debounce-ms --strict --json --help" -- "${cur}") )
      else
        COMPREPLY=( $(compgen -f -- "${cur}") )
      fi
      ;;
    schema)
      COMPREPLY=( $(compgen -W "--kind --out --help" -- "${cur}") )
      ;;
    diff)
      if [[ "${cur}" == -* ]]; then
        COMPREPLY=( $(compgen -W "--git --repo --from --to --render-svg --render-svg-dir --theme --font-dir --icon-dir --config --no-config --rules --check-rules --fail-on-rule-violations --strict-rules --format --markdown --json --fail-on-breaking --fail-on-changes --help" -- "${cur}") )
      else
        COMPREPLY=( $(compgen -f -- "${cur}") )
      fi
      ;;
    completions)
      COMPREPLY=( $(compgen -W "${shells} --help" -- "${cur}") )
      ;;
    mcp)
      COMPREPLY=( $(compgen -W "--font-dir --icon-dir --help" -- "${cur}") )
      ;;
  esac
}
complete -F _specdraw_completions specdraw
"#;

const ZSH_COMPLETION: &str = r#"#compdef specdraw

_specdraw() {
  local -a subcommands kinds themes theme_presets render_formats shells
  subcommands=(
    'init:Generate a valid starter template'
    'import:Convert Mermaid, SQL, Prisma, Compose, Cargo, or OpenAPI into canonical IR + lint'
    'convert:Upgrade canonical IR diagrams (e.g. flowchart -> arch)'
    'fmt:Canonicalize YAML/JSON formatting and prune orphan overrides'
    'migrate:Idempotently upgrade legacy IR v0.1 documents to IR v1.0'
    'validate:Run IR + layout + A* routing + 8-gate geometric lint'
    'check-rules:Evaluate declarative specdraw.toml architecture topology rules'
    'diff:Compute semantic architecture diff and highlighted SVG'
    'render:Render SVG / PNG / PDF / PPTX artifacts'
    'md:Render and CI-check specdraw fenced blocks in Markdown'
    'watch:Watch diagram files and re-render on save'
    'schema:Export canonical IR v1.0 JSON Schema'
    'completions:Generate shell completion script'
    'mcp:Start stdio JSON-RPC 2.0 MCP server for AI agents'
  )
  kinds=(arch c4 gantt mindmap sequence flowchart class er state)
  themes=(doc light dark both blueprint academic sketch all)
  theme_presets=(editorial-light editorial-dark light dark blueprint academic sketch)
  render_formats=(svg png pdf pptx svg,png svg,png,pdf svg,png,pdf,pptx)
  shells=(bash zsh fish powershell)

  if (( CURRENT == 2 )); then
    _describe 'subcommand' subcommands
    return
  fi

  case "$words[2]" in
    init)
      _arguments \
        '(-k --kind)'{-k,--kind}'[Diagram kind]:kind:('${(j: :)kinds}')' \
        '(-f --format)'{-f,--format}'[Output format]:format:(yaml json)' \
        '--slug[Output slug]:slug:' \
        '(-o --out)'{-o,--out}'[Output file]:file:_files' \
        '(-h --help)'{-h,--help}'[Print help]'
      ;;
    import)
      _arguments \
        '--from[Source syntax]:format:(auto mermaid sql cargo openapi compose prisma k8s proto graphql terraform gha)' \
        '--to[Target diagram kind]:target:(auto arch c4 sequence er class)' \
        '(-f --format)'{-f,--format}'[Output format]:format:(yaml json)' \
        '(-o --out)'{-o,--out}'[Output file]:file:_files' \
        '--title[Document title]:title:' \
        '--slug[Document slug]:slug:' \
        '(-t --theme)'{-t,--theme}'[Theme preset]:theme:('${(j: :)theme_presets}')' \
        '--font-dir[Custom .ttf/.otf/.ttc font directory]:dir:_directories' \
        '--icon-dir[Custom local .svg icon directory]:dir:_directories' \
        '--enhance[Auto-enhance semantic tones and main path]' \
        '--as-arch[Upgrade flowchart into layered arch]' \
        '--json[Emit JSON report]' \
        '--strict[Fail on warnings]' \
        '(-h --help)'{-h,--help}'[Print help]' \
        '*:input file:_files'
      ;;
    convert)
      _arguments \
        '--to[Target diagram kind]:target:(arch)' \
        '(-f --format)'{-f,--format}'[Output format]:format:(yaml json)' \
        '(-o --out)'{-o,--out}'[Output file]:file:_files' \
        '--json[Emit JSON report]' \
        '--strict[Fail on warnings]' \
        '(-h --help)'{-h,--help}'[Print help]' \
        '*:input file:_files'
      ;;
    fmt)
      _arguments \
        '(-f --format)'{-f,--format}'[Output format]:format:(yaml json)' \
        '--prune-overrides[Remove orphan overrides]' \
        '(-i --in-place)'{-i,--in-place}'[Rewrite files in place]' \
        '(-o --out)'{-o,--out}'[Output file]:file:_files' \
        '--json[Emit JSON summary]' \
        '(-h --help)'{-h,--help}'[Print help]' \
        '*:input file:_files'
      ;;
    migrate)
      _arguments \
        '(-i --in-place)'{-i,--in-place}'[Rewrite upgraded files in place]' \
        '--check[CI mode: fail if any file still uses a legacy IR version]' \
        '(-o --out)'{-o,--out}'[Output file]:file:_files' \
        '--json[Emit JSON summary]' \
        '(-h --help)'{-h,--help}'[Print help]' \
        '*:input file:_files'
      ;;
    validate)
      _arguments \
        '--font-dir[Custom .ttf/.otf/.ttc font directory]:dir:_directories' \
        '--icon-dir[Custom local .svg icon directory]:dir:_directories' \
        '--json[Emit JSON report]' \
        '--strict[Fail on warnings]' \
        '--fix[Apply safe deterministic auto-fixes]' \
        '(-i --in-place)'{-i,--in-place}'[Write auto-fixed IR back in place]' \
        '--dry-run[Preview auto-fixes without writing to disk]' \
        '(-h --help)'{-h,--help}'[Print help]' \
        '*:input file:_files'
      ;;
    check-rules)
      _arguments \
        '--rules[Explicit rules TOML / specdraw.toml file]:file:_files' \
        '--config[Explicit specdraw.toml config file]:file:_files' \
        '--from[External source syntax]:format:(auto mermaid sql cargo openapi compose prisma k8s proto graphql terraform gha)' \
        '--to[Target diagram kind]:target:(auto arch c4 sequence er class)' \
        '(-f --format)'{-f,--format}'[Output format]:format:(text markdown json)' \
        '--markdown[Emit GitHub-flavored Markdown report]' \
        '--json[Emit JSON report]' \
        '--strict[Fail on warning-severity rule violations]' \
        '(-h --help)'{-h,--help}'[Print help]' \
        '*:input file:_files'
      ;;
    diff)
      _arguments \
        '--git[Compare Git revision range (e.g. main..HEAD)]:range:' \
        '--repo[Git repository directory]:dir:_directories' \
        '--from[External source syntax]:format:(auto mermaid sql cargo openapi compose prisma k8s proto graphql terraform gha)' \
        '--to[Target diagram kind]:target:(auto arch c4 sequence er class)' \
        '--render-svg[Write highlighted diff SVG]:file:_files' \
        '--render-svg-dir[Directory for multi-file diff SVGs]:dir:_directories' \
        '(-t --theme)'{-t,--theme}'[Theme preset]:theme:('${(j: :)theme_presets}')' \
        '--font-dir[Custom .ttf/.otf/.ttc font directory]:dir:_directories' \
        '--icon-dir[Custom local .svg icon directory]:dir:_directories' \
        '--config[Explicit specdraw.toml config file]:file:_files' \
        '--no-config[Disable automatic specdraw.toml discovery]' \
        '--rules[Explicit rules TOML file for --check-rules]:file:_files' \
        '--check-rules[Evaluate specdraw.toml architecture rules on changed files]' \
        '--fail-on-rule-violations[Exit non-zero on architecture rule violations]' \
        '--strict-rules[Treat warning-severity rule violations as failures]' \
        '(-f --format)'{-f,--format}'[Output format]:format:(text markdown json)' \
        '--markdown[Emit GitHub-flavored Markdown report]' \
        '--json[Emit JSON diff report]' \
        '--fail-on-breaking[Exit non-zero on breaking changes]' \
        '--fail-on-changes[Exit non-zero on any semantic change]' \
        '(-h --help)'{-h,--help}'[Print help]' \
        '*:file:_files'
      ;;
    render)
      _arguments \
        '(-o --out-dir)'{-o,--out-dir}'[Output directory]:dir:_directories' \
        '--stem[Output file stem]:stem:' \
        '(-f --formats)'{-f,--formats}'[Output formats]:formats:('${(j: :)render_formats}')' \
        '(-t --themes)'{-t,--themes}'[Theme variants]:themes:('${(j: :)themes}')' \
        '--scale[PNG raster scale 0.25..=8.0]:scale:(1 1.5 2 3)' \
        '--progressive[Emit multi-slide progressive PPTX and stepped pure SVGs]' \
        '--progressive-mode[Progressive highlight strategy]:mode:(auto spotlight cumulative)' \
        '--stages[Explicit progressive stages YAML/JSON file]:file:_files' \
        '--no-overview[Omit Slide 1 full overview in progressive mode]' \
        '--font-dir[Custom .ttf/.otf/.ttc font directory]:dir:_directories' \
        '--icon-dir[Custom local .svg icon directory]:dir:_directories' \
        '--config[Explicit specdraw.toml config file]:file:_files' \
        '--no-config[Disable automatic specdraw.toml discovery]' \
        '--stdout[Write single SVG to stdout]' \
        '--json[Emit JSON manifest]' \
        '(-h --help)'{-h,--help}'[Print help]' \
        '*:input file:_files'
      ;;
    md)
      _arguments \
        '(-o --out-dir)'{-o,--out-dir}'[SVG output directory]:dir:_directories' \
        '--font-dir[Custom .ttf/.otf/.ttc font directory]:dir:_directories' \
        '--icon-dir[Custom local .svg icon directory]:dir:_directories' \
        '(-t --themes)'{-t,--themes}'[Theme variants]:themes:('${(j: :)themes}')' \
        '--embed[Managed embed format]:embed:(picture dioxuspress markdown)' \
        '(-w --write)'{-w,--write}'[Insert or refresh managed embed blocks in Markdown]' \
        '--check[CI mode: fail on lint errors or stale SVGs/embeds]' \
        '--strict[Fail on warnings]' \
        '--no-strict[Allow warnings during --check]' \
        '--json[Emit JSON manifest]' \
        '(-h --help)'{-h,--help}'[Print help]' \
        '*:markdown file or directory:_files'
      ;;
    watch)
      _arguments \
        '(-o --out-dir)'{-o,--out-dir}'[Output directory]:dir:_directories' \
        '--font-dir[Custom .ttf/.otf/.ttc font directory]:dir:_directories' \
        '--icon-dir[Custom local .svg icon directory]:dir:_directories' \
        '--stem[Output file stem]:stem:' \
        '(-f --formats)'{-f,--formats}'[Output formats]:formats:('${(j: :)render_formats}')' \
        '(-t --themes)'{-t,--themes}'[Theme variants]:themes:('${(j: :)themes}')' \
        '--scale[PNG raster scale 0.25..=8.0]:scale:(1 1.5 2 3)' \
        '--debounce-ms[Debounce delay in ms]:ms:(60 120 250 500)' \
        '--strict[Treat warnings as errors]' \
        '--json[Emit NDJSON render events]' \
        '(-h --help)'{-h,--help}'[Print help]' \
        '*:input file:_files'
      ;;
    schema)
      _arguments \
        '(-k --kind)'{-k,--kind}'[Diagram kind]:kind:('${(j: :)kinds}')' \
        '(-o --out)'{-o,--out}'[Output file]:file:_files' \
        '(-h --help)'{-h,--help}'[Print help]'
      ;;
    completions)
      _arguments '1:shell:('${(j: :)shells}')'
      ;;
    mcp)
      _arguments \
        '--font-dir[Custom .ttf/.otf/.ttc font directory]:dir:_directories' \
        '--icon-dir[Custom local .svg icon directory]:dir:_directories' \
        '(-h --help)'{-h,--help}'[Print help]'
      ;;
  esac
}

_specdraw "$@"
"#;

const FISH_COMPLETION: &str = r#"# fish completion for specdraw
set -l specdraw_cmds init import convert fmt migrate validate check-rules diff render md watch schema completions mcp
set -l specdraw_kinds arch c4 gantt mindmap sequence flowchart class er state
set -l specdraw_themes doc light dark both blueprint academic sketch all
set -l specdraw_theme_presets editorial-light editorial-dark light dark blueprint academic sketch

complete -c specdraw -n "not __fish_seen_subcommand_from $specdraw_cmds" -a init -d "Generate a valid starter template"
complete -c specdraw -n "not __fish_seen_subcommand_from $specdraw_cmds" -a import -d "Convert Mermaid, SQL, Cargo, or OpenAPI into canonical IR"
complete -c specdraw -n "not __fish_seen_subcommand_from $specdraw_cmds" -a convert -d "Upgrade canonical IR diagrams"
complete -c specdraw -n "not __fish_seen_subcommand_from $specdraw_cmds" -a fmt -d "Canonicalize YAML/JSON formatting"
complete -c specdraw -n "not __fish_seen_subcommand_from $specdraw_cmds" -a migrate -d "Upgrade legacy IR v0.1 documents to IR v1.0"
complete -c specdraw -n "not __fish_seen_subcommand_from $specdraw_cmds" -a validate -d "Run IR + layout + 8-gate geometric lint"
complete -c specdraw -n "not __fish_seen_subcommand_from $specdraw_cmds" -a check-rules -d "Evaluate declarative specdraw.toml topology rules"
complete -c specdraw -n "not __fish_seen_subcommand_from $specdraw_cmds" -a diff -d "Compute semantic architecture diff and highlighted SVG"
complete -c specdraw -n "not __fish_seen_subcommand_from $specdraw_cmds" -a render -d "Render SVG / PNG / PDF / PPTX artifacts"
complete -c specdraw -n "not __fish_seen_subcommand_from $specdraw_cmds" -a md -d "Render and CI-check specdraw fenced blocks in Markdown"
complete -c specdraw -n "not __fish_seen_subcommand_from $specdraw_cmds" -a watch -d "Watch diagram files and re-render on save"
complete -c specdraw -n "not __fish_seen_subcommand_from $specdraw_cmds" -a schema -d "Export IR v1.0 JSON Schema"
complete -c specdraw -n "not __fish_seen_subcommand_from $specdraw_cmds" -a completions -d "Generate shell completions"
complete -c specdraw -n "not __fish_seen_subcommand_from $specdraw_cmds" -a mcp -d "Start stdio MCP server"

complete -c specdraw -n "__fish_seen_subcommand_from init schema" -s k -l kind -x -a "$specdraw_kinds"
complete -c specdraw -n "__fish_seen_subcommand_from init import convert fmt" -s f -l format -x -a "yaml json"
complete -c specdraw -n "__fish_seen_subcommand_from init import convert fmt migrate schema" -s o -l out -r
complete -c specdraw -n "__fish_seen_subcommand_from import diff check-rules" -l from -x -a "auto mermaid sql cargo openapi compose prisma k8s proto graphql terraform gha"
complete -c specdraw -n "__fish_seen_subcommand_from import diff check-rules" -l to -x -a "auto arch c4 sequence er class"
complete -c specdraw -n "__fish_seen_subcommand_from check-rules diff" -l rules -r -d "Explicit rules TOML / specdraw.toml file"
complete -c specdraw -n "__fish_seen_subcommand_from diff" -l check-rules -d "Evaluate specdraw.toml architecture rules on changed files"
complete -c specdraw -n "__fish_seen_subcommand_from diff" -l fail-on-rule-violations -d "Exit non-zero on architecture rule violations"
complete -c specdraw -n "__fish_seen_subcommand_from diff" -l strict-rules -d "Treat warning-severity rule violations as failures"
complete -c specdraw -n "__fish_seen_subcommand_from check-rules" -l strict -d "Fail on warning-severity rule violations"
complete -c specdraw -n "__fish_seen_subcommand_from check-rules" -l markdown -d "Emit GitHub-flavored Markdown report"
complete -c specdraw -n "__fish_seen_subcommand_from check-rules" -l json -d "Emit JSON report"
complete -c specdraw -n "__fish_seen_subcommand_from import diff" -s t -l theme -x -a "$specdraw_theme_presets"
complete -c specdraw -n "__fish_seen_subcommand_from diff" -l git -x -d "Compare Git revision range (e.g. main..HEAD)"
complete -c specdraw -n "__fish_seen_subcommand_from diff" -l repo -r -d "Git repository directory"
complete -c specdraw -n "__fish_seen_subcommand_from diff" -l render-svg -r -d "Write highlighted diff SVG"
complete -c specdraw -n "__fish_seen_subcommand_from diff" -l render-svg-dir -r -d "Write multi-file diff SVGs into directory"
complete -c specdraw -n "__fish_seen_subcommand_from diff" -l markdown -d "Emit GitHub-flavored Markdown report"
complete -c specdraw -n "__fish_seen_subcommand_from diff" -l fail-on-breaking -d "Exit non-zero on breaking changes"
complete -c specdraw -n "__fish_seen_subcommand_from diff" -l fail-on-changes -d "Exit non-zero on any semantic change"
complete -c specdraw -n "__fish_seen_subcommand_from import" -l enhance -d "Auto-enhance semantic tones"
complete -c specdraw -n "__fish_seen_subcommand_from import" -l as-arch -d "Upgrade flowchart into layered arch"
complete -c specdraw -n "__fish_seen_subcommand_from convert" -l to -x -a "arch"
complete -c specdraw -n "__fish_seen_subcommand_from fmt" -l prune-overrides -d "Remove orphan overrides"
complete -c specdraw -n "__fish_seen_subcommand_from fmt migrate validate" -s i -l in-place -d "Modify files in place"
complete -c specdraw -n "__fish_seen_subcommand_from migrate" -l check -d "Fail if any file still uses legacy IR"
complete -c specdraw -n "__fish_seen_subcommand_from validate" -l fix -d "Apply safe deterministic auto-fixes"
complete -c specdraw -n "__fish_seen_subcommand_from validate" -l dry-run -d "Preview auto-fixes without writing"
complete -c specdraw -n "__fish_seen_subcommand_from import convert validate md watch" -l strict -d "Fail on warnings"
complete -c specdraw -n "__fish_seen_subcommand_from render md watch" -s o -l out-dir -r
complete -c specdraw -n "__fish_seen_subcommand_from import validate diff render md watch mcp" -l font-dir -r -d "Custom .ttf/.otf/.ttc font directory"
complete -c specdraw -n "__fish_seen_subcommand_from import validate diff render md watch mcp" -l icon-dir -r -d "Custom local .svg icon directory"
complete -c specdraw -n "__fish_seen_subcommand_from import validate diff render md watch mcp" -l config -r -d "Explicit specdraw.toml config file"
complete -c specdraw -n "__fish_seen_subcommand_from import validate diff render md watch mcp" -l no-config -d "Disable automatic specdraw.toml discovery"
complete -c specdraw -n "__fish_seen_subcommand_from render watch" -s f -l formats -x -a "svg png pdf pptx svg,png svg,png,pdf svg,png,pdf,pptx"
complete -c specdraw -n "__fish_seen_subcommand_from render md watch" -s t -l themes -x -a "$specdraw_themes"
complete -c specdraw -n "__fish_seen_subcommand_from md" -l embed -x -a "picture dioxuspress markdown"
complete -c specdraw -n "__fish_seen_subcommand_from md" -s w -l write -d "Write or refresh managed embed blocks"
complete -c specdraw -n "__fish_seen_subcommand_from md" -l check -d "Fail on lint errors or stale SVGs"
complete -c specdraw -n "__fish_seen_subcommand_from render watch" -l scale -x -a "1 1.5 2 3"
complete -c specdraw -n "__fish_seen_subcommand_from render" -l stdout -d "Write SVG to stdout"
complete -c specdraw -n "__fish_seen_subcommand_from render" -l progressive -d "Emit multi-slide progressive PPTX and stepped pure SVGs"
complete -c specdraw -n "__fish_seen_subcommand_from render" -l progressive-mode -x -a "auto spotlight cumulative" -d "Progressive highlight strategy"
complete -c specdraw -n "__fish_seen_subcommand_from render" -l stages -r -d "Explicit progressive stages YAML/JSON file"
complete -c specdraw -n "__fish_seen_subcommand_from render" -l no-overview -d "Omit Slide 1 full overview in progressive mode"
complete -c specdraw -n "__fish_seen_subcommand_from watch" -l debounce-ms -x -a "60 120 250 500"
complete -c specdraw -n "__fish_seen_subcommand_from completions" -x -a "bash zsh fish powershell"
"#;

const POWERSHELL_COMPLETION: &str = r#"# PowerShell completion for specdraw
Register-ArgumentCompleter -Native -CommandName specdraw -ScriptBlock {
  param($wordToComplete, $commandAst, $cursorPosition)

  $tokens = $commandAst.CommandElements | ForEach-Object { $_.ToString() }
  $subcommands = @('init', 'import', 'convert', 'fmt', 'migrate', 'validate', 'check-rules', 'diff', 'render', 'md', 'watch', 'schema', 'completions', 'mcp')
  $kinds = @('arch', 'c4', 'gantt', 'mindmap', 'sequence', 'flowchart', 'class', 'er', 'state')
  $themes = @('doc', 'light', 'dark', 'both', 'blueprint', 'academic', 'sketch', 'all')
  $shells = @('bash', 'zsh', 'fish', 'powershell')

  if ($tokens.Count -le 2 -and ($tokens.Count -eq 1 -or $wordToComplete -ne '')) {
    return $subcommands | Where-Object { $_ -like "$wordToComplete*" } | ForEach-Object {
      [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', $_)
    }
  }

  $prev = if ($tokens.Count -ge 2) { $tokens[-2] } else { '' }
  $candidates = switch ($prev) {
    { $_ -in @('--kind', '-k') } { $kinds; break }
    { $_ -in @('--themes', '-t') } { $themes; break }
    '--format' { @('yaml', 'json'); break }
    '--formats' { @('svg', 'png', 'pdf', 'pptx', 'svg,png', 'svg,png,pdf', 'svg,png,pdf,pptx'); break }
    '--from' { @('auto', 'mermaid', 'sql', 'cargo', 'openapi', 'compose', 'prisma', 'k8s', 'proto', 'graphql', 'terraform', 'gha'); break }
    '--to' { if ($tokens[1] -eq 'import') { @('auto', 'arch', 'c4', 'sequence', 'er', 'class') } else { @('arch') }; break }
    '--embed' { @('picture', 'dioxuspress', 'markdown'); break }
    '--progressive-mode' { @('auto', 'spotlight', 'cumulative'); break }
    default {
      switch ($tokens[1]) {
        'init' { @('--kind', '--format', '--slug', '--out', '--help') }
        'import' { @('--from', '--to', '--format', '--out', '--title', '--slug', '--theme', '--font-dir', '--icon-dir', '--enhance', '--as-arch', '--json', '--strict', '--help') }
        'convert' { @('--to', '--format', '--out', '--json', '--strict', '--help') }
        'fmt' { @('--format', '--prune-overrides', '--in-place', '--out', '--json', '--help') }
        'migrate' { @('--in-place', '--check', '--out', '--json', '--help') }
        'validate' { @('--font-dir', '--icon-dir', '--json', '--strict', '--fix', '--in-place', '--dry-run', '--help') }
        'check-rules' { @('--rules', '--config', '--from', '--to', '--format', '--json', '--markdown', '--strict', '--help') }
        'diff' { @('--git', '--repo', '--from', '--to', '--render-svg', '--render-svg-dir', '--theme', '--font-dir', '--icon-dir', '--config', '--no-config', '--rules', '--check-rules', '--fail-on-rule-violations', '--strict-rules', '--format', '--markdown', '--json', '--fail-on-breaking', '--fail-on-changes', '--help') }
        'render' { @('--out-dir', '--stem', '--formats', '--themes', '--scale', '--progressive', '--progressive-mode', '--stages', '--no-overview', '--font-dir', '--icon-dir', '--config', '--no-config', '--stdout', '--json', '--help') }
        'md' { @('--out-dir', '--font-dir', '--icon-dir', '--themes', '--embed', '--write', '--check', '--strict', '--no-strict', '--json', '--help') }
        'watch' { @('--out-dir', '--font-dir', '--icon-dir', '--stem', '--formats', '--themes', '--scale', '--debounce-ms', '--strict', '--json', '--help') }
        'schema' { @('--kind', '--out', '--help') }
        'completions' { $shells }
        'mcp' { @('--font-dir', '--icon-dir', '--help') }
        default { @('--help', '--version') }
      }
    }
  }

  $candidates | Where-Object { $_ -like "$wordToComplete*" } | ForEach-Object {
    [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', $_)
  }
}
"#;

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn completion_scripts_cover_all_subcommands_and_nine_diagram_kinds() {
    for shell in [
      ShellKind::Bash,
      ShellKind::Zsh,
      ShellKind::Fish,
      ShellKind::PowerShell,
    ] {
      let script = render_completion_script(shell);
      for cmd in [
        "init",
        "import",
        "convert",
        "fmt",
        "migrate",
        "validate",
        "check-rules",
        "diff",
        "render",
        "md",
        "watch",
        "schema",
        "completions",
        "mcp",
      ] {
        assert!(
          script.contains(cmd),
          "{shell:?} completion missing subcommand '{cmd}'"
        );
      }
      for kind in [
        "arch",
        "c4",
        "gantt",
        "mindmap",
        "sequence",
        "flowchart",
        "class",
        "er",
        "state",
      ] {
        assert!(
          script.contains(kind),
          "{shell:?} completion missing diagram kind '{kind}'"
        );
      }
      for flag in ["progressive", "progressive-mode", "stages", "no-overview"] {
        assert!(
          script.contains(flag),
          "{shell:?} completion missing progressive flag '{flag}'"
        );
      }
    }
    assert!(ShellKind::parse("tcsh").is_err());
    assert_eq!(ShellKind::parse("pwsh"), Ok(ShellKind::PowerShell));
  }
}
