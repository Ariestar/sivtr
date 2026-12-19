//! Library + CLI entry used by the `sivtr` binary, tests, and benches.

#![allow(private_interfaces)]
#![allow(private_bounds)]

pub mod app;
pub mod cli;
pub mod commands;
pub mod mcp;
pub mod origins;
pub mod output;
pub mod pane;
pub mod pty;
pub mod remote;
mod studio_replica;
mod studio_share;
pub mod thread_api;
pub mod tui;

#[cfg(test)]
pub mod test_fixtures;

use anyhow::{Context, Result};
use clap::Parser;
use cli::{
    Commands, CopyCommand, CopyFlagArgs, CopyInvocation, CopySubcommand, DiffArgs,
    HotkeyPickAgentArgs, HotkeyServeArgs,
};
use commands::memory::copy::{plan_from_cli, CopyFilters, Projection};
use commands::memory::diff::{DiffRequest, DiffTextMode};
use std::io::IsTerminal;
use tui::workspace::WorkspaceFocus;

use sivtr_core::agents::AgentProvider;
use std::process::ExitCode;

/// Binary entry — keeps `main.rs` a one-liner so benches can depend on the lib.
pub fn cli_main() -> ExitCode {
    output::install_diagnostics_listener();
    tui::panic::install();
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if commands::browse::is_pick_cancelled(&error) => ExitCode::SUCCESS,
        Err(error) => {
            output::error(format!("{error:#}"));
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let cli = cli::parse();
    output::set_color_choice(cli.color.into());
    let select_remotes = cli.all;

    match cli.command {
        Some(Commands::Run { command, args }) => {
            commands::terminal::run::execute(&command, &args)?;
        }
        Some(Commands::Pipe) => {
            commands::terminal::pipe::execute()?;
        }
        Some(Commands::Import(command)) => match command.action {
            cli::ImportAction::Sessions(args) => commands::system::import::execute(&args)?,
            cli::ImportAction::Archive(args) => commands::system::import::execute_archive(&args)?,
            cli::ImportAction::History(args) => commands::system::import::execute_history(&args)?,
        },
        Some(Commands::Search(args)) => {
            app::memory::search::execute(&args)?;
        }
        Some(Commands::Eval(args)) => {
            commands::memory::eval::execute(&args)?;
        }
        Some(Commands::Embed(args)) => {
            app::memory::semantic::execute_embed(&args)?;
        }
        Some(Commands::Filter(args)) => {
            app::memory::filter::execute(&args)?;
        }
        Some(Commands::Var(command)) => {
            commands::memory::var::execute(&command)?;
        }
        Some(Commands::Nav(args)) => {
            commands::memory::nav::execute(&args)?;
        }
        Some(Commands::Zoom(args)) => {
            app::memory::zoom::execute(&args)?;
        }
        Some(Commands::Work(cmd)) => {
            commands::memory::work::execute(&cmd)?;
        }
        Some(Commands::Workspace(cmd)) => {
            commands::remote::workspace::execute(cmd)?;
        }
        Some(Commands::Show(args)) => {
            app::memory::show::execute(&args)?;
        }
        Some(Commands::Mcp(cmd)) => {
            commands::system::mcp::execute(cmd)?;
        }
        Some(Commands::Serve(args)) => {
            commands::remote::serve::execute(&args)?;
        }
        Some(Commands::Peer(cmd)) => {
            commands::remote::peer::execute(cmd)?;
        }
        Some(Commands::Remote(cmd)) => {
            commands::remote::execute(cmd)?;
        }
        Some(Commands::Group(cmd)) => {
            commands::remote::group::execute(cmd)?;
        }
        Some(Commands::Acp(cmd)) => {
            commands::system::acp::execute(cmd)?;
        }
        Some(Commands::Origin(cmd)) => {
            commands::remote::origin::execute(cmd)?;
        }
        Some(Commands::Hotkey(cmd)) => {
            commands::system::hotkey::execute(cmd)?;
        }
        Some(Commands::Usage(command)) => {
            commands::system::usage::execute(&command)?;
        }
        Some(Commands::Stats(args)) => {
            commands::system::stats::execute(&args)?;
        }
        Some(Commands::Storage(command)) => {
            commands::system::storage::execute(&command)?;
        }
        Some(Commands::Sync(command)) => {
            commands::system::cloud::execute_sync(&command)?;
        }
        Some(Commands::Share(command)) => {
            commands::system::cloud::execute_share(&command)?;
        }
        Some(Commands::Thread(command)) => {
            commands::system::thread::execute(command)?;
        }
        Some(Commands::Studio {
            operation,
            target,
            name,
            expected,
            confirm,
            preview,
            expires,
            no_attachments,
            file,
        }) => {
            let request: serde_json::Value = if let Some(op) = operation {
                let mut request = serde_json::json!({"op":op});
                if let Some(value) = target {
                    let key = match op.as_str() {
                        "capture" => "source",
                        "history" | "undo" | "redo" => "name",
                        "restore" => "checkpoint",
                        _ => "revision",
                    };
                    anyhow::ensure!(key != "name" || name.is_none(), "view name supplied twice");
                    request[key] = value.into();
                }
                if let Some(name) = name {
                    request["name"] = name.into();
                }
                if let Some(expected) = expected {
                    request["expected"] = expected.into();
                }
                if op == "share_snapshot" {
                    if confirm {
                        request["confirm"] = true.into();
                    }
                    if let Some(preview) = preview {
                        request["preview"] = preview.into();
                    }
                    if let Some(expires) = expires {
                        request["expires"] = expires.into();
                    }
                    if no_attachments {
                        request["include_attachments"] = false.into();
                    }
                } else {
                    anyhow::ensure!(
                        !confirm && preview.is_none() && expires.is_none() && !no_attachments,
                        "--confirm, --preview, --expires, and --no-attachments are only valid for `sivtr studio share_snapshot`"
                    );
                }
                request
            } else if let Some(file) = file {
                serde_json::from_reader(std::io::BufReader::new(
                    std::fs::File::open(file).context("open studio request")?,
                ))
                .context("parse studio request file")?
            } else {
                anyhow::ensure!(
                    !std::io::stdin().is_terminal(),
                    "provide a studio operation, --file, or a JSON request on stdin"
                );
                serde_json::from_reader(std::io::stdin().lock())
                    .context("parse studio request from stdin")?
            };
            let conn = sivtr_core::archive::open()?;
            let result = match request["op"].as_str() {
                Some("share_snapshot") => studio_share::execute(&conn, request)?,
                Some(op) if op.starts_with("replica_") || op.starts_with("drive_") => {
                    studio_replica::execute(&conn, request)?
                }
                _ => sivtr_core::studio::execute(&conn, request)?,
            };
            println!("{}", serde_json::to_string(&result)?);
        }
        Some(Commands::Session(command)) => {
            commands::system::session::execute(&command)?;
        }
        Some(Commands::Export(command)) => {
            commands::system::export::execute(&command)?;
        }
        Some(Commands::Quality(command)) => {
            commands::system::quality::execute(&command)?;
        }
        Some(Commands::Audit(args)) => {
            commands::system::audit::execute(&args)?;
        }
        Some(Commands::Config(cfg_cmd)) => {
            commands::system::config::execute(cfg_cmd)?;
        }
        Some(Commands::Doctor(args)) => {
            commands::system::doctor::execute(args)?;
        }
        Some(Commands::Update) => commands::system::update::execute()?,
        Some(Commands::Setup) => {
            commands::system::setup::execute()?;
        }
        Some(Commands::Init { target }) => {
            commands::terminal::init::execute(&target)?;
        }
        Some(Commands::Copy(cmd)) => run_copy_command(*cmd)?,
        Some(Commands::Diff(args)) => {
            run_diff(&args)?;
        }
        Some(Commands::Version(args)) => {
            commands::system::version::execute(args.verbose)?;
        }
        Some(Commands::Clear(args)) => {
            commands::terminal::clear::execute(args.all)?;
        }
        Some(Commands::PtyProxy(command)) => {
            commands::terminal::pty_proxy::execute(&command.action)?;
        }
        Some(Commands::HotkeyServe(args)) => {
            run_hotkey_serve(&args)?;
        }
        Some(Commands::HotkeyPickAgent(args)) => {
            run_hotkey_pick_agent(&args)?;
        }
        Some(Commands::ServeDaemon) => {
            remote::daemon::run()?;
        }
        None => {
            if !std::io::stdin().is_terminal() {
                commands::terminal::pipe::execute()?;
            } else {
                run_workspace(select_remotes)?;
            }
        }
    }

    Ok(())
}

fn run_workspace(select_remotes: bool) -> Result<()> {
    let providers = AgentProvider::all()
        .iter()
        .map(|spec| spec.provider.clone())
        .collect::<Vec<_>>();
    commands::finish_picker(
        commands::browse::run(&providers, select_remotes, WorkspaceFocus::Sessions)
            .context("工作区选择器失败")?,
        false,
        None,
        None,
        false,
    )
}

fn run_copy_command(cmd: CopyCommand) -> Result<()> {
    match cmd.mode {
        Some(CopySubcommand::In(inv)) => run_copy_invocation(Projection::Input, &inv),
        Some(CopySubcommand::Out(inv)) => run_copy_invocation(Projection::Output, &inv),
        Some(CopySubcommand::Cmd(inv)) => run_copy_invocation(Projection::Command, &inv),
        Some(CopySubcommand::External(tokens)) => {
            let (free, trailing) = split_external_tokens(&tokens)?;
            let flags = merge_copy_flags(&cmd.flags, &trailing);
            run_copy_tokens(Projection::Both, &free, &flags)
        }
        None => run_copy_tokens(Projection::Both, &[], &cmd.flags),
    }
}

fn run_copy_invocation(projection: Projection, inv: &CopyInvocation) -> Result<()> {
    run_copy_tokens(projection, &inv.tokens, &inv.flags)
}

fn run_copy_tokens(projection: Projection, tokens: &[String], flags: &CopyFlagArgs) -> Result<()> {
    let plan = plan_from_cli(projection, tokens, flags.pick, filters_from_flags(flags))
        .map_err(|message| anyhow::anyhow!(message))?;
    commands::memory::copy::execute(plan)
}

fn filters_from_flags(flags: &CopyFlagArgs) -> CopyFilters {
    CopyFilters {
        print: flags.print,
        ansi: flags.ansi,
        regex: flags.regex.clone(),
        lines: flags.lines.clone(),
        prompt: flags.prompt.clone(),
        cwd: None,
    }
}

fn merge_copy_flags(parent: &CopyFlagArgs, trailing: &CopyFlagArgs) -> CopyFlagArgs {
    CopyFlagArgs {
        ansi: parent.ansi || trailing.ansi,
        pick: parent.pick || trailing.pick,
        print: parent.print || trailing.print,
        regex: trailing.regex.clone().or_else(|| parent.regex.clone()),
        lines: trailing.lines.clone().or_else(|| parent.lines.clone()),
        prompt: trailing.prompt.clone().or_else(|| parent.prompt.clone()),
    }
}

fn split_external_tokens(tokens: &[String]) -> Result<(Vec<String>, CopyFlagArgs)> {
    let flag_start = tokens
        .iter()
        .position(|t| t.starts_with('-'))
        .unwrap_or(tokens.len());
    let free = tokens[..flag_start].to_vec();
    let flag_tokens = &tokens[flag_start..];
    let flags = if flag_tokens.is_empty() {
        CopyFlagArgs::default()
    } else {
        CopyFlagArgs::try_parse_from(flag_tokens).unwrap_or_else(|error| error.exit())
    };
    if free.len() > 2 {
        anyhow::bail!("too many arguments; expected `copy [address] [dialogues]`");
    }
    Ok((free, flags))
}

fn run_diff(args: &DiffArgs) -> Result<()> {
    let mode = if args.block {
        DiffTextMode::Block
    } else if args.input {
        DiffTextMode::Input
    } else if args.cmd {
        DiffTextMode::Command
    } else {
        DiffTextMode::Output
    };

    commands::memory::diff::execute(DiffRequest {
        left_selector: &args.left,
        right_selector: &args.right,
        mode,
        side_by_side: args.side_by_side,
    })
}

fn run_hotkey_serve(args: &HotkeyServeArgs) -> Result<()> {
    commands::system::hotkey::serve(args)
}

fn run_hotkey_pick_agent(args: &HotkeyPickAgentArgs) -> Result<()> {
    commands::system::hotkey::pick_agent(args)
}
