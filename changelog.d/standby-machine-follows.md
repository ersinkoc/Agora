- With a standby machine, the owner's machines page now says how it follows ("Standby machine: up to date / behind since … / not
  connected") and warns when no standby machine is up to date. Security changes (a revoked device or machine, a plugin's grant taken
  back, an approval decision) are confirmed only once the standby holds them, and a machine's activity is acknowledged only once the
  standby holds it, so a takeover from the standby loses none of them (ADR-0086 step 4).
