use anyhow::{Context, Result};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

struct HookSpec {
    hook: &'static str,
    marker_start: &'static str,
    marker_end: &'static str,
}

const POWERSHELL_MARKER_START: &str = "# >>> sivtr shell integration >>>";
const POWERSHELL_MARKER_END: &str = "# <<< sivtr shell integration <<<";
const POWERSHELL_HOOK: &str = r#"# >>> sivtr shell integration >>>
if (-not $env:SIVTR_TERMINAL_ID) { $env:SIVTR_TERMINAL_ID = "$PID" }
if (-not $Global:_sivtr_prompt_wrapped) {
    $Global:_sivtr_orig_prompt = $function:prompt
    function Global:prompt {
        $rendered = if ($Global:_sivtr_orig_prompt) {
            & $Global:_sivtr_orig_prompt
        } else {
            "PS $($executionContext.SessionState.Path.CurrentLocation)> "
        }
        if ($env:SIVTR_PTY_PROXY) {
            # Only close a block this hook actually opened: the first prompt has
            # no start marker yet, so a stale history entry must not emit a D.
            if ($Global:_sivtr_block_open) {
                $last = Get-History -Count 1 -ErrorAction SilentlyContinue
                if ($last) {
                    $code = if ($null -ne $LASTEXITCODE) { $LASTEXITCODE } else { 0 }
                    sivtr pty-proxy report --command-id "$($last.Id)" --command "$($last.CommandLine)" --prompt "$rendered" --cwd "$($PWD.Path)" --exit $code --echoed-input
                    $Global:_sivtr_block_open = $false
                }
            }
            if (-not $Global:_sivtr_block_open) {
                # PowerShell has no pre-exec hook, so the block can only open here;
                # `--echoed-input` tells the proxy the echoed input comes first.
                [Console]::Write([char]27 + "]133;C" + [char]27 + "\")
                $Global:_sivtr_block_open = $true
            }
        }
        $rendered
    }
    $Global:_sivtr_prompt_wrapped = $true
}
# Profiles also run before scripts and commands. Do not replace that invocation
# with a fresh REPL; recognize PowerShell's case-insensitive option prefixes.
$sivtrNonInteractive = [Environment]::GetCommandLineArgs() | Where-Object {
    $option = $_ -replace '^[-/]', ''
    $_ -match '^[-/](c|f|e|noni)' -and (
        'Command' -like "$option*" -or 'CommandWithArgs' -like "$option*" -or
        'File' -like "$option*" -or 'EncodedCommand' -like "$option*" -or
        'NonInteractive' -like "$option*" -or $option -in 'ec', 'cwa'
    )
}
if (-not $sivtrNonInteractive -and -not $env:SIVTR_PTY_PROXIED -and -not $env:SIVTR_NO_PTY_PROXY -and (Get-Command sivtr -ErrorAction SilentlyContinue)) {
    $sivtrExe = if ($PSVersionTable.PSEdition -eq 'Core') { 'pwsh' } else { 'powershell' }
    sivtr pty-proxy run $sivtrExe
    exit $LASTEXITCODE
}
# <<< sivtr shell integration <<<
"#;

const BASH_MARKER_START: &str = "# >>> sivtr shell integration >>>";
const BASH_MARKER_END: &str = "# <<< sivtr shell integration <<<";
const BASH_HOOK: &str = r#"# >>> sivtr shell integration >>>
export SIVTR_TERMINAL_ID="${SIVTR_TERMINAL_ID:-$$}"
__sivtr_precmd() {
  local exit_status=$?
  # Disarm first: on an empty line PROMPT_COMMAND runs again before bash has
  # displayed a prompt, and the DEBUG trap would otherwise see our own helpers.
  __sivtr_armed=0
  # A prompt without a preceding preexec has no open block (first prompt,
  # empty input), so it must not report a D that would close an outer block.
  if [[ -n "${SIVTR_PTY_PROXY:-}" && "${__sivtr_block_open:-0}" == 1 ]]; then
    __sivtr_block_open=0
    local hist_entry command_id="" command=""
    hist_entry="$(HISTTIMEFORMAT= history 1)"
    if [[ $hist_entry =~ ^[[:space:]]*([0-9]+)[[:space:]]+(.*)$ ]]; then
      command_id="${BASH_REMATCH[1]}"
      command="${BASH_REMATCH[2]}"
    fi
    # `${PS1@P}` needs bash 4.4; older bash reports a bad substitution on every
    # prompt, so it falls back to the unexpanded prompt instead.
    local prompt="$PS1"
    if ((BASH_VERSINFO[0] > 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] >= 4))); then
      prompt="${PS1@P}"
    fi
    sivtr pty-proxy report --command-id "$command_id" --command "$command" --prompt "$prompt" --cwd "$PWD" --exit "$exit_status"
  fi
  return $exit_status
}
# Marks where a command's output starts. `PS0` would do this directly but only
# exists from bash 4.4, and macOS still ships 3.2, so the DEBUG trap does it:
# it fires before every simple command, armed once the prompt has finished and
# cleared by the first command it sees, which is the user's own line.
__sivtr_preexec() {
  [[ -n "${COMP_LINE:-}" ]] && return
  case "${BASH_COMMAND:-}" in
    __sivtr_precmd|__sivtr_prompt_ready|__sivtr_exit_cleanup) return 0 ;;
  esac
  # Return success so `set -e` does not exit while running this DEBUG trap.
  [[ "${__sivtr_armed:-0}" == 1 ]] || return 0
  __sivtr_armed=0
  __sivtr_block_open=1
  printf '\033]133;C\033\\'
  # Whatever pre-exec handler was already installed still runs.
  [[ -n "${__sivtr_previous_debug_action:-}" ]] && eval "$__sivtr_previous_debug_action"
  return 0
}
__sivtr_prompt_ready() { __sivtr_armed=1; }
# The DEBUG trap also fires for `exit`, which skips PROMPT_COMMAND. Close that
# block on shell exit so an outer nested shell's D still lands on its own block.
__sivtr_exit_cleanup() {
  local exit_status=$?
  if [[ -n "${SIVTR_PTY_PROXY:-}" && "${__sivtr_block_open:-0}" == 1 ]]; then
    __sivtr_block_open=0
    sivtr pty-proxy report --command "" --prompt "" --cwd "$PWD" --exit "$exit_status" || true
  fi
  local previous_exit="${__sivtr_previous_exit_action:-}"
  __sivtr_previous_exit_action=""
  if [[ -n "$previous_exit" ]]; then
    # `(exit ...)` restores `$?` for the previous handler, but under `set -e`
    # its non-zero status would abort this trap before that handler runs.
    set +e
    (exit "$exit_status")
    eval "$previous_exit"
  fi
}
if [[ "$(declare -p PROMPT_COMMAND 2>/dev/null)" == "declare -a"* ]]; then
  if [[ " ${PROMPT_COMMAND[*]} " != *" __sivtr_precmd "* ]]; then
    PROMPT_COMMAND=(__sivtr_precmd "${PROMPT_COMMAND[@]}")
  fi
elif [[ -n "${PROMPT_COMMAND:-}" ]]; then
  case ";$PROMPT_COMMAND;" in
    *";__sivtr_precmd;"*) ;;
    *) PROMPT_COMMAND="__sivtr_precmd;$PROMPT_COMMAND" ;;
  esac
else
  PROMPT_COMMAND="__sivtr_precmd"
fi
# Arm the trap from the last thing the prompt runs, so the first command it
# sees is the user's own. Only inside the proxy: with no consumer the marker is
# noise, and the `report` call above is what closes the block.
if [[ -n "${SIVTR_PTY_PROXY:-}" ]]; then
  if [[ "$(declare -p PROMPT_COMMAND 2>/dev/null)" == "declare -a"* ]]; then
    PROMPT_COMMAND+=("__sivtr_prompt_ready")
  else
    PROMPT_COMMAND="${PROMPT_COMMAND};__sivtr_prompt_ready"
  fi
  # Keep whatever pre-exec handler is already installed — bash-preexec and the
  # tools built on it install one — so ours runs alongside it, not instead.
  # `trap -p` quotes its action; eval reads it back as the text it was, which is
  # what the chained call needs.
  __sivtr_previous_debug="$(trap -p DEBUG)"
  if [[ -n "$__sivtr_previous_debug" ]]; then
    __sivtr_previous_debug="${__sivtr_previous_debug#trap -- }"
    __sivtr_previous_debug="${__sivtr_previous_debug% DEBUG}"
    eval "__sivtr_previous_debug_action=${__sivtr_previous_debug}"
  fi
  trap '__sivtr_preexec' DEBUG
  __sivtr_previous_exit="$(trap -p EXIT)"
  if [[ -n "$__sivtr_previous_exit" ]]; then
    __sivtr_previous_exit="${__sivtr_previous_exit#trap -- }"
    __sivtr_previous_exit="${__sivtr_previous_exit% EXIT}"
    eval "__sivtr_previous_exit_action=${__sivtr_previous_exit}"
  fi
  trap '__sivtr_exit_cleanup' EXIT
fi
# Hand the terminal to the capture proxy; the profile is sourced again inside
# it and installs the hooks above. Everything below the guard is skipped there.
if [[ -z "${SIVTR_PTY_PROXIED:-}" ]] && [[ $- == *i* ]] && [[ -z "${SIVTR_NO_PTY_PROXY:-}" ]] && command -v sivtr >/dev/null 2>&1; then
  if command -v exec >/dev/null 2>&1; then
    exec sivtr pty-proxy run bash
  else
    sivtr pty-proxy run "${0#-}"
    exit $?
  fi
fi
# <<< sivtr shell integration <<<
"#;

const ZSH_MARKER_START: &str = "# >>> sivtr shell integration >>>";
const ZSH_MARKER_END: &str = "# <<< sivtr shell integration <<<";
const ZSH_HOOK: &str = r#"# >>> sivtr shell integration >>>
export SIVTR_TERMINAL_ID="${SIVTR_TERMINAL_ID:-$$}"
_sivtr_preexec() {
  __sivtr_block_open=1
  printf '\033]133;C\033\\'
}
_sivtr_precmd() {
  local exit_status=$?
  # First prompt and empty input have no matching C; do not report a D.
  if [[ -n "${SIVTR_PTY_PROXY:-}" && "${__sivtr_block_open:-0}" == 1 ]]; then
    __sivtr_block_open=0
    sivtr pty-proxy report --command-id "$HISTCMD" --command "$(fc -ln -1)" --prompt "$(print -P "$PROMPT")" --cwd "$PWD" --exit "$exit_status"
  fi
  return $exit_status
}
_sivtr_exit_cleanup() {
  local exit_status=$?
  if [[ -n "${SIVTR_PTY_PROXY:-}" && "${__sivtr_block_open:-0}" == 1 ]]; then
    __sivtr_block_open=0
    sivtr pty-proxy report --command "" --prompt "" --cwd "$PWD" --exit "$exit_status" || true
  fi
}
if [[ -n "${SIVTR_PTY_PROXY:-}" ]]; then
  typeset -ga preexec_functions precmd_functions zshexit_functions
  if [[ " ${preexec_functions[*]:-} " != *" _sivtr_preexec "* ]]; then
    preexec_functions=(_sivtr_preexec $preexec_functions)
  fi
  if [[ " ${precmd_functions[*]:-} " != *" _sivtr_precmd "* ]]; then
    precmd_functions=(_sivtr_precmd $precmd_functions)
  fi
  # zsh runs zshexit_functions alongside any user EXIT trap, so an existing
  # `trap 'cleanup' EXIT` keeps its action.
  if [[ " ${zshexit_functions[*]:-} " != *" _sivtr_exit_cleanup "* ]]; then
    zshexit_functions=(_sivtr_exit_cleanup $zshexit_functions)
  fi
fi
if [[ -z "${SIVTR_PTY_PROXIED:-}" ]] && [[ $- == *i* ]] && [[ -z "${SIVTR_NO_PTY_PROXY:-}" ]] && (( $+commands[sivtr] )); then
  exec sivtr pty-proxy run zsh
fi
# <<< sivtr shell integration <<<
"#;

const NUSHELL_MARKER_START: &str = "# >>> sivtr shell integration >>>";
const NUSHELL_MARKER_END: &str = "# <<< sivtr shell integration <<<";
const NUSHELL_HOOK: &str = r#"# >>> sivtr shell integration >>>
$env.SIVTR_TERMINAL_ID = ($env.SIVTR_TERMINAL_ID? | default $"($nu.pid)")
if (($env.SIVTR_PTY_PROXY? | default "") != "") {
    # The proxy's markers are the capture boundary, so nushell's own OSC 133
    # would only add a second, unrelated set.
    $env.config.shell_integration.osc133 = false
    # `commandline` is only meaningful before the command runs, and `history` is
    # not written yet when the prompt comes back, so the command is stashed here
    # and reported below — which also keeps the metadata ahead of the `D`.
    def --env _sivtr_pre_execution [] {
        $env.SIVTR_COMMAND = (commandline)
        print -n "\e]133;C\e\\"
    }
    def --env _sivtr_pre_prompt [] {
        # Read and clear in one step: the stash belongs to the command that just
        # ran, and an empty one means nothing was executed.
        let command = ($env.SIVTR_COMMAND? | default "")
        $env.SIVTR_COMMAND = ""
        if ($command | is-empty) { return }
        let code = (($env.LAST_EXIT_CODE? | default 0) | into int)
        ^sivtr pty-proxy report --command-id (random uuid) --command $command --prompt "" --cwd $"(pwd)" --exit $code
    }
    $env.config.hooks.pre_execution = (($env.config.hooks.pre_execution? | default []) | append {|| _sivtr_pre_execution })
    $env.config.hooks.pre_prompt = (($env.config.hooks.pre_prompt? | default []) | append {|| _sivtr_pre_prompt })
}
if $nu.is-interactive and (($env.SIVTR_PTY_PROXIED? | default "") == "") and (($env.SIVTR_NO_PTY_PROXY? | default "") == "") and (which sivtr | is-not-empty) {
    exec sivtr pty-proxy run nu
}
# <<< sivtr shell integration <<<
"#;

#[cfg(unix)]
const TMUX_MARKER_START: &str = "# >>> sivtr tmux shortcut >>>";
#[cfg(unix)]
const TMUX_MARKER_END: &str = "# <<< sivtr tmux shortcut <<<";
#[cfg(unix)]
const TMUX_HOOK: &str = r##"# >>> sivtr tmux shortcut >>>
bind-key y new-window -c "#{pane_current_path}" "sivtr hotkey-pick-agent --cwd . --provider all"
# <<< sivtr tmux shortcut <<<
"##;

const POWERSHELL_SPEC: HookSpec = HookSpec {
    hook: POWERSHELL_HOOK,
    marker_start: POWERSHELL_MARKER_START,
    marker_end: POWERSHELL_MARKER_END,
};

const BASH_SPEC: HookSpec = HookSpec {
    hook: BASH_HOOK,
    marker_start: BASH_MARKER_START,
    marker_end: BASH_MARKER_END,
};

const ZSH_SPEC: HookSpec = HookSpec {
    hook: ZSH_HOOK,
    marker_start: ZSH_MARKER_START,
    marker_end: ZSH_MARKER_END,
};

const FISH_MARKER_START: &str = "# >>> sivtr shell integration >>>";
const FISH_MARKER_END: &str = "# <<< sivtr shell integration <<<";
const FISH_HOOK: &str = r#"# >>> sivtr shell integration >>>
set -gx SIVTR_TERMINAL_ID (set -q SIVTR_TERMINAL_ID; and echo $SIVTR_TERMINAL_ID; or echo $fish_pid)
set -g __sivtr_native_marks 0
# Fish suppresses its native OSC 133 markers on a dumb terminal even with
# mark-prompt enabled, so the hook writes explicit C/D markers there.
if status test-feature mark-prompt 1>/dev/null 2>/dev/null; and test "$TERM" != dumb
    set __sivtr_native_marks 1
end
function __sivtr_preexec --on-event fish_preexec
    if set -q SIVTR_PTY_PROXY
        if test $__sivtr_native_marks -eq 1
            # Fish 4+ emits OSC 133 C/D itself (C before this event, D before
            # fish_postexec), so only prepare the pending metadata here.
            sivtr pty-proxy report --no-marker --command-id (random) --command "$argv[1]" --prompt "" --cwd "$PWD"
        else
            printf '\033]133;C\033\\\\'
        end
    end
end
function __sivtr_postexec --on-event fish_postexec
    set -l __sivtr_status $status
    if set -q SIVTR_PTY_PROXY; and test $__sivtr_native_marks -ne 1
        sivtr pty-proxy report --command-id (random) --command "$argv[1]" --prompt "" --cwd "$PWD" --exit $__sivtr_status
    end
end
if not set -q SIVTR_PTY_PROXIED; and status is-interactive; and not set -q SIVTR_NO_PTY_PROXY; and type -q sivtr
    exec sivtr pty-proxy run fish
end
# <<< sivtr shell integration <<<
"#;

const FISH_SPEC: HookSpec = HookSpec {
    hook: FISH_HOOK,
    marker_start: FISH_MARKER_START,
    marker_end: FISH_MARKER_END,
};

const NUSHELL_SPEC: HookSpec = HookSpec {
    hook: NUSHELL_HOOK,
    marker_start: NUSHELL_MARKER_START,
    marker_end: NUSHELL_MARKER_END,
};

#[cfg(unix)]
const TMUX_SPEC: HookSpec = HookSpec {
    hook: TMUX_HOOK,
    marker_start: TMUX_MARKER_START,
    marker_end: TMUX_MARKER_END,
};

#[cfg_attr(not(unix), allow(dead_code))]
const MACOS_SHORTCUT_LABEL: &str = "dev.sivtr.pick-codex";

enum InstallStatus {
    Installed,
    Updated,
    Unchanged,
}

/// What a profile holds for one shell's integration block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HookState {
    Missing,
    Current,
    /// A marked block is present but is not the hook this build installs —
    /// typically left behind by an older sivtr. It may call commands that no
    /// longer exist, so capture silently does nothing until it is replaced.
    Outdated,
}

fn hook_state(content: &str, spec: &HookSpec) -> HookState {
    match update_existing_hook(content, spec) {
        None => HookState::Missing,
        Some(updated) if updated == content => HookState::Current,
        Some(_) => HookState::Outdated,
    }
}

/// Resolve an `init` shell name or alias to its hook spec.
fn spec_for_shell(shell: &str) -> Option<&'static HookSpec> {
    match shell {
        "powershell" | "pwsh" => Some(&POWERSHELL_SPEC),
        "bash" => Some(&BASH_SPEC),
        "zsh" => Some(&ZSH_SPEC),
        "fish" => Some(&FISH_SPEC),
        "nu" | "nushell" => Some(&NUSHELL_SPEC),
        _ => None,
    }
}

/// [`HookState`] of `shell`'s block inside a profile's `content`. `shell` is
/// a name `sivtr init` accepts; unknown names report `Missing`.
pub(crate) fn shell_hook_state(shell: &str, content: &str) -> HookState {
    match spec_for_shell(shell) {
        Some(spec) => hook_state(content, spec),
        None => HookState::Missing,
    }
}

fn print_hook_status(name: &str, target: &str, state: HookState, location: &str) -> bool {
    match state {
        HookState::Current => eprintln!("  {name}: installed in {location}"),
        HookState::Outdated => {
            eprintln!("  {name}: outdated in {location}");
            eprintln!("    run `sivtr init {target}` to replace it, then restart the shell");
        }
        HookState::Missing => eprintln!("  {name}: not installed ({location})"),
    }
    state != HookState::Missing
}

/// Install or upgrade shell capture, show status, or uninstall hooks.
/// Capture settings are read by the proxy; installing never resets an opt-out.
pub fn execute(shell: &str) -> Result<()> {
    let target = shell.to_lowercase();
    match target.as_str() {
        "powershell" | "pwsh" => install_powershell_hook(),
        "bash" => install_single_shell_hook(&bash_profile_path()?, &BASH_SPEC),
        "zsh" => install_single_shell_hook(&zsh_profile_path()?, &ZSH_SPEC),
        "fish" => install_single_shell_hook(&fish_config_path()?, &FISH_SPEC),
        "nu" | "nushell" => install_single_shell_hook(&nushell_config_path()?, &NUSHELL_SPEC),
        "all" | "-all" | "--all" => install_all_shell_hooks(),
        "tmux" => install_tmux_shortcut(),
        "linux-shortcut" => install_linux_shortcut(),
        "macos-shortcut" => install_macos_shortcut(),
        "show" | "status" => {
            show_status()?;
            Ok(())
        }
        "uninstall" => {
            uninstall_all()?;
            Ok(())
        }
        _ => {
            eprintln!(
                "sivtr: supported targets are powershell, bash, zsh, fish, nushell, all, tmux, linux-shortcut, macos-shortcut, show, uninstall"
            );
            eprintln!(
                "  usage: sivtr init <powershell|bash|zsh|fish|nushell|all|tmux|linux-shortcut|macos-shortcut|show|uninstall>"
            );
            std::process::exit(1);
        }
    }
}

/// Print shell integration hook script to stdout for dynamic evaluation (zero-mutation).
pub fn print_hook(shell: &str) -> Result<()> {
    let hook = get_hook(shell)?;
    print!("{hook}");
    Ok(())
}

/// Retrieve the raw hook script for the specified shell.
pub(crate) fn get_hook(shell: &str) -> Result<&'static str> {
    let target = shell.to_lowercase();
    match spec_for_shell(&target) {
        Some(spec) => Ok(spec.hook),
        None => anyhow::bail!(
            "unsupported shell: '{shell}'. Supported: bash, zsh, fish, powershell (pwsh), nushell (nu)"
        ),
    }
}

fn install_powershell_hook() -> Result<()> {
    let mut installed = Vec::new();
    let mut updated = Vec::new();
    let mut failed = Vec::new();

    for cmd in &["pwsh", "powershell"] {
        if let Ok(path) = get_ps_profile(cmd) {
            match install_into_profile(Path::new(&path), &POWERSHELL_SPEC) {
                Ok(InstallStatus::Installed) => installed.push(path),
                Ok(InstallStatus::Updated) => updated.push(path),
                Ok(InstallStatus::Unchanged) => eprintln!("sivtr: already installed in {path}"),
                Err(err) => failed.push((path, err)),
            }
        }
    }

    print_install_summary(&installed, &updated);
    for (path, err) in failed {
        eprintln!("sivtr: failed to update {path}");
        eprintln!("  {err}");
    }
    Ok(())
}

fn install_all_shell_hooks() -> Result<()> {
    install_powershell_hook()?;
    install_single_shell_hook(&bash_profile_path()?, &BASH_SPEC)?;
    install_single_shell_hook(&zsh_profile_path()?, &ZSH_SPEC)?;
    install_single_shell_hook(&fish_config_path()?, &FISH_SPEC)?;
    install_single_shell_hook(&nushell_config_path()?, &NUSHELL_SPEC)?;
    Ok(())
}

fn install_single_shell_hook(profile_path: &Path, spec: &HookSpec) -> Result<()> {
    match install_into_profile(profile_path, spec)? {
        InstallStatus::Installed => {
            eprintln!("sivtr: installed into {}", profile_path.display());
            eprintln!("  restart your terminal to activate");
        }
        InstallStatus::Updated => {
            eprintln!("sivtr: updated {}", profile_path.display());
            eprintln!("  restart your terminal to activate");
        }
        InstallStatus::Unchanged => {
            eprintln!("sivtr: already installed in {}", profile_path.display());
            eprintln!("sivtr: no new installation needed (already set up)");
        }
    }
    Ok(())
}

#[cfg(unix)]
fn install_tmux_shortcut() -> Result<()> {
    let path = tmux_config_path()?;
    match install_into_profile(&path, &TMUX_SPEC)? {
        InstallStatus::Installed => {
            eprintln!("sivtr: installed tmux shortcut into {}", path.display());
            eprintln!("  shortcut: prefix + y");
            eprintln!("  reload with: tmux source-file {}", path.display());
        }
        InstallStatus::Updated => {
            eprintln!("sivtr: updated tmux shortcut in {}", path.display());
            eprintln!("  shortcut: prefix + y");
            eprintln!("  reload with: tmux source-file {}", path.display());
        }
        InstallStatus::Unchanged => {
            eprintln!(
                "sivtr: tmux shortcut already installed in {}",
                path.display()
            );
            eprintln!("  shortcut: prefix + y");
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn install_tmux_shortcut() -> Result<()> {
    anyhow::bail!("`sivtr init tmux` is only supported on Unix-like systems");
}

#[cfg(unix)]
fn install_linux_shortcut() -> Result<()> {
    let home = dirs::home_dir().context("Failed to resolve home directory")?;
    let bin_dir = home.join(".local").join("bin");
    let applications_dir = home.join(".local").join("share").join("applications");
    fs::create_dir_all(&bin_dir)?;
    fs::create_dir_all(&applications_dir)?;

    let cwd = std::env::current_dir().context("Failed to resolve current directory")?;
    let sivtr_bin = std::env::current_exe().context("Failed to resolve current executable")?;
    let terminal = detect_linux_terminal();
    let script_path = bin_dir.join("sivtr-pick-codex");
    let desktop_path = applications_dir.join("sivtr-pick-codex.desktop");

    write_linux_shortcut_script(&script_path, &cwd, &sivtr_bin, terminal.as_deref())?;
    write_linux_shortcut_desktop_entry(&desktop_path, &script_path)?;

    eprintln!("sivtr: installed Linux shortcut launcher");
    eprintln!("  script:  {}", script_path.display());
    eprintln!("  desktop: {}", desktop_path.display());
    if let Some(terminal) = terminal {
        eprintln!("  terminal: {terminal}");
    } else {
        eprintln!(
            "  terminal: not auto-detected; edit the script before binding a desktop shortcut"
        );
    }
    eprintln!("  bind your desktop shortcut to: {}", script_path.display());
    Ok(())
}

#[cfg(not(unix))]
fn install_linux_shortcut() -> Result<()> {
    anyhow::bail!("`sivtr init linux-shortcut` is only supported on Unix-like systems");
}

#[cfg(unix)]
fn install_macos_shortcut() -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Err(anyhow::anyhow!(
            "`sivtr init macos-shortcut` must be run on macOS"
        ));
    }

    let home = dirs::home_dir().context("Failed to resolve home directory")?;
    let bin_dir = home.join(".local").join("bin");
    let launch_agents_dir = home.join("Library").join("LaunchAgents");
    fs::create_dir_all(&bin_dir)?;
    fs::create_dir_all(&launch_agents_dir)?;

    let cwd = std::env::current_dir().context("Failed to resolve current directory")?;
    let sivtr_bin = std::env::current_exe().context("Failed to resolve current executable")?;
    let script_path = bin_dir.join("sivtr-pick-codex");
    let plist_path = launch_agents_dir.join(format!("{MACOS_SHORTCUT_LABEL}.plist"));

    write_macos_shortcut_script(&script_path, &cwd, &sivtr_bin)?;
    write_macos_shortcut_plist(&plist_path, &script_path)?;

    eprintln!("sivtr: installed macOS shortcut launcher");
    eprintln!("  script: {}", script_path.display());
    eprintln!("  agent:  {}", plist_path.display());
    eprintln!(
        "  load with: launchctl bootstrap gui/$(id -u) {}",
        plist_path.display()
    );
    eprintln!(
        "  run manually: osascript -e 'tell application \"Terminal\" to do script \"{}\"'",
        shell_double_quote(&script_path.to_string_lossy())
    );
    Ok(())
}

#[cfg(not(unix))]
fn install_macos_shortcut() -> Result<()> {
    anyhow::bail!("`sivtr init macos-shortcut` is only supported on macOS");
}

fn print_install_summary(installed: &[String], updated: &[String]) {
    if installed.is_empty() && updated.is_empty() {
        eprintln!("sivtr: no new installation needed (already set up)");
        return;
    }

    for path in installed {
        eprintln!("sivtr: installed into {path}");
    }
    for path in updated {
        eprintln!("sivtr: updated {path}");
    }
    eprintln!("  restart your terminal to activate");
}

fn show_status() -> Result<()> {
    let mut any_installed = false;

    // PowerShell (dynamic discovery — try both pwsh and powershell)
    for cmd in &["pwsh", "powershell"] {
        if let Ok(profile) = get_ps_profile(cmd) {
            let path = Path::new(&profile);
            if path.exists() {
                let content = fs::read_to_string(path).unwrap_or_default();
                any_installed |= print_hook_status(
                    &format!("powershell ({cmd})"),
                    "powershell",
                    hook_state(&content, &POWERSHELL_SPEC),
                    &profile,
                );
            } else {
                eprintln!("  powershell ({cmd}): not installed (no profile at {profile})");
            }
        }
    }

    for spec_ref in shell_specs() {
        match (spec_ref.path_fn)() {
            Ok(path) => {
                if path.exists() {
                    let content = fs::read_to_string(&path).unwrap_or_default();
                    any_installed |= print_hook_status(
                        spec_ref.name,
                        spec_ref.name,
                        hook_state(&content, spec_ref.spec),
                        &path.display().to_string(),
                    );
                } else {
                    eprintln!(
                        "  {}: not installed (no profile at {})",
                        spec_ref.name,
                        path.display()
                    );
                }
            }
            Err(e) => {
                eprintln!("  {}: unavailable ({e})", spec_ref.name);
            }
        }
    }

    #[cfg(unix)]
    {
        let tmux_path = tmux_config_path()?;
        if tmux_path.exists() {
            let content = fs::read_to_string(&tmux_path).unwrap_or_default();
            if content.contains(TMUX_MARKER_START) {
                eprintln!("  tmux: shortcut installed ({})", tmux_path.display());
                any_installed = true;
            } else {
                eprintln!("  tmux: not installed");
            }
        } else {
            eprintln!("  tmux: not installed (no config)");
        }
    }

    if any_installed {
        eprintln!("  session log dir: {}", session_log_dir().display());
    } else {
        eprintln!("  no shell hooks installed");
        eprintln!("  run `sivtr init bash` (or zsh/fish/pwsh/nushell) to install");
    }

    Ok(())
}

fn uninstall_all() -> Result<()> {
    let mut removed = 0usize;

    // PowerShell profiles
    for cmd in &["pwsh", "powershell"] {
        if let Ok(profile) = get_ps_profile(cmd) {
            let path = Path::new(&profile);
            if path.exists() {
                if let Ok(content) = fs::read_to_string(path) {
                    if let Some(updated) = remove_hook_block(&content, &POWERSHELL_SPEC) {
                        fs::write(path, updated)?;
                        eprintln!("sivtr: removed powershell ({cmd}) hook from {profile}");
                        removed += 1;
                    }
                }
            }
        }
    }

    for spec_ref in shell_specs() {
        if let Ok(path) = (spec_ref.path_fn)() {
            if path.exists() {
                let content = fs::read_to_string(&path)
                    .with_context(|| format!("Failed to read {}", path.display()))?;
                if let Some(updated) = remove_hook_block(&content, spec_ref.spec) {
                    fs::write(&path, updated)
                        .with_context(|| format!("Failed to write {}", path.display()))?;
                    eprintln!(
                        "sivtr: removed {} hook from {}",
                        spec_ref.name,
                        path.display()
                    );
                    removed += 1;
                }
            }
        }
    }

    #[cfg(unix)]
    {
        let tmux_path = tmux_config_path()?;
        if tmux_path.exists() {
            let content = fs::read_to_string(&tmux_path).unwrap_or_default();
            if let Some(updated) = remove_hook_block(&content, &TMUX_SPEC) {
                fs::write(&tmux_path, updated)?;
                eprintln!("sivtr: removed tmux shortcut from {}", tmux_path.display());
                removed += 1;
            }
        }
    }

    if removed == 0 {
        eprintln!("sivtr: no hooks found to remove");
    } else {
        eprintln!("sivtr: removed {removed} hook(s). Restart your terminal to deactivate.");
    }

    Ok(())
}

struct ShellSpecRef<'a> {
    name: &'static str,
    spec: &'a HookSpec,
    path_fn: fn() -> Result<PathBuf>,
}

fn shell_specs() -> Vec<ShellSpecRef<'static>> {
    vec![
        ShellSpecRef {
            name: "bash",
            spec: &BASH_SPEC,
            path_fn: bash_profile_path,
        },
        ShellSpecRef {
            name: "zsh",
            spec: &ZSH_SPEC,
            path_fn: zsh_profile_path,
        },
        ShellSpecRef {
            name: "fish",
            spec: &FISH_SPEC,
            path_fn: fish_config_path,
        },
        ShellSpecRef {
            name: "nushell",
            spec: &NUSHELL_SPEC,
            path_fn: nushell_config_path,
        },
    ]
    // PowerShell detected dynamically — handled inline in show_status/uninstall if needed
}

fn session_log_dir() -> PathBuf {
    sivtr_core::workspace::home_dir().join("workspaces")
}

fn remove_hook_block(content: &str, spec: &HookSpec) -> Option<String> {
    if let Some((start, end)) = find_marked_block(content, spec.marker_start, spec.marker_end) {
        let mut updated = String::with_capacity(content.len() - (end - start));
        updated.push_str(&content[..start]);
        updated.push_str(content[end..].trim_start_matches('\n'));
        Some(updated)
    } else if content.contains(spec.hook) {
        Some(content.replacen(spec.hook, "", 1))
    } else {
        None
    }
}

fn install_into_profile(profile_path: &Path, spec: &HookSpec) -> Result<InstallStatus> {
    if profile_path.exists() {
        let content = fs::read_to_string(profile_path)?;
        if let Some(updated) = update_existing_hook(&content, spec) {
            if updated == content {
                return Ok(InstallStatus::Unchanged);
            }
            fs::write(profile_path, updated)?;
            return Ok(InstallStatus::Updated);
        }
    }

    if let Some(parent) = profile_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(profile_path)?;
    writeln!(file, "\n{}", spec.hook)?;
    Ok(InstallStatus::Installed)
}

fn bash_profile_path() -> Result<PathBuf> {
    let home = dirs::home_dir().context("Failed to resolve home directory")?;
    Ok(home.join(".bashrc"))
}

fn zsh_profile_path() -> Result<PathBuf> {
    let home = dirs::home_dir().context("Failed to resolve home directory")?;
    Ok(home.join(".zshrc"))
}

fn fish_config_path() -> Result<PathBuf> {
    let home = dirs::home_dir().context("Failed to resolve home directory")?;
    Ok(fish_config_in(
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .as_deref(),
        &home,
    ))
}

/// Fish follows the XDG layout on every platform; `dirs::config_dir()` would
/// put the file under ~/Library on macOS, where fish never reads it.
fn fish_config_in(xdg_config_home: Option<&Path>, home: &Path) -> PathBuf {
    match xdg_config_home.filter(|path| !path.as_os_str().is_empty()) {
        Some(xdg) => xdg.join("fish").join("config.fish"),
        None => home.join(".config").join("fish").join("config.fish"),
    }
}

fn nushell_config_path() -> Result<PathBuf> {
    if let Ok(path) = get_nu_config_path("nu") {
        return Ok(PathBuf::from(path));
    }

    let config_dir = dirs::config_dir().context("Failed to resolve config directory")?;
    Ok(config_dir.join("nushell").join("config.nu"))
}

#[cfg(unix)]
fn tmux_config_path() -> Result<PathBuf> {
    let home = dirs::home_dir().context("Failed to resolve home directory")?;
    Ok(home.join(".tmux.conf"))
}

fn get_ps_profile(cmd: &str) -> Result<String> {
    let path = shell_printed_path(cmd, &["-NoProfile", "-Command", "Write-Output $PROFILE"])?;
    path.context("empty profile path")
}

fn get_nu_config_path(cmd: &str) -> Result<String> {
    let path = shell_printed_path(cmd, &["-c", "print $nu.config-path"])?;
    path.context("empty config path")
}

/// Run a shell command that prints a path (`$PROFILE`, `$nu.config-path`)
/// and return the trimmed stdout; `Ok(None)` when the shell printed nothing.
/// The single "ask a shell for a path" spelling across init/doctor/MCP.
pub(crate) fn shell_printed_path(cmd: &str, args: &[&str]) -> Result<Option<String>> {
    let output = Command::new(cmd)
        .args(args)
        .output()
        .context("Failed to run shell")?;
    if !output.status.success() {
        anyhow::bail!("shell {cmd} exited with {}", output.status);
    }
    let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok((!value.is_empty()).then_some(value))
}

fn update_existing_hook(content: &str, spec: &HookSpec) -> Option<String> {
    if content.contains(spec.hook) {
        return Some(content.to_string());
    }

    if let Some((start, end)) = find_marked_block(content, spec.marker_start, spec.marker_end) {
        let mut updated = String::with_capacity(content.len() - (end - start) + spec.hook.len());
        updated.push_str(&content[..start]);
        updated.push_str(spec.hook);
        updated.push_str(&content[end..]);
        return Some(updated);
    }

    None
}

#[cfg(unix)]
fn detect_linux_terminal() -> Option<String> {
    for candidate in [
        "x-terminal-emulator",
        "gnome-terminal",
        "konsole",
        "kitty",
        "alacritty",
        "foot",
        "wezterm",
        "xterm",
    ] {
        if command_exists(candidate) {
            return Some(candidate.to_string());
        }
    }
    None
}

#[cfg(unix)]
fn command_exists(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths).any(|dir| {
                let candidate = dir.join(name);
                candidate.is_file()
            })
        })
        .unwrap_or(false)
}

#[cfg(unix)]
fn write_linux_shortcut_script(
    path: &Path,
    cwd: &Path,
    sivtr_bin: &Path,
    terminal: Option<&str>,
) -> Result<()> {
    let script = render_linux_shortcut_script(cwd, sivtr_bin, terminal);
    fs::write(path, script)?;
    #[cfg(unix)]
    {
        let mut perms = fs::metadata(path)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(path, perms)?;
    }
    Ok(())
}

#[cfg(unix)]
fn render_linux_shortcut_script(cwd: &Path, sivtr_bin: &Path, terminal: Option<&str>) -> String {
    let cwd = shell_single_quote(&cwd.to_string_lossy());
    let sivtr_bin = shell_single_quote(&sivtr_bin.to_string_lossy());
    let launcher = terminal
        .map(build_terminal_launch_command)
        .unwrap_or_else(|| {
            "printf 'Edit this launcher to choose a terminal, then run again.\\n'; read -r _"
                .to_string()
        });

    format!(
        "#!/usr/bin/env bash\nset -euo pipefail\nexport PROJECT_CWD='{cwd}'\nexport SIVTR_BIN='{sivtr_bin}'\n{launcher}\n"
    )
}

#[cfg(unix)]
fn build_terminal_launch_command(terminal: &str) -> String {
    let picker =
        "cd \"$PROJECT_CWD\"; exec \"$SIVTR_BIN\" hotkey-pick-agent --cwd \"$PROJECT_CWD\" --provider all";
    match terminal {
        "gnome-terminal" => format!("exec gnome-terminal -- bash -lc '{picker}'"),
        "konsole" => format!("exec konsole --noclose -e bash -lc '{picker}'"),
        "kitty" => format!("exec kitty bash -lc '{picker}'"),
        "alacritty" => format!("exec alacritty -e bash -lc '{picker}'"),
        "foot" => format!("exec foot bash -lc '{picker}'"),
        "wezterm" => format!("exec wezterm start --cwd \"$PROJECT_CWD\" -- bash -lc '{picker}'"),
        "xterm" => format!("exec xterm -e bash -lc '{picker}'"),
        _ => format!("exec {terminal} -e bash -lc '{picker}'"),
    }
}

#[cfg_attr(not(unix), allow(dead_code))]
fn write_macos_shortcut_script(path: &Path, cwd: &Path, sivtr_bin: &Path) -> Result<()> {
    let script = render_macos_shortcut_script(cwd, sivtr_bin);
    fs::write(path, script)?;
    #[cfg(unix)]
    {
        let mut perms = fs::metadata(path)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(path, perms)?;
    }
    Ok(())
}

#[cfg_attr(not(unix), allow(dead_code))]
fn render_macos_shortcut_script(cwd: &Path, sivtr_bin: &Path) -> String {
    let cwd = shell_single_quote(&cwd.to_string_lossy());
    let sivtr_bin = shell_single_quote(&sivtr_bin.to_string_lossy());
    format!(
        "#!/usr/bin/env bash\nset -euo pipefail\nexport PROJECT_CWD='{cwd}'\nexport SIVTR_BIN='{sivtr_bin}'\ncd \"$PROJECT_CWD\"\nexec \"$SIVTR_BIN\" hotkey-pick-agent --cwd \"$PROJECT_CWD\" --provider all\n"
    )
}

#[cfg_attr(not(unix), allow(dead_code))]
fn write_macos_shortcut_plist(path: &Path, script_path: &Path) -> Result<()> {
    let plist = render_macos_shortcut_plist(script_path);
    fs::write(path, plist)?;
    Ok(())
}

#[cfg_attr(not(unix), allow(dead_code))]
fn render_macos_shortcut_plist(script_path: &Path) -> String {
    let script = xml_escape(&script_path.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{MACOS_SHORTCUT_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/bin/osascript</string>
    <string>-e</string>
    <string>tell application "Terminal" to do script "{script}"</string>
  </array>
</dict>
</plist>
"#
    )
}

#[cfg(unix)]
fn write_linux_shortcut_desktop_entry(path: &Path, script_path: &Path) -> Result<()> {
    let desktop = format!(
        "[Desktop Entry]\nType=Application\nName=Sivtr Pick Codex\nExec={}\nTerminal=false\nCategories=Development;\n",
        desktop_exec_quote(&script_path.to_string_lossy())
    );
    fs::write(path, desktop)?;
    Ok(())
}

#[cfg_attr(not(unix), allow(dead_code))]
fn shell_single_quote(value: &str) -> String {
    value.replace('\'', "'\"'\"'")
}

#[cfg_attr(not(unix), allow(dead_code))]
fn desktop_exec_quote(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg_attr(not(unix), allow(dead_code))]
fn shell_double_quote(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg_attr(not(unix), allow(dead_code))]
fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn find_marked_block(
    content: &str,
    start_marker: &str,
    end_marker: &str,
) -> Option<(usize, usize)> {
    let start = content.find(start_marker)?;
    let end_marker_offset = content[start..].find(end_marker)?;
    let end = start + end_marker_offset + end_marker.len();
    Some((start, end))
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::{
        build_terminal_launch_command, command_exists, render_linux_shortcut_script,
        shell_single_quote, TMUX_HOOK, TMUX_SPEC,
    };
    use super::{
        desktop_exec_quote, fish_config_in, render_macos_shortcut_plist,
        render_macos_shortcut_script, shell_hook_state, shell_printed_path, update_existing_hook,
        xml_escape, HookState, BASH_HOOK, BASH_SPEC, FISH_HOOK, FISH_SPEC, MACOS_SHORTCUT_LABEL,
        NUSHELL_HOOK, NUSHELL_SPEC, POWERSHELL_HOOK, POWERSHELL_SPEC, ZSH_HOOK, ZSH_SPEC,
    };
    use std::path::Path;

    #[test]
    fn get_hook_returns_expected_scripts() {
        assert!(super::get_hook("bash")
            .unwrap()
            .contains("SIVTR_TERMINAL_ID"));
        assert!(super::get_hook("zsh")
            .unwrap()
            .contains("SIVTR_TERMINAL_ID"));
        assert!(super::get_hook("fish")
            .unwrap()
            .contains("SIVTR_TERMINAL_ID"));
        assert!(super::get_hook("pwsh")
            .unwrap()
            .contains("SIVTR_TERMINAL_ID"));
        assert!(super::get_hook("nu").unwrap().contains("SIVTR_TERMINAL_ID"));
        assert!(super::get_hook("powershell")
            .unwrap()
            .contains("SIVTR_TERMINAL_ID"));
        assert!(super::get_hook("nushell")
            .unwrap()
            .contains("SIVTR_TERMINAL_ID"));
        assert!(super::get_hook("unsupported").is_err());
    }

    #[test]
    fn shell_printed_path_rejects_nonzero_exit_code() {
        // A failed shell that still writes stdout must not yield a path.
        #[cfg(unix)]
        let result = shell_printed_path("sh", &["-c", "echo junk; exit 1"]);
        #[cfg(windows)]
        let result = shell_printed_path("cmd", &["/C", "echo junk & exit /b 1"]);
        assert!(result.is_err(), "nonzero exit must not parse as a path");
    }

    #[test]
    fn hook_left_by_an_older_version_is_reported_outdated() {
        // The block 0.7.x installed: same markers, but it calls `sivtr flush`,
        // which no longer exists.
        let stale = "before\n# >>> sivtr shell integration >>>\n_sivtr_precmd() {\n  sivtr flush >/dev/null 2>&1 || true\n}\n# <<< sivtr shell integration <<<\nafter\n";
        assert_eq!(shell_hook_state("zsh", stale), HookState::Outdated);

        let current = format!("before\n{ZSH_HOOK}\nafter\n");
        assert_eq!(shell_hook_state("zsh", &current), HookState::Current);

        assert_eq!(shell_hook_state("zsh", "export A=1\n"), HookState::Missing);
    }

    #[test]
    fn keeps_current_powershell_hook_unchanged() {
        let profile = format!("before\n{POWERSHELL_HOOK}\nafter\n");
        let updated = update_existing_hook(&profile, &POWERSHELL_SPEC)
            .expect("current hook should be detected");

        assert_eq!(updated, profile);
    }

    #[test]
    fn upgrades_legacy_capture_hooks_in_place() {
        let dir = tempfile::tempdir().unwrap();
        for (index, spec) in [&POWERSHELL_SPEC, &BASH_SPEC, &ZSH_SPEC, &NUSHELL_SPEC]
            .into_iter()
            .enumerate()
        {
            let path = dir.path().join(format!("profile-{index}"));
            std::fs::write(
                &path,
                format!(
                    "before\n{}\nsivtr flush\n{}\nafter\n",
                    spec.marker_start, spec.marker_end
                ),
            )
            .unwrap();
            assert!(matches!(
                super::install_into_profile(&path, spec).unwrap(),
                super::InstallStatus::Updated
            ));
            let expected = format!("before\n{}\nafter\n", spec.hook);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
            assert!(matches!(
                super::install_into_profile(&path, spec).unwrap(),
                super::InstallStatus::Unchanged
            ));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
        }
    }

    #[cfg(windows)]
    #[test]
    fn powershell_handoff_preserves_non_repl_invocations() {
        use base64::Engine;
        use std::io::Write;
        use std::process::{Command, Stdio};

        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("profile.ps1");
        std::fs::write(
            &profile,
            format!(
                "function sivtr {{ [Console]::WriteLine('PROXY_HANDOFF'); $global:LASTEXITCODE = 0 }}\n{POWERSHELL_HOOK}\n[Console]::WriteLine('ORIGINAL_COMMAND')\n"
            ),
        )
        .unwrap();
        let source = format!(". '{}'", profile.display().to_string().replace('\'', "''"));
        let encoded_source = base64::engine::general_purpose::STANDARD.encode(
            source
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        );

        for shell in ["powershell", "pwsh"] {
            for flag in [
                "-File",
                "-f",
                "-FiL",
                "-Command",
                "-c",
                "-Com",
                "-NonInteractive",
                "-noni",
                "-EncodedCommand",
                "-ec",
                "",
            ] {
                let mut command = Command::new(shell);
                command
                    .args(["-NoLogo", "-NoProfile", "-ExecutionPolicy", "Bypass"])
                    .env_remove("SIVTR_PTY_PROXY")
                    .env_remove("SIVTR_PTY_PROXIED")
                    .env_remove("SIVTR_NO_PTY_PROXY")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                match flag {
                    "-File" | "-f" | "-FiL" => {
                        command.arg(flag).arg(&profile);
                    }
                    "-Command" | "-c" | "-Com" => {
                        command.args([flag, &source]);
                    }
                    "-EncodedCommand" | "-ec" => {
                        command.args([flag, &encoded_source]);
                    }
                    "" => {}
                    _ => {
                        command.arg(flag);
                    }
                }
                let mut child = command.spawn().expect("start PowerShell");
                if matches!(flag, "-NonInteractive" | "-noni" | "") {
                    writeln!(child.stdin.take().unwrap(), "{source}\nexit").unwrap();
                }
                let output = child.wait_with_output().unwrap();
                let stdout = String::from_utf8_lossy(&output.stdout);
                assert!(
                    output.status.success(),
                    "{shell} {flag}: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(
                    stdout.contains("PROXY_HANDOFF"),
                    flag.is_empty(),
                    "{shell} {flag}: {stdout}"
                );
                assert_eq!(
                    stdout.contains("ORIGINAL_COMMAND"),
                    !flag.is_empty(),
                    "{shell} {flag}: {stdout}"
                );
            }
        }
    }

    #[test]
    fn every_hook_proxies_the_terminal_and_gates_capture() {
        for hook in [
            POWERSHELL_HOOK,
            BASH_HOOK,
            ZSH_HOOK,
            FISH_HOOK,
            NUSHELL_HOOK,
        ] {
            // One re-exec entry, and it must be guarded or the shell loops.
            assert!(hook.contains("sivtr pty-proxy run"), "{hook}");
            assert!(hook.contains("SIVTR_PTY_PROXIED"), "{hook}");
            // Capture is only announced when a proxy is actually listening.
            assert!(hook.contains("SIVTR_PTY_PROXY"), "{hook}");
            assert!(hook.contains("pty-proxy report"), "{hook}");
            assert!(!hook.contains("sivtr flush"), "{hook}");
            // The removed tee/trap approach must not come back.
            assert!(!hook.contains("tee \"$SIVTR_CAPTURE_FILE\""), "{hook}");
        }

        // Every hook opens the block itself and lets `report` close it.
        for hook in [
            POWERSHELL_HOOK,
            BASH_HOOK,
            ZSH_HOOK,
            FISH_HOOK,
            NUSHELL_HOOK,
        ] {
            assert!(hook.contains("133;C"), "{hook}");
        }
    }

    #[test]
    fn shell_hooks_do_not_run_workspace_resolution() {
        for hook in [
            POWERSHELL_HOOK,
            BASH_HOOK,
            ZSH_HOOK,
            FISH_HOOK,
            NUSHELL_HOOK,
        ] {
            assert!(!hook.contains("git rev-parse"));
            assert!(!hook.contains("terminal-log"));
            assert!(!hook.contains("SIVTR_SESSION_LOG"));
        }
    }

    #[test]
    fn hooks_only_report_with_a_matching_start_and_close_open_blocks_on_exit() {
        for hook in [BASH_HOOK, ZSH_HOOK] {
            assert!(hook.contains("__sivtr_block_open=1"), "{hook}");
            assert!(hook.contains("__sivtr_block_open:-0"), "{hook}");
        }
        assert!(POWERSHELL_HOOK.contains("$Global:_sivtr_block_open"));
        assert!(BASH_HOOK.contains("__sivtr_exit_cleanup"));
        assert!(ZSH_HOOK.contains("_sivtr_exit_cleanup"));
        assert!(ZSH_HOOK.contains("zshexit_functions"));
    }

    #[cfg(unix)]
    fn run_interactive_hook_shell(
        shell: &str,
        profile: &str,
        input: &str,
        hook: &str,
    ) -> (Option<i32>, String) {
        let (code, log, _) = run_interactive_hook_shell_env(shell, profile, input, hook, "dumb");
        (code, log)
    }

    #[cfg(unix)]
    fn run_interactive_hook_shell_env(
        shell: &str,
        profile: &str,
        input: &str,
        hook: &str,
        term: &str,
    ) -> (Option<i32>, String, String) {
        if shell == "fish" {
            return run_interactive_fish_shell_env(profile, input, hook, term);
        }
        use std::io::Write;
        use std::process::{Command, Stdio};

        let dir = tempfile::tempdir().expect("temp dir");
        let hook_path = dir.path().join("hook.sh");
        let log_path = dir.path().join("reports.log");
        let history_path = dir.path().join("history");
        let config_dir = dir.path().join("config");
        std::fs::write(&hook_path, hook).expect("write hook");
        std::fs::write(&history_path, "stale-history-command\n").expect("write history");
        let rc = profile
            .replace("@LOG@", &log_path.display().to_string())
            .replace("@HOOK@", &hook_path.display().to_string())
            .replace("@HISTORY@", &history_path.display().to_string());

        let mut command = Command::new(shell);
        match shell {
            "bash" => {
                let rc_path = dir.path().join("rc");
                std::fs::write(&rc_path, rc).expect("write bash rc");
                command
                    .args(["--noprofile", "--rcfile"])
                    .arg(&rc_path)
                    .arg("-i");
            }
            "zsh" => {
                std::fs::write(dir.path().join(".zshrc"), rc).expect("write zshrc");
                command.env("ZDOTDIR", dir.path()).arg("-i");
            }
            other => panic!("unsupported hook shell: {other}"),
        }
        let mut child = command
            .env("HOME", dir.path())
            .env("USERPROFILE", dir.path())
            .env("XDG_CONFIG_HOME", &config_dir)
            .env("XDG_DATA_HOME", dir.path().join("data"))
            .env("XDG_CACHE_HOME", dir.path().join("cache"))
            .env("XDG_STATE_HOME", dir.path().join("state"))
            .env("SIVTR_HOME", dir.path().join("sivtr"))
            .env("TERM", term)
            .env("HOOK_LOG", &log_path)
            .env("HOOK_FILE", &hook_path)
            .env("HOOK_HISTORY", &history_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn hook shell");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(input.as_bytes())
            .expect("write input");
        let output = child.wait_with_output().expect("wait hook shell");
        let log = std::fs::read_to_string(&log_path).unwrap_or_default();
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        (output.status.code(), log, stdout)
    }

    /// Fish only runs its interactive reader (and fires `fish_preexec` /
    /// `fish_postexec`) when stdin is a terminal, so hook tests need a pty
    /// instead of pipes.
    #[cfg(unix)]
    fn run_interactive_fish_shell_env(
        profile: &str,
        input: &str,
        hook: &str,
        term: &str,
    ) -> (Option<i32>, String, String) {
        use portable_pty::{native_pty_system, CommandBuilder, PtySize};
        use std::io::{Read, Write};
        use std::time::{Duration, Instant};

        let dir = tempfile::tempdir().expect("temp dir");
        let hook_path = dir.path().join("hook.sh");
        let log_path = dir.path().join("reports.log");
        let history_path = dir.path().join("history");
        let config_dir = dir.path().join("config");
        let fish_config_dir = config_dir.join("fish");
        std::fs::write(&hook_path, hook).expect("write hook");
        std::fs::write(&history_path, "stale-history-command\n").expect("write history");
        let rc = profile
            .replace("@LOG@", &log_path.display().to_string())
            .replace("@HOOK@", &hook_path.display().to_string())
            .replace("@HISTORY@", &history_path.display().to_string());
        std::fs::create_dir_all(&fish_config_dir).expect("fish config dir");
        std::fs::write(fish_config_dir.join("config.fish"), rc).expect("write fish config");

        let pair = native_pty_system()
            .openpty(PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            })
            .expect("open hook pty");
        let mut command = CommandBuilder::new("fish");
        command.arg("-i");
        command.env("HOME", dir.path());
        command.env("USERPROFILE", dir.path());
        command.env("XDG_CONFIG_HOME", &config_dir);
        command.env("XDG_DATA_HOME", dir.path().join("data"));
        command.env("XDG_CACHE_HOME", dir.path().join("cache"));
        command.env("XDG_STATE_HOME", dir.path().join("state"));
        command.env("SIVTR_HOME", dir.path().join("sivtr"));
        command.env("TERM", term);
        command.env("HOOK_LOG", &log_path);
        command.env("HOOK_FILE", &hook_path);
        command.env("HOOK_HISTORY", &history_path);
        let mut child = pair.slave.spawn_command(command).expect("spawn hook shell");
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().expect("pty reader");
        let mut writer = pair.master.take_writer().expect("pty writer");
        let drain = std::thread::spawn(move || {
            let mut out = Vec::new();
            let mut buffer = [0u8; 4096];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(read) => out.extend_from_slice(&buffer[..read]),
                }
            }
            out
        });
        writer.write_all(input.as_bytes()).expect("write input");
        writer.flush().expect("flush");
        drop(writer);

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut exit_code = None;
        let mut reaped = false;
        while Instant::now() < deadline {
            match child.try_wait() {
                Ok(Some(status)) => {
                    exit_code = i32::try_from(status.exit_code()).ok();
                    reaped = true;
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => break,
            }
        }
        if !reaped {
            let _ = child.kill();
            let _ = child.wait();
        }
        let stdout = String::from_utf8_lossy(&drain.join().unwrap_or_default()).into_owned();
        let log = std::fs::read_to_string(&log_path).unwrap_or_default();
        (exit_code, log, stdout)
    }

    #[cfg(unix)]
    #[test]
    fn bash_hook_reports_only_blocks_with_a_start_and_closes_on_exit() {
        let rc = r#": > "@LOG@"
sivtr() { printf 'REPORT %s\n' "$*" >> "$HOOK_LOG"; }
export SIVTR_PTY_PROXY=1
export SIVTR_PTY_PROXIED=1
PS1='$ '
HISTFILE="@HISTORY@"
source "@HOOK@"
"#;
        let (code, log) =
            run_interactive_hook_shell("bash", rc, "echo hook-body\n\nexit 0\n", BASH_HOOK);
        assert_eq!(code, Some(0));
        assert!(
            !log.contains("stale-history-command"),
            "first prompt must not report seeded history: {log}"
        );
        assert!(
            log.lines()
                .any(|line| line.contains("--command echo hook-body")),
            "{log}"
        );
        assert!(
            !log.contains("--command exit"),
            "exit must not be reported as a user command: {log}"
        );
        assert_eq!(
            log.lines()
                .filter(|line| line.starts_with("REPORT"))
                .count(),
            2,
            "only echo and the exit cleanup report: {log}"
        );

        let (code, log) = run_interactive_hook_shell("bash", rc, "exit 7\n", BASH_HOOK);
        assert_eq!(code, Some(7));
        assert!(log.contains("--exit 7"), "{log}");
        assert!(!log.contains("stale-history-command"), "{log}");
    }

    #[cfg(unix)]
    #[test]
    fn bash_hook_preserves_previous_exit_trap_under_errexit() {
        let rc = r#": > "@LOG@"
sivtr() { printf 'REPORT %s\n' "$*" >> "$HOOK_LOG"; }
trap 'printf "PREVIOUS_EXIT %s\n" "$?" >> "$HOOK_LOG"' EXIT
export SIVTR_PTY_PROXY=1
export SIVTR_PTY_PROXIED=1
PS1='$ '
HISTFILE="@HISTORY@"
source "@HOOK@"
set -e
"#;
        let (code, log) = run_interactive_hook_shell("bash", rc, "exit 7\n", BASH_HOOK);
        assert_eq!(
            code,
            Some(7),
            "the original exit code must be preserved: {log}"
        );
        assert_eq!(
            log.lines()
                .filter(|line| line.starts_with("PREVIOUS_EXIT 7"))
                .count(),
            1,
            "the previous EXIT trap must run once with the exit status: {log}"
        );
        assert_eq!(
            log.lines()
                .filter(|line| line.starts_with("REPORT"))
                .count(),
            1,
            "only the exit cleanup report runs once: {log}"
        );
        assert!(log.contains("--exit 7"), "{log}");
    }

    #[cfg(unix)]
    #[test]
    fn zsh_hook_reports_only_blocks_with_a_start() {
        if std::process::Command::new("zsh")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let rc = r#": > "@LOG@"
sivtr() { printf 'REPORT %s\n' "$*" >> "$HOOK_LOG"; }
export SIVTR_PTY_PROXY=1
export SIVTR_PTY_PROXIED=1
PS1='$ '
HISTFILE="@HISTORY@"
source "@HOOK@"
"#;
        let (code, log) =
            run_interactive_hook_shell("zsh", rc, "echo hook-body\n\nexit 0\n", ZSH_HOOK);
        assert_eq!(code, Some(0));
        assert!(
            !log.contains("stale-history-command"),
            "first prompt must not report seeded history: {log}"
        );
        assert!(
            log.lines()
                .any(|line| line.contains("--command echo hook-body")),
            "{log}"
        );
        assert!(!log.contains("--command exit"), "{log}");
    }

    #[cfg(unix)]
    #[test]
    fn zsh_hook_keeps_existing_exit_trap_and_closes_once() {
        if std::process::Command::new("zsh")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let rc = r#": > "@LOG@"
sivtr() { printf 'REPORT %s\n' "$*" >> "$HOOK_LOG"; }
trap 'printf "PREVIOUS_EXIT %s\n" "$?" >> "$HOOK_LOG"' EXIT
export SIVTR_PTY_PROXY=1
export SIVTR_PTY_PROXIED=1
PS1='$ '
HISTFILE="@HISTORY@"
source "@HOOK@"
"#;
        let (code, log) = run_interactive_hook_shell("zsh", rc, "exit 7\n", ZSH_HOOK);
        assert_eq!(code, Some(7));
        assert_eq!(
            log.lines()
                .filter(|line| line.starts_with("PREVIOUS_EXIT 7"))
                .count(),
            1,
            "the existing EXIT trap must still run once with status: {log}"
        );
        assert_eq!(
            log.lines()
                .filter(|line| line.starts_with("REPORT"))
                .count(),
            1,
            "sivtr cleanup must close the block once: {log}"
        );
        assert!(log.contains("--exit 7"), "{log}");
        assert!(!log.contains("--command exit"), "{log}");
    }

    #[test]
    fn nushell_hook_disables_native_markers() {
        // Nushell ships its own OSC 133 integration; ours is the capture
        // boundary, so the native one must be turned off to avoid a second set.
        assert!(NUSHELL_HOOK.contains("shell_integration.osc133 = false"));
        assert!(NUSHELL_HOOK.contains("hooks.pre_execution"));
        assert!(NUSHELL_HOOK.contains("hooks.pre_prompt"));
    }

    #[test]
    fn replaces_existing_bash_block() {
        let profile = format!("before\n{BASH_HOOK}\nafter\n");
        let updated =
            update_existing_hook(&profile, &BASH_SPEC).expect("bash hook should be detected");

        assert_eq!(updated, profile);
    }

    #[test]
    fn bash_hook_marks_the_command_start_without_ps0() {
        // The proxy sets SIVTR_TERMINAL_ID for the whole session; overwriting it
        // here would split one terminal across two session logs.
        assert!(BASH_HOOK.contains(r#"export SIVTR_TERMINAL_ID="${SIVTR_TERMINAL_ID:-$$}""#));
        // PS0 only exists from bash 4.4 and macOS ships 3.2, so the marker comes
        // from an armed DEBUG trap instead.
        assert!(!BASH_HOOK.contains("PS0="));
        assert!(BASH_HOOK.contains("trap '__sivtr_preexec' DEBUG"));
        assert!(BASH_HOOK.contains("printf '\\033]133;C\\033\\\\'"));
        // An already-installed pre-exec handler is chained, not replaced.
        assert!(BASH_HOOK.contains("trap -p DEBUG"));
        assert!(BASH_HOOK.contains(r#"eval "$__sivtr_previous_debug_action""#));
        // Armed by the prompt's last step, so only the user's line is marked.
        assert!(BASH_HOOK.contains("__sivtr_prompt_ready"));
        // `${PS1@P}` is gated on the same version that added PS0.
        assert!(BASH_HOOK.contains("BASH_VERSINFO[0] > 4"));
    }

    #[test]
    fn replaces_existing_zsh_block() {
        let profile = format!("before\n{ZSH_HOOK}\nafter\n");
        let updated =
            update_existing_hook(&profile, &ZSH_SPEC).expect("zsh hook should be detected");

        assert_eq!(updated, profile);
    }

    #[test]
    fn zsh_hook_preserves_the_session_id() {
        assert!(ZSH_HOOK.contains(r#"export SIVTR_TERMINAL_ID="${SIVTR_TERMINAL_ID:-$$}""#));
        assert!(ZSH_HOOK.contains("preexec_functions=(_sivtr_preexec"));
        assert!(ZSH_HOOK.contains("precmd_functions=(_sivtr_precmd"));
        // Existing EXIT traps stay installed; cleanup joins zsh's hook array.
        assert!(ZSH_HOOK.contains("zshexit_functions=(_sivtr_exit_cleanup"));
        assert!(!ZSH_HOOK.contains("trap '_sivtr_exit_cleanup' EXIT"));
    }

    #[test]
    fn replaces_existing_fish_block() {
        let profile = format!("before\n{FISH_HOOK}\nafter\n");
        let updated =
            update_existing_hook(&profile, &FISH_SPEC).expect("fish hook should be detected");

        assert_eq!(updated, profile);
    }

    #[test]
    fn fish_config_follows_xdg() {
        let home = Path::new("/home/user");
        assert_eq!(
            fish_config_in(Some(Path::new("/xdg")), home),
            Path::new("/xdg/fish/config.fish")
        );
        assert_eq!(
            fish_config_in(None, home),
            Path::new("/home/user/.config/fish/config.fish")
        );
    }

    #[test]
    fn fish_hook_uses_fish_events() {
        assert!(FISH_HOOK.contains(r"printf '\033]133;C\033\\\\'"));
        assert!(FISH_HOOK.contains("--on-event fish_preexec"));
        assert!(FISH_HOOK.contains("--on-event fish_postexec"));
        assert!(FISH_HOOK.contains("exec sivtr pty-proxy run fish"));
        assert!(FISH_HOOK.contains("status is-interactive"));
        assert!(FISH_HOOK.contains("status test-feature mark-prompt"));
        assert!(FISH_HOOK.contains(r#"test "$TERM" != dumb"#));
        assert!(FISH_HOOK.contains("pty-proxy report --no-marker"));
    }

    #[cfg(unix)]
    #[test]
    fn fish_hook_keeps_explicit_markers_on_dumb_terminals() {
        if std::process::Command::new("fish")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let native_marks = std::process::Command::new("fish")
            .args(["--no-config", "-c", "status test-feature mark-prompt"])
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false);
        let rc = r#": > "$HOOK_LOG"
function sivtr
    printf 'REPORT %s\n' (string join ' ' -- $argv) >> "$HOOK_LOG"
end
set -gx SIVTR_PTY_PROXY 1
set -gx SIVTR_PTY_PROXIED 1
source "$HOOK_FILE"
"#;
        let (code, log, stdout) = run_interactive_hook_shell_env(
            "fish",
            rc,
            "echo hook-body\nexit 0\n",
            FISH_HOOK,
            "dumb",
        );
        assert_eq!(code, Some(0), "{log}");
        let reports: Vec<&str> = log
            .lines()
            .filter(|line| line.starts_with("REPORT"))
            .collect();
        assert!(
            reports
                .iter()
                .any(|line| line.contains("--command echo hook-body")),
            "{log}"
        );
        assert!(
            reports.iter().all(|line| !line.contains("--no-marker")),
            "dumb terminal reports must write their own D marker: {log}"
        );
        assert!(
            stdout.contains("\x1b]133;C\x1b\\"),
            "dumb terminal must get explicit C: {stdout:?}"
        );
        // Fish before the mark-prompt feature query still emits its own
        // markers; newer fish suppress them on dumb terminals.
        if native_marks {
            assert!(
                !stdout.contains("\x1b]133;D"),
                "dumb fish must not emit native D: {stdout:?}"
            );
        }
        if !native_marks {
            return;
        }
        let (code, log, stdout) = run_interactive_hook_shell_env(
            "fish",
            rc,
            "echo hook-body\nexit 0\n",
            FISH_HOOK,
            "xterm-256color",
        );
        assert_eq!(code, Some(0), "{log}");
        let reports: Vec<&str> = log
            .lines()
            .filter(|line| line.starts_with("REPORT"))
            .collect();
        assert!(
            reports
                .iter()
                .any(|line| line.contains("--command echo hook-body")),
            "{log}"
        );
        assert!(
            reports.iter().all(|line| line.contains("--no-marker")),
            "native fish closes blocks itself: {log}"
        );
        assert!(
            !reports.iter().any(|line| line.contains("--exit")),
            "native fish reports only metadata at command start: {log}"
        );
        assert!(stdout.contains("133;C;"), "expected native C: {stdout:?}");
        assert!(stdout.contains("133;D;"), "expected native D: {stdout:?}");
        assert!(
            !stdout.contains("\x1b]133;C\x1b\\"),
            "hook must not add explicit C when fish marks natively: {stdout:?}"
        );
    }

    #[test]
    fn replaces_existing_nushell_block() {
        let profile = format!("before\n{NUSHELL_HOOK}\nafter\n");
        let updated =
            update_existing_hook(&profile, &NUSHELL_SPEC).expect("nushell hook should be detected");

        assert_eq!(updated, profile);
    }

    #[cfg(unix)]
    #[test]
    fn replaces_existing_tmux_block() {
        let profile = format!("before\n{TMUX_HOOK}\nafter\n");
        let updated =
            update_existing_hook(&profile, &TMUX_SPEC).expect("tmux hook should be detected");

        assert_eq!(updated, profile);
    }

    #[cfg(unix)]
    #[test]
    fn gnome_terminal_launcher_uses_project_cwd() {
        let command = build_terminal_launch_command("gnome-terminal");

        assert!(command.contains("gnome-terminal"));
        assert!(command.contains(
            "cd \"$PROJECT_CWD\"; exec \"$SIVTR_BIN\" hotkey-pick-agent --cwd \"$PROJECT_CWD\" --provider all"
        ));
    }

    #[cfg(unix)]
    #[test]
    fn shell_single_quote_escapes_single_quotes() {
        assert_eq!(shell_single_quote("/tmp/it's"), "/tmp/it'\"'\"'s");
    }

    #[cfg(unix)]
    #[test]
    fn linux_shortcut_script_exports_project_cwd() {
        let script = render_linux_shortcut_script(
            Path::new("/tmp/project"),
            Path::new("/tmp/bin/sivtr"),
            Some("xterm"),
        );

        assert!(script.contains("export PROJECT_CWD='/tmp/project'"));
        assert!(script.contains("export SIVTR_BIN='/tmp/bin/sivtr'"));
        assert!(script.contains(
            "cd \"$PROJECT_CWD\"; exec \"$SIVTR_BIN\" hotkey-pick-agent --cwd \"$PROJECT_CWD\" --provider all"
        ));
    }

    #[test]
    fn desktop_exec_quote_wraps_paths_with_spaces() {
        assert_eq!(
            desktop_exec_quote("/tmp/sivtr desktop/sivtr-pick-codex"),
            "\"/tmp/sivtr desktop/sivtr-pick-codex\""
        );
    }

    #[test]
    fn desktop_exec_quote_escapes_embedded_quotes_and_backslashes() {
        assert_eq!(
            desktop_exec_quote("/tmp/dir \\\"quoted\\\"/sivtr"),
            "\"/tmp/dir \\\\\\\"quoted\\\\\\\"/sivtr\""
        );
    }

    #[test]
    fn macos_shortcut_script_runs_picker_in_project_cwd() {
        let script =
            render_macos_shortcut_script(Path::new("/tmp/project"), Path::new("/tmp/bin/sivtr"));

        assert!(script.contains("export PROJECT_CWD='/tmp/project'"));
        assert!(script.contains("export SIVTR_BIN='/tmp/bin/sivtr'"));
        assert!(script.contains(
            "exec \"$SIVTR_BIN\" hotkey-pick-agent --cwd \"$PROJECT_CWD\" --provider all"
        ));
    }

    #[test]
    fn macos_shortcut_plist_uses_terminal_osascript_launcher() {
        let plist = render_macos_shortcut_plist(Path::new("/tmp/sivtr-pick-codex"));

        assert!(plist.contains(MACOS_SHORTCUT_LABEL));
        assert!(plist.contains("/usr/bin/osascript"));
        assert!(plist.contains("tell application \"Terminal\" to do script"));
        assert!(plist.contains("/tmp/sivtr-pick-codex"));
    }

    #[test]
    fn xml_escape_escapes_special_characters() {
        assert_eq!(xml_escape("a&b<c>d"), "a&amp;b&lt;c&gt;d");
    }

    #[cfg(unix)]
    #[test]
    fn command_exists_detects_programs_via_path_scan() {
        assert!(command_exists("sh"));
    }
}
