---
id: mtyu.48
title: Make the manager's command line fit for scripts and agents
status: open
priority: P1
created: "2027-01-01T16:41:30.646941299Z"
updated: "2027-01-01T16:41:30.646941299Z"
tags:
  - manager
  - site
depends_on:
  - mtyu.sh
---

## Summary
The command line is the interface for automation and for an agent. Its results can be read by a program, it never waits for a person who is not there, and it fails when it cannot connect to the car. The commands that later tasks add follow the same rules. There is no MCP server.

## Component
`apps/manager-cli`, `apps/AGENTS.md`, the `manager` wiki page.

## Acceptance criteria
- [ ] `--json` on every command gives one JSON document on stdout, also for an error. Progress and questions go to stderr with and without it.
- [ ] The exit codes are 0 for success, 1 for a failure, 2 for wrong arguments, 3 when it cannot connect to the car and 4 when a confirmation is missing.
- [ ] It cannot connect when there is no interface, when another program has the interface, or when no ECU that the command needs answers. The message says which. It does not wait for an interface to appear.
- [ ] `flash` still waits for the node for the time of `--wait`, because a node is rescued by switching it on while the command runs. It ends with code 3 if the node never answers.
- [ ] A command that changes an ECU says what it will change and asks. `--yes` answers for the user. Without `--yes` and without a terminal it changes nothing and ends with code 4.
- [ ] `--simulate` runs a command against the simulated ECUs. The output says so, in the JSON too.
- [ ] `apps/AGENTS.md` has these rules, and that `--simulate` is the way for an agent to try a command. An agent uses the real interface only when the user asks for it.
- [ ] Tests that run the program with `--simulate`: the JSON of a success and of an error, a missing confirmation, and a run with `--yes`.

## Implementation notes
- The structs of the JSON output belong to the command line, so that a change in the core does not change the output by accident.
- Every run with `--simulate` starts from the same simulated car.

## Verification
`just host ci`, `just site build`.

## Not verifiable here
An interface that is in use by the window. `mtyu.q7` covers it.
