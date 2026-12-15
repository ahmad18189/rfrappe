---
name: debate
description: Run a structured debate between the frappe-expert and rust-developer personas and record the decision. Use before deciding anything on the Python/Rust boundary (who owns a behaviour, how a reference quirk is reproduced, driver or process-model choices), when the two concerns pull in different directions, or when the user asks the personas to discuss something.
---

# Debate

Subagents cannot message each other directly. You relay: each round, give each side the other's
latest position verbatim and ask for a reply.

1. **Frame.** Write the question in one sentence, the SRS requirement IDs it touches, and the
   options already on the table. Give both agents the same framing.
2. **Opening (parallel).** Spawn `frappe-expert` and `rust-developer` in one message. Ask each for:
   position, evidence (source lines or measurements), what would change their mind.
3. **Rebuttal.** Send each agent the other's opening with SendMessage (keep their context; do not
   respawn). Ask them to concede what is right, attack what is wrong, and propose a design both
   could accept. Repeat for at most three rounds, and stop early once they agree.
4. **Check.** Any claim about reference behaviour without a `repo:path:line` citation is unverified:
   have the frappe-expert read the source, or mark it open. Do not let agreement stand in for evidence.
5. **Decide.** If they agree and the evidence holds, adopt it. If they still disagree, summarise
   both positions with the trade-off and ask the user; do not pick silently.
6. **Record.** Write `docs/decisions/NNNN-short-title.md`: question, requirement IDs, decision,
   evidence, rejected alternatives with the reason, and what would reopen it.

Skip the debate for work that sits entirely on one side and changes nothing the other can observe.
