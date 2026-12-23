- `agora` run right after Agora's local service was killed now starts it again. For a moment the ended service could still answer or hold
  its place, so `agora` either said nothing and left nothing running, or said that the service did not start (t-13637).
