- A machine can require that a single approval names what you read: with `approvals.signed_detail = required` in its policy it takes
  a single Allow or Deny only when the signature covers the request's action and words (`agora-approval-v2`), so a hub that shows
  other words makes the answer fail and the request stays waiting (ADR-0028 Amendment A).
