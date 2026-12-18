//! ADR-0164 canonical device proof for a hub clipboard request.

use crate::v1::{clipboard_command::Operation, ClipboardCommand};

fn field(out: &mut Vec<u8>, value: &[u8]) -> Option<()> {
    out.extend_from_slice(&u32::try_from(value.len()).ok()?.to_be_bytes());
    out.extend_from_slice(value);
    Some(())
}

fn integer(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_be_bytes());
}

/// Bytes the device signs. The hub separately checks the active session, audience, freshness,
/// nonce, admitted size, registered key, and the person's clipboard membership.
pub fn signed_bytes(command: &ClipboardCommand) -> Option<Vec<u8>> {
    let proof = command.proof.as_ref()?;
    if proof.audience.len() != 32 || proof.nonce.len() != 16 || proof.device_id.is_empty() {
        return None;
    }

    let mut out = b"agora.clipboard.v1\0".to_vec();
    field(&mut out, &proof.audience)?;
    field(&mut out, proof.device_id.as_bytes())?;
    integer(&mut out, proof.issued_at_ms);
    field(&mut out, &proof.nonce)?;

    match command.operation.as_ref()? {
        Operation::Challenge(_) => return None,
        Operation::Enroll(enroll) => {
            out.push(2);
            field(&mut out, &enroll.encryption_public_key)?;
        }
        Operation::Approve(approve) => {
            out.push(3);
            field(&mut out, approve.device_id.as_bytes())?;
            field(&mut out, &approve.encryption_public_key)?;
        }
        Operation::Devices(_) => out.push(4),
        Operation::Put(put) => {
            out.push(5);
            field(&mut out, &put.item_id)?;
            integer(&mut out, put.expected_membership_revision);
            integer(&mut out, put.expected_clear_generation);
            field(&mut out, &put.sealed_preview)?;
            field(&mut out, &put.sealed_body)?;
            let mut recipients = put.recipients.iter().collect::<Vec<_>>();
            recipients.sort_unstable_by(|a, b| a.device_id.cmp(&b.device_id));
            if recipients
                .windows(2)
                .any(|pair| pair[0].device_id == pair[1].device_id)
            {
                return None;
            }
            out.extend_from_slice(&u32::try_from(recipients.len()).ok()?.to_be_bytes());
            for recipient in recipients {
                field(&mut out, recipient.device_id.as_bytes())?;
                field(&mut out, &recipient.sealed_key)?;
            }
        }
        Operation::List(_) => out.push(6),
        Operation::Take(take) => {
            out.push(7);
            field(&mut out, &take.item_id)?;
        }
        Operation::Clear(_) => out.push(8),
        Operation::Revoke(revoke) => {
            out.push(9);
            field(&mut out, revoke.device_id.as_bytes())?;
        }
        // ADR-0164 Amendment B.
        Operation::Remove(remove) => {
            out.push(11);
            field(&mut out, &remove.item_id)?;
        }
    }
    Some(out)
}
