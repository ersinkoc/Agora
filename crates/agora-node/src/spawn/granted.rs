//! ADR-0170 (t-5861 step 2b-2): the owner's start grants as the hub carries them to this machine: `StartGrantSet` takes one (signed by
//! one of the owner's devices this machine trusts, its id spent once), `StartGrantEnd` ends one, `GrantList` lists them with what they
//! used, and `StartedAgentsStop` finds what "Stop the agents started by agents" stops. Each is answered only where the hub's commands
//! enter (`uplink_client`), never on the local socket.

use std::sync::Arc;

use agora_core::AgentId;
use agora_protocol::v1;
use agora_protocol::{Error, ErrorCode};

use super::{Granting, Spawner};

impl Spawner {
    /// The grants, or `protocol.capability_missing` when this node keeps none (it does not offer `agent.start_grant.v1`).
    fn granting_here(&self) -> Result<&Granting, Error> {
        self.granting.as_ref().ok_or_else(|| {
            Error::new(ErrorCode::ProtocolCapabilityMissing).with(
                "capability",
                agora_protocol::handshake::AGENT_START_GRANT_V1,
            )
        })
    }

    /// `StartGrantSet`: takes the owner's grant for its project on this machine, replacing the one there was, and answers it with what
    /// it has used (nothing yet: a new grant's counts start at zero, and agents an earlier grant started are not its).
    pub fn start_grant_set(
        &self,
        g: v1::StartGrant,
        now_ms: u64,
    ) -> Result<v1::StartGrantInfo, Error> {
        let granting = self.granting_here()?;
        let (project, grant_id) = (g.project_id.clone(), g.grant_id.clone());
        let owner = Arc::clone(&granting.owner);
        let verify = move |gr: &v1::StartGrant, at: u64| {
            owner.owner_signed(
                &gr.signer_device_id,
                &agora_protocol::start_grant::message_of(gr),
                &gr.signature,
                at,
            )
        };
        let spender = Arc::clone(&granting.owner);
        let spend = move |gr: &v1::StartGrant, at: u64| spender.spend_start_grant(gr, at);
        // Lock order: grants, then the supervisor (as a granted start takes them).
        let mut grants = granting.grants.lock().unwrap_or_else(|e| e.into_inner());
        grants.set(g, now_ms, &verify, &spend)?;
        crate::log_line!("start grants: set for {project} ({grant_id})");
        let sup = self.sup();
        grants
            .infos(now_ms, |id| {
                u32::try_from(sup.started_under(id).len()).unwrap_or(u32::MAX)
            })
            .into_iter()
            .find(|i| i.grant.as_ref().is_some_and(|k| k.grant_id == grant_id))
            .ok_or_else(|| Error::new(ErrorCode::Internal).with("incident_id", "start-grant-info"))
    }

    /// `StartGrantEnd`: ends the project's grant on this machine (only narrows; the agents it started keep running). Ending one that
    /// is not there is no error: the end the owner asked for holds.
    pub fn start_grant_end(&self, project_id: &str) -> Result<(), Error> {
        let granting = self.granting_here()?;
        let ended = granting
            .grants
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .end(project_id)?;
        if ended {
            crate::log_line!("start grants: ended for {project_id}");
        }
        Ok(())
    }

    /// The grants for `GrantList`, each with the agents it started that still run (and theirs) and its starts in the last hour.
    pub fn start_grant_infos(&self, now_ms: u64) -> Vec<v1::StartGrantInfo> {
        let Ok(granting) = self.granting_here() else {
            return Vec::new();
        };
        let grants = granting.grants.lock().unwrap_or_else(|e| e.into_inner());
        let sup = self.sup();
        grants.infos(now_ms, |id| {
            u32::try_from(sup.started_under(id).len()).unwrap_or(u32::MAX)
        })
    }

    /// `StartedAgentsStop`: the running agents a start grant of `project_id` started here, in force or ended, and the agents they
    /// started, in start order (each stopped with its helpers by the caller).
    pub fn started_for_project(&self, project_id: &str) -> Result<Vec<AgentId>, Error> {
        self.granting_here()?;
        Ok(self.sup().started_for_project(project_id))
    }
}
