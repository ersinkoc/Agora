- Stopping a machine's node (`agora down`) in the minute after an update no longer leaves the new release unchecked. When it starts
  again, the update's start check finishes, and the previous program is put back if the new release still does not start (ADR-0019).
