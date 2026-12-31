# Terminal feature

Reserved for the user's own terminals, which the daemon serves as `terminal.*` ([protocol](../../../../../protocol/commands/terminal.md)). They are normal shells and are not sandboxed, so only something the user does opens one or writes to one. What an agent runs goes through the security broker (`tool.*`) and never through here.
