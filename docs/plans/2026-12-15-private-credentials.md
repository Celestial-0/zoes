# Private credentials in a Zoes chat

A local desktop with browser control and a matching pocketd are required. The chat has to be visible. Private requests use the same owner-only socket as the agent browser. Phones, linked hosts and cloud sessions cannot answer the card.

## User flow

1. Ask an agent to complete a task. When the agent needs a password, token or authentication code, it calls `request_secret` with a short label, a reason and exactly one destination.
2. The private card replaces the composer for up to 45 seconds. The user checks the destination, enters one masked line (up to 1,024 UTF-8 bytes) and authorizes the action or cancels it. An expired card stays in place until dismissed so continued typing cannot become a chat draft.
3. The agent receives a random `secretRef` and a 60-second lifetime. It calls `use_secret` with that reference alone. The user can revoke an unused reference. Taking it consumes it before attempting delivery, including when delivery fails.
4. The tool returns status only. On failure the agent must respect a cancellation and must never ask for the value in chat.

The value stays in the local desktop until it goes to the approved recipient. The desktop uses a fresh masked input separate from the draft and clears its retained buffer on drop. Zoes sends no credential through the socket, tool result, transcript or model handoff. Labels, reasons, destinations, the short-lived reference and status can appear in tool history. Keep every argument free of sensitive data. Grant rotation, a session reset, a change of model or provider, and loss of the desktop connection invalidate unused approvals. Dispatching the approved program or submitting the field write to the browser is the point of no return. Disconnecting or stopping control cannot recall an action already dispatched. During a fill, agent reads and actions are blocked until the tab is released.

## Delivery

- **Local command** — In a Full access session, supply `command` as an array starting with an absolute executable path and followed by literal arguments. Windows requires an executable ending in .exe. The card shows the array and working directory. The desktop runs the program as the local user, writes a single line to standard input, discards both output streams and waits up to ten seconds. Only approve a trusted program, including its arguments, scripts and working directory. Zoes cannot control how that program stores or transmits input.
- **Browser** — Open the dedicated tab, stop recording, and use a fresh `fieldRef` from `browser_snapshot`. Use a visible password input or a text, telephone or number input with `autocomplete="one-time-code"`. Zoes checks the live tab, origin, field type and reference at delivery. Only HTTPS and local test origins are supported. The site receives the value and can read it. The agent relinquishes control of the tab before receiving the result. The user finishes sign-in. A fresh browser session starts in a different private tab.

The desktop, operating system and destination are in the trust boundary. Clipboard managers, screen recorders, process memory inspection and the destination's own storage are outside this feature. Never paste the value into the chat composer.

## Verification using synthetic data

- Run `go test -race ./internal/mcp ./internal/browser` from `packages/pocketd` for destination validation, fixed replies, scope changes, interruption and routing.
- Run `cargo test -p agents credential::` from `packages/desktop` for single-use consumption, expiry, session changes and stdin delivery. Run the browser control example in the agent browser test plan for stale references, wrong origins, ordinary inputs, passwords and codes.
- In a visible local chat, request a test delivery to a program that reads a line, echoes it and exits. Confirm that only the reference and success status return. Retry the same reference and expect rejection. Repeat with Cancel and Revoke. Search the test profile and logs for the synthetic value.
- Repeat with a local sign-in page. Verify the credential reaches the intended field, the tab remains usable by the user and a subsequent console read or screenshot by the agent fails.
