use clap::{Parser, Subcommand};

#[derive(Parser, Debug)]
pub struct AcpCommand {
    #[command(subcommand)]
    pub action: AcpAction,
}

#[derive(Subcommand, Debug)]
pub enum AcpAction {
    /// Run an ACP agent behind a recording proxy
    Proxy {
        /// Agent command and arguments, e.g. `npx -y @zed-industries/claude-code-acp`
        #[arg(trailing_var_arg = true, required = true, value_name = "COMMAND")]
        command: Vec<String>,
    },
}
