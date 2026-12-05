//! Opaque identifiers. Each is a distinct type so they cannot be mixed up.

macro_rules! id_type {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
    };
}

id_type!(/// A machine running a node.
    NodeId);
id_type!(/// A project's working copy on one node.
    CheckoutId);
id_type!(/// A git worktree created for an agent.
    WorktreeId);
id_type!(/// A running agent instance.
    AgentId);
id_type!(/// A PTY-backed terminal.
    TerminalId);
id_type!(/// A task on the shared board.
    TaskId);

/// One run of an agent: a start, a restart or a resume gets a new one (ADR-0153). Sixteen opaque bytes, as the node's ledger and the
/// protocol carry them, so one run has one value whatever writer holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RunId([u8; 16]);

impl RunId {
    pub fn new(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }
    /// A run id as the wire carries it: exactly 16 bytes, or none.
    pub fn from_slice(bytes: &[u8]) -> Option<Self> {
        <[u8; 16]>::try_from(bytes).ok().map(Self)
    }
    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::RunId;

    #[test]
    fn a_run_id_is_exactly_sixteen_bytes() {
        assert_eq!(RunId::from_slice(&[7; 16]), Some(RunId::new([7; 16])));
        assert_eq!(
            RunId::from_slice(&[7; 16]).map(|r| *r.as_bytes()),
            Some([7; 16])
        );
        for len in [0, 15, 17, 32] {
            assert_eq!(RunId::from_slice(&vec![7; len]), None, "{len}");
        }
    }
}
