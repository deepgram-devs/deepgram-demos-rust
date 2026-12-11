# Changelog

## Unreleased

### Added
- Added the asynchronous `wait_a_few_seconds` sample function to demonstrate Think Live filler during a three-second wait.

### Changed
- Replaced the inverted microphone-muting opt-in with `--mic-mute`; microphone muting remains off by default.

## [0.1.7] - 2026-11-17

### Added
- Added optional Deepgram Think Live settings alongside the reasoning LLM, including CLI options for backchannel sensitivity, presence checks, frustration events, and restricted terms.
- Added Think Live support for sample-function initial and follow-up fillers, plus TUI actions for `UpdateThink_Live` and on-demand dynamic filler.
- Displayed Think Live conversation behavior labels and handled `FrustrationDetected` and `ThinkLiveUpdated` events in the CLI and TUI.

### Fixed
- Prevented transient AEC speaker-queue saturation from dropping TTS chunks; the playback dispatcher waits off the audio callback thread and discards packets when a newer interruption generation arrives.
- Rate-limited repeated AEC playback error messages to at most one per second.
- Stopped the AEC worker before closing the outbound audio receiver during CLI shutdown, avoiding a false worker-failure error on Ctrl+C.
- Avoided polling a completed Tokio task handle a second time during CLI shutdown.
- Kept the AEC speaker-reference startup status out of the TUI while retaining it in standard CLI logs.

### Security
- Updated locked `openssl`, `rustix`, and Windows `clipboard-win` to patched/non-yanked releases for the Voice Agent dependency graph.

## [0.1.6] - 2026-11-05

### Added
- Enabled the `aec` Cargo feature by default, using AEC3 for the standard CLI and TUI, with adaptive delay by default and an optional `--aec-delay-ms`/`AEC_DELAY_MS` estimate.
- Added full-duplex echo cancellation using speaker samples written to the output device as the reference, with fail-closed silence handling for discontinuities and processing failures.

### Fixed
- Stop queued agent audio as soon as Deepgram reports `UserStartedSpeaking`, in both the CLI and TUI.

### Changed
- AEC builds keep microphone capture active during playback and stream only processed 24 kHz mono linear16 audio.
- Set `--no-mic-mute` to true by default; `--no-mic-mute=false` opts into playback muting.
- Added the pinned, optional `aec3` 0.4.0 dependency with default features disabled.

## [0.1.5] - 2026-11-02

### Added
- Added an `f` keyboard shortcut to send `ForceEndTurn` from non-TUI CLI sessions configured for Deepgram Flux V2.
- Added info-level handling for received `EndOfTurn` and Flux `TurnInfo` end-of-turn events in standard CLI sessions.
- Print pretty, colorized Settings JSON when the Voice Agent server rejects initial settings in an interactive terminal.

### Fixed
- Fixed CLI terminal indentation by using carriage-return/newline log endings while raw keyboard input is active; Settings JSON stays pretty-printed and aligned too.

### Changed
- Updated compatible releases of arboard, bytes, clap, env_logger, log, serde, serde_json, tokio, and the TLS stack.
- Replaced the unmaintained `dotenv` crate with `dotenvy`.
- Replaced deprecated `serde_yaml` and unmaintained `unsafe-libyaml` with `noyalib`'s pure-Rust YAML parser.

## [0.1.4] - 2026-10-07

### Added
- Added `--json-log <PATH>` to append UTC-timestamped sent and received Voice Agent JSON messages while excluding binary audio frames.
- Accepted singleton-object reusable configuration list responses in addition to array and map forms.
- Made every conversation message type clickable to copy it to the clipboard.
- Accepted both array- and map-shaped Deepgram reusable configuration list responses.
- Added `voice-agent.log` error logging for TUI sessions launched with `--verbose`.
- Defaulted reusable configuration listing to the first project returned by Deepgram's List Projects API.
- Added a TUI command-palette selector for Deepgram reusable agent configurations.
- Removed the invalid `aura-2-perseo-it` entry from the TUI voice selector.
- Displayed the verbose JSON log path as the first message after establishing a new connection.
- Rejected unrecognized Deepgram TTS model families instead of implicitly treating them as Aura V1.
- Made the JSON log location warning-colored and clickable to copy its full path to the clipboard.
- Updated the TUI header to show a connection-error state when the WebSocket worker terminates with an error.
- Ensured TUI Settings explicitly configure the Deepgram speak provider and documented Aura V1/Flux V2 version selection.
- Persisted the verbose JSON logging preference in the Voice Agent YAML configuration.
- Corrected TUI `UpdateListen` messages to omit unsupported fields for Flux and follow the Deepgram V1/V2 schema.
- Persisted the TUI message timestamp-display preference in the Voice Agent YAML configuration.
- Simplified the TUI status bar to show the active listen model and TTS voice concisely.
- Added a command-palette action to copy the current Deepgram request ID to the clipboard.
- New Voice Agent connections now clear the TUI conversation view and start with fresh message history.
- Suppressed the audio output stream shutdown diagnostic in TUI sessions.
- Added YAML persistence for historical prompts, TTS preferences, and listen transcription settings, plus historical-prompt selection and word-wise prompt navigation.
- Added mouse selection for user and agent messages and a command-palette action to copy the complete conversation to the clipboard.
- Kept HTTP-to-WebSocket upgrade diagnostics out of the TUI while retaining them as optional CLI diagnostics.
- Added TUI verbose JSON logging to a request-ID-named file in the system temporary directory.
- Added a `tui` subcommand with a searchable command palette, live conversation transcript, prompt editor, TTS/STT selectors, and Voice Agent control-message actions.
- Added `--audio-encoding` support for `linear16`, `linear32`, `mulaw`, and `alaw` microphone audio.
- Added `--audio-sample-rate` to configure microphone capture and Voice Agent input audio sample rate.
- When `--audio-sample-rate` is omitted, the microphone's operating system default input rate is used.
- Added `--save-audio` to save the encoded microphone stream as a raw local file.
- Updated the default Voice Agent prompt to request responses without Markdown formatting.

### Changed
- Updated the locked Ratatui release to 0.30.2, which resolves the Voice Agent TUI's `lru` dependency to a patched release.

## [0.1.3] - 2026-07-14

### Changed
- Added a default system prompt that instructs the Voice Agent to keep responses concise; `--prompt` continues to override it.
- Added Amazon Bedrock think-provider CLI options for temperature, endpoint, IAM/STS credential type, region, access key, secret key, and session token.
- Added validation for required Bedrock endpoint and credentials; reusable configurations reject embedded AWS credentials.
- Added `config create`, `config use`, and `config delete` subcommands for managing reusable Deepgram agent configurations.
- Agent configuration creation and deletion now discover accessible projects automatically when `--project-id` is omitted. A sole project is selected automatically; multiple projects require an explicit project ID.
- Added `config variable` subcommands to create, list, get, update, and delete reusable agent template variables.
- Updated variable creation requests to send `is_sensitive: false` as a JSON boolean.
- Removed deprecated top-level `agent.language` from the Voice Agent Settings message; `--listen-language` now only sets `agent.listen.provider.language`.
- Omitted `agent.listen.provider.language` automatically when the listen model starts with `flux-`.
- Omitted `agent.listen.provider.smart_format` from Settings JSON unless `--listen-smart-format` is specified.
- Printed the Voice Agent request ID when `--verbose` is enabled.
- Added comma-separated `--language-hint` CLI support that serializes to `agent.listen.provider.language_hints`.

## [0.1.2] - 2026-05-22

### Added
- Added CLI options for Deepgram listen provider type, model, version, language, keyterms, `eot_threshold`, and `eager_eot_threshold`.

## [0.2.2] - 2026-04-02

### Fixed
- Corrected agent system prompt JSON field from `agent.think.instructions` to `agent.think.prompt` to match the Deepgram Voice Agent API

### Added
- `--prompt` CLI option documented in README

## [0.2.1] - 2026-02-20

### Fixed
- Corrected server message type names to match the Deepgram Voice Agent API (`ConversationText` with `role`/`content` fields, `AgentThinking`, `AgentStartedSpeaking`, etc.) — transcripts were silently dropped due to mismatched names
- Fixed default log level so conversational output appears without setting `RUST_LOG` (was broken due to `filter_level` being overridden by `from_default_env`)
- Demoted all operational/diagnostic log entries to `debug` level; default output now shows only conversation transcripts and essential status
- Added proper `error!`/`warn!` handling for `Error` and `Warning` messages from the API
- Removed unused `base64` dependency

## [0.2.0] - 2026-02-20

### Added
- `--endpoint` CLI option to specify a custom Deepgram WebSocket endpoint (default: `wss://agent.deepgram.com`)
- `--speak-model` CLI option to select the TTS model (default: `aura-2-thalia-en`)
- `--think-type` CLI option to select the LLM provider type (default: `open_ai`)
- `--think-model` CLI option to select the LLM model (default: `gpt-4o-mini`)
- `--think-endpoint` CLI option to specify a custom LLM provider endpoint URL
- `--think-header` CLI option (repeatable) to pass custom headers to the LLM provider in `key=value` format
- `--verbose` CLI flag to print the full Settings JSON message at startup
- `--no-mic-mute` CLI flag to disable automatic microphone muting during agent audio playback
- Smart microphone muting: mic is automatically disabled when agent audio starts playing, and re-enabled 600ms after playback finishes (prevents audio feedback)
- Silent audio packet injection while mic is muted, to keep the WebSocket connection alive

## [0.1.0] - Initial Release

- Real-time microphone capture and streaming to Deepgram Voice Agent API via WebSocket
- Audio response playback using rodio
- Handles agent audio (binary and base64), transcripts, and status messages
- Configurable via environment variable `DEEPGRAM_API_KEY`
