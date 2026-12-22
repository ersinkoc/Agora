- **On a Mac, a heavy job that passes its memory limit is ended.** Agora now reads the job's memory twice a second and ends it, with all it
  started, over its class's limit (`jobs.memory.*`); before, such a job ran with no limit at all. (ADR-0197, t-12690)
