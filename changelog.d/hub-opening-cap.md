- The hub refuses a flood of connections from one place: one address may have at most 32 connections still opening (an IPv6
  address counts by its /64), and the rest are closed at once. Your own machine and any address that signed in during the last
  24 hours are never held back, so a flood from elsewhere does not lock you out (K16).
