//! `ssh.*`: remote machines over the person's own SSH (ADR 0016,
//! `docs/specs/ssh-remotes.md`). The service keeps hosts and pins; the core
//! checks every value first, because a destination and a daemon path end up
//! on an `ssh` command line and in the remote machine's shell.

use crate::Core;
use crate::protocol::ssh::{SshEvent, SshRequest, SshResponse};
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
pub use ovra_services::ssh::*;

#[cfg(test)]
mod tests;

pub(crate) async fn handle(core: &Core, request: SshRequest) -> Result<Response, ProtocolError> {
    let ssh = core.ssh();
    let changed = |core: &Core| -> Result<(), ProtocolError> {
        core.emit(SshEvent::Changed(core.ssh().list()?));
        Ok(())
    };
    Ok(match request {
        SshRequest::List => Response::Ssh(SshResponse::Hosts(ssh.list()?)),
        SshRequest::Prepare { destination } => {
            let destination = Destination::parse(&destination)?;
            Response::Ssh(SshResponse::Prepared(ssh.prepare(&destination).await?))
        }
        SshRequest::Add(new) => {
            let name = MachineName::parse(&new.name)?;
            let destination = Destination::parse(&new.destination)?;
            let daemon = DaemonPath::parse(new.daemon.as_deref())?;
            if !fingerprints_ok(&new.fingerprints) {
                return Err(invalid("pin the keys that were shown for this machine"));
            }
            let host = ssh
                .add(&name, &destination, &daemon, &new.fingerprints)
                .await?;
            changed(core)?;
            Response::Ssh(SshResponse::Host(host))
        }
        SshRequest::Remove { id } => {
            ssh.remove(&HostId::parse(&id)?)?;
            changed(core)?;
            Response::Ok(OkResponse::Ok)
        }
        SshRequest::Rename { id, name } => {
            let host = ssh.rename(&HostId::parse(&id)?, &MachineName::parse(&name)?)?;
            changed(core)?;
            Response::Ssh(SshResponse::Host(host))
        }
    })
}

fn invalid(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, message)
}
