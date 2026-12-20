- Stopping an agent on Linux also ends the helpers it started that left its process group (a tool's background daemon): they get
  two seconds, then they are ended with it (ADR-0079).
