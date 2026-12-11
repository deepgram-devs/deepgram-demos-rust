# Voice Agent application requirements

Keep this file up-to-date whenever voice-agent functionality or user-facing behavior changes. Add, revise, or remove the relevant requirement in the same change as the implementation.

## Functional requirements

- The voice-agent application must expose its interactive terminal UI as the `tui` subcommand (`voice-agent tui`); do not reintroduce a `--tui` flag.
- The non-TUI Voice Agent CLI must accept `f` to send `ForceEndTurn` when configured for the Deepgram Flux V2 listen provider, and restore terminal input mode when the session ends.
- The optional `aec` Cargo feature is enabled by default. It must run AEC3 for both CLI and TUI sessions, keep microphone capture live during speaker playback by default, use the samples actually written to the output device as the render reference, and clear queued agent audio immediately on `UserStartedSpeaking`.
- Microphone capture remains live during playback by default; `--mic-mute` opts into muting it.
- AEC capture and render audio must be resampled and reblocked to 48 kHz mono 10 ms frames; only processed 24 kHz mono linear16 frames may be sent to Voice Agent. Missing, stale, discontinuous, invalid, or failed processing must fail closed to silence without raw microphone fallback.
- AEC playback queue saturation must not drop current-generation TTS chunks. Apply backpressure only on the playback dispatcher, never on the real-time device callback, and discard queued packets promptly when an interruption advances the playback generation.
- Repeated AEC playback-error diagnostics must be rate-limited to at most one log entry per second.
- On CLI shutdown, stop AEC capture and signal the AEC worker before dropping the outbound audio receiver; expected shutdown must not report the worker as failed.
- CLI shutdown must not poll a Tokio task `JoinHandle` again after its completion was consumed by `tokio::select!`.
- AEC delay estimation must be adaptive by default. `--aec-delay-ms` and `AEC_DELAY_MS` may set an initial delay from 0 through 500 ms.
- The standard CLI must surface received end-of-turn events, including `EndOfTurn` messages and `TurnInfo` messages whose `event` is `EndOfTurn`.
- When the Voice Agent server rejects Settings before `SettingsApplied`, the standard CLI must print pretty Settings JSON with credential values redacted; colorize JSON tokens when stderr is an interactive terminal and color is enabled.
- CLI logger records and multiline diagnostics printed while raw keyboard input is enabled must use terminal-safe line endings so lines begin at column zero.
- The voice-agent TUI must provide a searchable command palette that lists every available TUI function and displays the keyboard shortcut beside any command that has one. Shortcuts must be right-justified without colliding with command text.
- The voice-agent TUI must support Space as a connect/disconnect toggle, `?` help, and terminal restoration before exit.
- The bottom status bar must show the active listen model and TTS voice with concise human-readable labels.
- The voice-agent TUI must display both user transcription and agent response text from the Voice Agent connection, retain conversation history, and support toggling timestamps for all historical and future user/agent messages.
- Persist the timestamp-display setting in the Voice Agent YAML configuration and restore it when the TUI starts.
- Persist the verbose JSON logging setting in the Voice Agent YAML configuration and restore it when the TUI starts.
- Each newly established voice-agent connection must clear the conversation/message view and begin with a fresh history.
- The header connection status must always reflect the WebSocket state, including `Connection error` when a connection terminates because of an error.
- The voice-agent TUI must use distinct colors for user messages, agent messages, and client-side injected/control messages sent to the API.
- Clicking any message type in the conversation view must copy that message to the system clipboard. User and agent messages must also remain selectable, and the command palette must provide an action to copy the complete conversation.
- The voice-agent TUI must provide a separate command-palette action to copy only the current Deepgram `request_id` to the system clipboard, and must clear that ID when the connection ends.
- HTTP-to-WebSocket upgrade diagnostics must not be rendered in the TUI; they may be retained in diagnostic logging when enabled.
- The TUI must suppress rodio's `Dropping OutputStream` shutdown diagnostic so closing a connection does not print over the interface.
- AEC speaker-reference startup status may be logged by the standard CLI but must not print over the TUI.
- When the TUI is launched with `--verbose`, it must append connection and server errors to `voice-agent.log` in the current working directory.
- The Voice Agent CLI must support `--json-log <PATH>` to append sent and received JSON text messages to a file, prefixing each entry with a UTC 24-hour timestamp and direction while excluding binary audio frames; the option must also work with the `tui` subcommand.
- The voice-agent TUI must provide a full system-prompt editor with text insertion, deletion, cursor navigation, and forward/backward navigation controls, and must send the edited prompt through the supported Voice Agent update message.
- The system-prompt editor must support word-wise backward and forward movement using the terminal's control-arrow navigation (for example, `Ctrl+Left` and `Ctrl+Right`).
- The TUI must provide a separate historical-system-prompt selector and persist selected/edited prompts for reuse.
- The TUI must provide a command-palette selector for reusable configurations from the user's Deepgram project. Resolve the default project using `GET /v1/projects` and select the first returned project when no explicit project ID is configured; then list configurations with `GET /v1/projects/{project_id}/agents` and place the selected `agent_id` UUID in `Settings.agent` for the next connection.
- The reusable configuration picker must accept sequence-shaped, map-shaped, and singleton-object `agents` responses from the Deepgram API; for map-shaped entries, use the map key as `agent_id` when necessary.
- Persist TUI preferences as YAML at the platform-resolved Deepgram configuration path, using `$HOME/.config/deepgram/voice-agent.yml` on Unix-like systems and the equivalent per-user configuration directory on other platforms. Preserve unrelated YAML keys because other tools may use the same file.
- Persist historical prompts, the last TTS voice/model, and the complete listen transcription configuration in that YAML file, and apply those preferences to subsequent voice-agent connections.
- The voice-agent TUI must allow selecting every currently available Aura-2 and Flux TTS voice, selecting Flux or Aura-2 with the correct Voice Agent TTS API version, and must prompt for required fields before sending updates.
- TUI Settings must configure Deepgram speech with `agent.speak.provider.type: "deepgram"`, `version: "v2"` for Flux models, and `version: "v1"` for Aura models, following the Deepgram Voice Agent TTS specification.
- Never infer a Deepgram TTS family from an unrecognized model identifier. Reject unsupported providers and model families before sending Settings or `UpdateSpeak`.
- The voice-agent TUI must allow selecting Flux English STT, Flux Multilingual STT, or Nova-3 STT, choosing the listen language, and prompting for required fields before sending updates.
- `UpdateListen` messages must match the current Deepgram schema: use `listen.provider`, include `language` only for Nova V1, and include only Flux-supported EOT/keyterm/language-hint fields for Flux V2.
- Voice Agent client messages exposed by the TUI must use interactive fields rather than hard-coded values. Injection must prompt for message text; agent injection must also prompt for `default`, `queue`, or `interrupt` behavior. Update actions must prompt for or select their applicable fields. Fieldless controls may execute directly.
- The voice-agent TUI must provide verbose JSON logging as a command-palette toggle. When enabled, it must read `request_id` from Deepgram's `Welcome` message and write all client/server JSON messages to a new text file named `<request_id>.txt` in the system temporary directory, showing the path in the UI. If enabled mid-session, it must first write all previously retained JSON history before appending new messages.
- The JSON log location must appear as a warning-colored, clickable message in the message view. Clicking it must copy the fully qualified log-file path to the clipboard.
- When verbose JSON logging is enabled before a new Voice Agent connection, the log location must be the first message displayed in the newly cleared message view.
- The list of TTS voices can be filtered by the user
- Think Live must remain optional and, when enabled, configure `agent.think_live.provider` as Deepgram v1 alongside the reasoning LLM, with CLI options for its backchannel, presence-check, frustration, and restricted-term settings.
- Think Live sessions must show `conversational_behavior` labels, surface `FrustrationDetected` and `ThinkLiveUpdated`, and offer TUI controls to update the full Think Live provider block and request dynamic filler.
- Sample-function filler settings must serialize as the documented function fields and require both `--think-live` and `--enable-sample-functions`; `wait_a_few_seconds` provides a three-second asynchronous filler demo without blocking incoming server messages.

## Catalog maintenance

- Any voice-agent TTS selection list must include every currently available Aura-2 voice and every currently available Flux TTS voice. Maintain the catalog against Deepgram's [Aura voices documentation](https://developers.deepgram.com/docs/tts-models) and [Flux TTS voices documentation](https://developers.deepgram.com/docs/flux-tts/voices); do not ship abbreviated or featured-only lists.
- Do not include `aura-2-perseo-it`: it is not a valid Aura-2 voice despite its appearance in the published catalog.
