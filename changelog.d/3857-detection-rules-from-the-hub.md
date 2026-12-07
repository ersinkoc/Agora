- A machine that opted in to detection-rule updates (`manifests.updates = on`) now gets the newest signed detection-rule list from
  its hub, checked once a day, without a new program: the hub offers the list that `agora hub releases add` kept, and the machine
  checks it under its own release key as before (ADR-0117).
