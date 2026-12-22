- **Nothing of a job runs on after Agora is gone.** Stopping or updating Agora ends its running jobs with everything they started; if
  Agora was killed, its next start ends what is left. On Linux and macOS, a process that a job had put in a group of its own, or that
  ignored the request to end, kept running. (ADR-0197, t-12903)
