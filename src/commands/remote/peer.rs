use anyhow::{bail, Result};

use crate::cli::{PeerAction, PeerCommand};
use crate::output;
use crate::remote::ipc;
use crate::remote::protocol::{LocalRequest, LocalResponse};

use crate::remote::launch;

pub fn execute(command: PeerCommand) -> Result<()> {
    launch::ensure_running()?;
    match command.action {
        PeerAction::List => list(),
        PeerAction::Forget { peer } => forget(&peer),
    }
}

fn list() -> Result<()> {
    match ipc::call(LocalRequest::PeerList)? {
        LocalResponse::Peers(peers) => {
            if peers.is_empty() {
                output::plain("no peers known");
            }
            for peer in peers {
                output::detail(peer.name, peer.id);
            }
            Ok(())
        }
        response => bail!("Unexpected daemon response: {response:?}"),
    }
}

fn forget(peer: &str) -> Result<()> {
    match ipc::call(LocalRequest::PeerForget {
        peer: peer.to_string(),
    })? {
        LocalResponse::Peer(peer) => {
            output::success(format!("forgot peer `{}`", peer.name));
            Ok(())
        }
        response => bail!("Unexpected daemon response: {response:?}"),
    }
}
