## Requests
- A question or plan the agent only showed and never asked is no longer a card that cannot be answered or closed; it is withdrawn when the turn ends, and a request you already answered no longer comes back as waiting. This covers Claude Code, Codex, OpenCode and ACP agents, on the Mac and on the iPhone.
- The close button of a question, permission or plan only declines that request and never stops the agent's turn; where an agent cannot decline without stopping, the button is hidden. ACP agents and OpenCode no longer end their step when you decline.
- "Always Deny" is its own choice and is never picked for a one-time denial.
- Codex: MCP forms with required fields can be filled in as questions, questions with the same text no longer overwrite each other, and early requests of subagents no longer wait forever. OpenCode: requests of subagents show and are answered in the subagent's session, also after resuming, and an answer that fails to send leaves the request answerable.

## iPhone
- Every answer is bound to exactly its request, so an old notification can no longer answer a newer request; the Mac confirms whether the answer reached the agent, and if not you get the card and your draft back with the reason. Voice answers wait for this confirmation too.
- Notifications of requests you answered elsewhere disappear, and a typed message answers a request only when exactly one is waiting.
- "The agent is done" comes only when the agent, its subagents and its background work have rested, not each time a subagent ends.

## Compaction
- While an agent compacts its context it counts as working on the Mac and the iPhone, messages you send wait until it ends, and the chat shows "Compacting the context…".

## Mac
- The "is done" notification waits 20 seconds after subagents or background work, so it no longer fires while Claude picks up their results.
