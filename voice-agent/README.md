# Deepgram Voice Agent - Rust Implementation

This is a Rust application that demonstrates bidirectional conversation using Deepgram's Voice Agent WebSocket APIs. The application captures audio from your computer's microphone, streams it to Deepgram's Voice Agent, and handles the responses.

⚠️ **IMPORTANT**: AEC3 is enabled in the default build, so you can speak while the agent is playing audio. Acoustic conditions vary by microphone, speakers, and room; use headphones if you hear residual echo.

## Features

- **Real-time Audio Capture**: Captures audio from your computer's microphone using CPAL
- **WebSocket Communication**: Connects to Deepgram's Voice Agent API via WebSocket
- **Bidirectional Conversation**: Sends audio to the agent and receives responses
- **Flexible CLI Configuration**: Configure endpoint, TTS model, LLM provider, and custom headers via command-line flags
- **Reusable Agent Configurations**: Save agent settings to a Deepgram project and reuse them by UUID through dedicated subcommands
- **Audio Response Handling**: Plays agent audio through CPAL when default AEC is enabled; `--no-default-features` uses the legacy rodio path
- **Smart Microphone Control**: AEC keeps capture live by default; `--mic-mute` opts into muting during playback and re-enables capture after 600ms of silence
- **Silent Packet Injection**: Sends silent audio frames while explicitly muted to keep the WebSocket connection alive
- **Sample Function Calling**: Optionally register sample client-side tools (`--enable-sample-functions`) to exercise the agent's function-calling flow
- **Think Live**: Optionally add Deepgram's conversational orchestration model for backchannels, presence checks, frustration events, and dynamic filler
- **Interactive TUI**: Run the `tui` subcommand for a searchable command palette, live conversation text, prompt editing, TTS/STT selection, and Voice Agent control messages

## Function Calling

Pass `--enable-sample-functions` to register four client-side tools in `agent.think.functions`:

- `get_current_time` — returns the current UTC time
- `roll_dice` — rolls a die with an optional `sides` argument (default 6)
- `get_weather` — returns mock weather data for a given `location`
- `wait_a_few_seconds` — waits three seconds so you can hear Think Live filler

When the agent emits a `FunctionCallRequest` for one of these, the CLI computes a canned/mock
result locally and replies with a `FunctionCallResponse` automatically — no server endpoint is
involved. The `wait_a_few_seconds` sample pauses asynchronously so incoming Think Live filler
messages can still be received. These tools are for exercising and debugging function calling,
not real integrations.

```bash
cargo run -- --enable-sample-functions --verbose
```

## Prerequisites

1. **Deepgram API Key**: You need a Deepgram API key with access to Voice Agent features
2. **Rust**: Make sure you have [Rust toolchain installed](https://rustup.rs/)
3. **Audio Device**: A working microphone for audio input

## Setup

1. **Clone and navigate to the project**:

```bash
git clone git@github.com:deepgram-devs/deepgram-demos-rust.git
cd voice-agent
```

2. **Set up environment variables**:

```bash
cp .env.example .env
# Edit .env and add your Deepgram API key
```

3. **Install dependencies**:

```bash
cargo build
```

## Usage

### Interactive TUI

```bash
cargo run -- tui
```

Press `Ctrl+P` to search all TUI commands. Connect from the palette, then use the prompt editor, TTS/STT selectors, control-message commands, **Toggle message timestamps**, or **Toggle verbose JSON logging**. Timestamped user and agent messages retain their original times in history, so toggling the option updates the complete conversation. When verbose JSON logging is enabled, the TUI extracts `request_id` from Deepgram’s `Welcome` message and writes every client and server JSON message for that session to `<temporary-directory>/<request_id>.txt`; if enabled mid-conversation, all retained earlier JSON messages are written before new messages. The path is shown in the event pane. The TUI displays `ConversationText` events as `You` and `Agent` messages, including Think Live behavior labels such as backchannel or filler, while audio continues through the microphone and speakers.

The JSON log location is displayed in the warning color; click it to copy its fully qualified path to the clipboard.

Use **Select historical system prompt** to reuse a saved prompt. TUI preferences and up to 50 historical prompts are stored in the platform user configuration directory (on Unix-like systems: `$HOME/.config/deepgram/voice-agent.yml`), with unrelated YAML keys preserved. In the prompt editor, `Ctrl+Left` and `Ctrl+Right` move backward and forward one word at a time.

Use **Select reusable agent configuration** to list configurations from your Deepgram project and select one for the next connection. When no project ID is configured, the TUI uses Deepgram's List Projects API and selects the first returned project; `DEEPGRAM_PROJECT_ID` or `--project-id` explicitly overrides that default. The selected configuration’s UUID is sent as the `agent` field in the next Settings message.

Click any message in the conversation view to copy it to the clipboard; user and agent messages are also selected. Use **Copy conversation** from the command palette to copy the full conversation to the system clipboard. WebSocket upgrade diagnostics remain hidden from the TUI.

Use **Copy request ID** to copy only the current Deepgram request ID from the connection’s `Welcome` message.

Run `voice-agent tui --verbose` to write TUI connection and server errors to `voice-agent.log` in the current working directory.

Use `--json-log <PATH>` with the CLI or `tui` subcommand to append every sent and received Voice Agent JSON message to the selected file. Each entry starts with a UTC timestamp in `YYYY-MM-DD HH:MM:SS.mmm UTC` 24-hour format, followed by `CLIENT` or `SERVER` and the raw payload. WebSocket binary audio frames are not logged. Since the file contains the raw payloads, it may include credentials or custom headers configured in the Settings message; protect the log file accordingly. See the [manual test plan](MANUAL_TEST_PLAN.md).

In a standard interactive CLI session, press `f` to send `ForceEndTurn`; this requires the Deepgram Flux V2 listen configuration (`--listen-model flux-general-en --listen-version v2` or `--listen-model flux-general-multi --listen-version v2`). Received `EndOfTurn` messages are shown with their transcript and trigger at info level. Press `Ctrl+C` to stop the session. These controls are separate from the TUI command palette.

If the Voice Agent server rejects the initial Settings message, the standard CLI prints pretty Settings JSON for inspection with credential values redacted. Interactive terminals get syntax colors; redirected output and `NO_COLOR` stay plain text.

### Acoustic echo cancellation

AEC3 is enabled by default through the optional `aec` Cargo feature. It applies to both the standard CLI and TUI:

```powershell
cargo run -p voice-agent --
cargo run -p voice-agent -- --aec-delay-ms 116
cargo run -p voice-agent -- tui
```

The AEC build keeps microphone capture active while the agent speaks and uses the samples actually written to the selected speaker device as its render reference. Capture and render are resampled to 48 kHz mono for AEC3; processed microphone audio is sent as 24 kHz mono linear16. When Deepgram reports `UserStartedSpeaking`, queued agent playback is cleared immediately. The initial delay estimate is adaptive unless `--aec-delay-ms` or `AEC_DELAY_MS` sets a value from 0 through 500 ms. AEC builds require `--audio-encoding linear16`; `--audio-sample-rate` still selects the microphone device rate. Microphone muting is off by default; pass `--mic-mute` to mute capture during playback.

User messages, agent messages, and client-side injection/control messages use different colors in the event pane.

The TUI exposes the documented Voice Agent client controls: `UpdateListen`, `UpdateSpeak`, `UpdatePrompt`, `UpdateThink`, `UpdateThink_Live`, `InjectAgentMessage`, `InjectUserMessage`, `ForceEndTurn`, and `AgentKeepAlive`. Actions that accept fields open an input dialog: agent injection asks for the message and `default`/`queue`/`interrupt` behavior, user injection asks for the message, think updates ask for the model, and listen/speak updates use selectors. **Adjust Think Live backchannel sensitivity** prompts for a new value and sends the full provider block with other configured settings retained; the TUI waits for the `ThinkLiveUpdated` acknowledgement. **Request dynamic agent filler** sends `InjectAgentMessage` with `is_dynamic: true`. Both require `--think-live`. Force-ending a turn requires Flux STT (V2). See [Deepgram Inputs: Client Messages](https://developers.deepgram.com/docs/voice-agent-inputs). The TTS chooser includes the complete current [Aura-2 catalog](https://developers.deepgram.com/docs/tts-models) and [Flux TTS catalog](https://developers.deepgram.com/docs/flux-tts/voices).

1. **Run the application**:

```bash
cargo run
```

2. **Start speaking**: Once the application starts, it will begin capturing audio from your microphone and streaming it to Deepgram's Voice Agent.

3. **Monitor the conversation**: The application will log:

   - Your speech transcriptions
   - Agent thinking status
   - Agent responses
   - Audio data reception

4. **Stop the application**: Press `Ctrl+C` to stop the application.

## CLI Options

| Option | Default | Description |
|--------|---------|-------------|
| `--endpoint <URL>` | `wss://agent.deepgram.com` | Deepgram WebSocket endpoint |
| `--listen-provider <TYPE>` | `deepgram` | STT provider type for `agent.listen.provider.type` |
| `--listen-model <MODEL>` | `nova-3` | STT model for `agent.listen.provider.model` |
| `--listen-version <VERSION>` | _(none)_ | STT model version for `agent.listen.provider.version` |
| `--listen-language <LANG>` | `en` | STT language for `agent.listen.provider.language`; omitted automatically when `--listen-model` starts with `flux-` |
| `--language-hint <CSV>` | _(none)_ | Comma-separated language hints for `agent.listen.provider.language_hints` |
| `--listen-keyterms <CSV>` | _(none)_ | Comma-separated keyterms for `agent.listen.provider.keyterms` |
| `--listen-eot-threshold <VALUE>` | _(none)_ | End-of-turn threshold for `agent.listen.provider.eot_threshold` |
| `--listen-eager-eot-threshold <VALUE>` | _(none)_ | Eager end-of-turn threshold for `agent.listen.provider.eager_eot_threshold` |
| `--listen-smart-format [true\|false]` | _(none)_ | Optional smart formatting for `agent.listen.provider.smart_format`; omitted from Settings JSON when unspecified |
| `--audio-encoding <ENCODING>` | `linear16` | Microphone encoding for Voice Agent audio input: `linear16`, `linear32`, `mulaw`, or `alaw` |
| `--audio-sample-rate <HZ>` | OS default | Microphone capture and Voice Agent audio input sample rate; when omitted, uses the operating system's default input rate |
| `--save-audio <PATH>` | _(none)_ | Save the encoded microphone stream as a raw local file |
| `--json-log <PATH>` | _(none)_ | Append sent and received Voice Agent JSON messages to a file; binary audio frames are excluded |
| `--speak-model <MODEL>` | `aura-2-thalia-en` | TTS model for agent voice |
| `--think-type <TYPE>` | `open_ai` | LLM provider type |
| `--think-model <MODEL>` | `gpt-4o-mini` | LLM model |
| `--think-temperature <VALUE>` | _(none)_ | LLM temperature |
| `--think-endpoint <URL>` | _(none)_ | Custom URL for LLM provider |
| `--think-header <KEY=VALUE>` | _(none)_ | Extra header for LLM provider (repeatable) |
| `--think-credentials-type <iam\|sts>` | _(none)_ | AWS Bedrock credential type |
| `--think-aws-region <REGION>` | _(none)_ | AWS Bedrock region; also reads `AWS_REGION` |
| `--think-aws-access-key-id <KEY>` | _(none)_ | AWS Bedrock access key ID; also reads `AWS_ACCESS_KEY_ID` |
| `--think-aws-secret-access-key <KEY>` | _(none)_ | AWS Bedrock secret access key; also reads `AWS_SECRET_ACCESS_KEY` |
| `--think-aws-session-token <TOKEN>` | _(none)_ | Required for STS credentials; also reads `AWS_SESSION_TOKEN` |
| `--think-live` | _(off)_ | Enable Deepgram Think Live alongside the configured reasoning LLM |
| `--think-live-backchannel-sensitivity <0..1>` | Server default | Likelihood of short agent backchannels; `0` disables them |
| `--think-live-presence-check-max-count <N>` | Server default | Maximum silence prompts; `0` disables presence checks |
| `--think-live-presence-check-interval-ms <MS>` | Server default | Delay between presence checks, from 1 to 60000 ms |
| `--think-live-frustration-max-count <N>` | Server default | Frustration events before `escalated` becomes true; `0` disables events |
| `--think-live-restricted-term <TERM>` | Server default | Term Think Live should not say; repeatable or comma-separated |
| `--function-initial-agent-filler` | _(off)_ | Enable initial generated filler on the sample functions |
| `--function-agent-filler-max-count <N>` | _(off)_ | Maximum additional generated fillers on sample functions |
| `--function-agent-filler-interval-ms <MS>` | Server default | Silence interval between additional fillers (1000–60000 ms when enabled) |
| `--prompt <TEXT>` | Concise responses | System prompt / instructions for the agent; overrides the default concise-response prompt |
| `--verbose` | _(off)_ | Print full Settings JSON at startup and the Voice Agent request ID after connecting |
| `--mic-mute` | _(off)_ | Mute microphone capture during agent playback; it resumes after 600 ms of silence |
| `--enable-sample-functions` | _(off)_ | Register sample client-side functions, including `wait_a_few_seconds` for filler testing |

## Example Commands

### Basic Conversation

`config create`, `config delete`, and all `config variable` commands accept an optional `--project-id` (or
`DEEPGRAM_PROJECT_ID`). When it is omitted, the CLI lists projects accessible
to `DEEPGRAM_API_KEY`; it automatically uses the only project, and asks for
`--project-id` when multiple projects are available.

Configuration-management commands also support `--verbose`. This prints the
exact request URL, headers, and serialized payload sent to Deepgram. The API
token and WebSocket key are redacted, which is useful for troubleshooting
request validation without exposing credentials.

```bash
# Start a basic conversation
cargo run

# Use a different TTS voice
cargo run -- --speak-model aura-2-apollo-en

# Set a custom system prompt for the agent
cargo run -- --prompt "You are a helpful assistant that speaks only in rhymes."

# Opt into muting the microphone during playback
cargo run -- --mic-mute

# Log Voice Agent JSON messages while audio continues over binary frames
cargo run -- --json-log voice-agent-messages.log

# Use the same file logging option with the TUI
cargo run -- tui --json-log voice-agent-messages.log
```

### Think Live and Function Fillers

Think Live is off by default. Enable it alongside the reasoning LLM to add backchannels, presence checks, and frustration events. Omitted Think Live parameters use server defaults.

```powershell
cargo run -p voice-agent -- `
  --think-live `
  --think-live-backchannel-sensitivity 0.2 `
  --think-live-presence-check-max-count 2 `
  --think-live-presence-check-interval-ms 5000 `
  --think-live-frustration-max-count 2 `
  --think-live-restricted-term human `
  --think-live-restricted-term transfer
```

To hear generated filler while a sample client-side function runs, enable the sample functions and their filler options, then ask the agent to call `wait_a_few_seconds`. It waits asynchronously for three seconds, leaving time for Think Live messages to arrive. From the TUI command palette, **Request dynamic agent filler** asks Think Live to generate one short line for an application-known wait. The CLI reports `FrustrationDetected` events and shows non-default `conversational_behavior` labels in conversation output.

```powershell
cargo run -p voice-agent -- `
  --think-live `
  --enable-sample-functions `
  --function-initial-agent-filler `
  --function-agent-filler-max-count 2 `
  --function-agent-filler-interval-ms 1000 `
  --verbose

cargo run -p voice-agent -- tui --think-live
```

### Listen Provider and Audio

```bash

# Tune the listen provider
cargo run -- --listen-model nova-3 \
             --listen-language en \
             --language-hint "en,es" \
             --listen-keyterms "Deepgram,Voice Agent,Rust" \
             --listen-eot-threshold 0.8 \
             --listen-eager-eot-threshold 0.4 \
             --listen-smart-format \
             --verbose

# Capture and send microphone audio as 8-bit mu-law at 8 kHz
cargo run -- --audio-encoding mulaw --audio-sample-rate 8000

# Save the raw mu-law microphone stream while running the agent
cargo run -- --audio-encoding mulaw --audio-sample-rate 24000 --save-audio microphone.mulaw
# For example, listen to the raw file with FFplay:
ffplay -f mulaw -ar 24000 -ac 1 microphone.mulaw
```

### LLM Providers

```bash

# Use OpenAI with your own API key
cargo run -- --think-type open_ai \
             --think-model gpt-4o \
             --think-endpoint https://api.openai.com/v1/chat/completions \
             --think-header "Authorization=Bearer $OPENAI_API_KEY"

# Use Claude via a custom endpoint
cargo run -- --think-type anthropic \
             --think-model claude-3-5-haiku-20241022 \
             --think-endpoint https://api.anthropic.com/v1 \
             --think-header "x-api-key=YOUR_ANTHROPIC_KEY"

# Use Amazon Bedrock with long-lived IAM credentials
cargo run -- \
             --think-type aws_bedrock \
             --think-model nvidia.nemotron-super-3-120b \
             --think-temperature 0.7 \
             --think-endpoint https://bedrock-runtime.us-east-2.amazonaws.com/ \
             --think-credentials-type iam \
             --think-aws-region us-east-2 \
             --think-aws-access-key-id "$AWS_ACCESS_KEY_ID" \
             --think-aws-secret-access-key "$AWS_SECRET_ACCESS_KEY"

# For temporary STS credentials, use --think-credentials-type sts and also
# provide --think-aws-session-token "$AWS_SESSION_TOKEN".

# AWS credentials are intentionally not allowed in `config create` reusable
# configurations because those values are visible to project members. Use an
# inline launch for Bedrock credentials.
```

> **Reasoning models + `--enable-sample-functions`:** OpenAI reasoning models
> (e.g. `gpt-6-luna`) reject function/tool calls on `/v1/chat/completions`
> unless `reasoning_effort` is unset or `"none"` — neither of which this CLI
> (or the Deepgram Voice Agent backend) currently exposes a flag for. If you
> see `Function tools with reasoning_effort are not supported for <model> in
> /v1/chat/completions`, either drop `--enable-sample-functions` and use the
> reasoning model for plain conversation, or keep function calling and switch
> `--think-model` to a non-reasoning model (e.g. `gpt-4o`, `gpt-4.1`,
> `gpt-4o-mini`).

#### PowerShell with an OpenAI reasoning model and sample tool calls

```powershell
$env:OPENAI_API_KEY = "YOUR_OPENAI_API_KEY"

# Reasoning model, no tool calls (works)
cargo run -- `
  --think-type open_ai `
  --think-model gpt-6-luna `
  --think-endpoint https://api.openai.com/v1/chat/completions `
  --think-header "Authorization=Bearer $env:OPENAI_API_KEY" `
  --verbose

# Tool calls enabled: use a non-reasoning model instead
cargo run -- `
  --think-type open_ai `
  --think-model gpt-4o `
  --think-endpoint https://api.openai.com/v1/chat/completions `
  --think-header "Authorization=Bearer $env:OPENAI_API_KEY" `
  --enable-sample-functions `
  --verbose
```

#### PowerShell with the Gemini think provider

Set the Gemini API key in the current PowerShell session, then pass the
Google Gemini streaming endpoint and API-key header to the Voice Agent CLI.
For a custom Google endpoint, include the model in the endpoint URL; the CLI
does not include `--think-model` separately in the Voice Agent Settings JSON.

```powershell
$env:GEMINI_API_KEY = "YOUR_GEMINI_API_KEY"

cargo run -- `
  --think-type google `
  --think-model gemini-2.5-flash `
  --think-endpoint "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse" `
  --think-header "x-goog-api-key=$env:GEMINI_API_KEY" `
  --enable-sample-functions `
  --verbose
```

#### PowerShell with refreshed STS credentials from an AWS profile

The following example exports the temporary credentials already refreshed for
the `dg-dev` named profile, including its session token, into the current
PowerShell session. It then enables the sample client-side functions while
using Amazon Bedrock. Replace `dg-dev` if your refreshed credentials are in a
different named profile.

```powershell
$awsCredentials = aws configure export-credentials --profile dg-dev --format powershell | Out-String
Invoke-Expression $awsCredentials

cargo run -- `
  --enable-sample-functions `
  --think-type aws_bedrock `
  --think-model nvidia.nemotron-super-3-120b `
  --think-temperature 0.7 `
  --think-endpoint https://bedrock-runtime.us-east-2.amazonaws.com/ `
  --think-credentials-type sts `
  --think-aws-region $env:AWS_REGION `
  --think-aws-access-key-id $env:AWS_ACCESS_KEY_ID `
  --think-aws-secret-access-key $env:AWS_SECRET_ACCESS_KEY `
  --think-aws-session-token $env:AWS_SESSION_TOKEN `
  --verbose
```

### Self-Hosted Endpoint

```bash

# Connect to a self-hosted endpoint
cargo run -- --endpoint wss://my-internal-agent.example.com
```

### Reusable Agent Configurations

```bash

# Save the current agent settings as a reusable configuration
cargo run -- config create \
             --name customer-service

# Launch using a previously saved reusable configuration
cargo run -- config use YOUR_AGENT_CONFIG_UUID

# Delete a reusable configuration after verifying no active sessions reference it
cargo run -- config delete \
             --yes \
             YOUR_AGENT_CONFIG_UUID

# Reusable configurations must not contain provider headers or API keys.
# Do not combine `config create` with custom provider headers.
```

### Project and Template Variables

```bash

# If the API key has multiple projects, specify the project explicitly:
cargo run -- config create \
             --project-id YOUR_PROJECT_ID \
             --name customer-service

# Manage template variables used by reusable configurations. Values may be plain text or JSON.
# Agent variables currently require the API property `is_sensitive: false`.
cargo run -- config variable create \
             --key DG_SYSTEM_PROMPT \
             --value "You are a helpful customer service agent." \
             --verbose
cargo run -- config variable list
cargo run -- config variable get VARIABLE_ID
cargo run -- config variable update VARIABLE_ID --value '"You are a concise agent."'
cargo run -- config variable delete VARIABLE_ID --yes

# Use `config variables` as an alias for `config variable`.
```

### Debugging

```bash

# Print the full Settings JSON for debugging
cargo run -- --verbose
```

## Architecture

The application consists of several key components:

1. **AudioCapture**: Handles microphone input using CPAL
2. **WebSocket Client**: Manages connection to Deepgram Voice Agent API
3. **AudioPlayer**: Handles audio response playback using rodio with automatic microphone control
4. **Message Handlers**: Process different types of responses from the agent

## Troubleshooting

### Common Issues

1. **No microphone detected**: Make sure your microphone is connected and working
2. **WebSocket connection fails**: Check your API key and internet connection
3. **Audio format issues**: If voice recognition is not working on macOS, open **Audio MIDI Setup**, select your microphone, and switch its input format to a single audio channel (mono). Then restart the voice-agent CLI.

### Logging

The application uses `env_logger`. You can control log levels with:

```bash
RUST_LOG=debug cargo run  # For detailed logging
RUST_LOG=info cargo run   # For normal logging (default)
```

## API Reference

This application uses Deepgram's Voice Agent API. For more information:

- [Deepgram Voice Agent Documentation](https://developers.deepgram.com/docs/voice-agent)
- [Deepgram API Console](https://console.deepgram.com/)

## Current Features

- **Full Audio Playback**: Plays agent audio through the AEC speaker path by default, with a rodio fallback in `--no-default-features` builds
- **Smart Microphone Management**: Keeps capture live with AEC by default; `--mic-mute` enables playback muting
- **Silent Packet Injection**: Keeps the WebSocket connection alive while the microphone is explicitly muted
- **Real-time Audio Streaming**: Continuous audio capture and streaming to Deepgram
- **Multiple Message Types**: Handles user transcripts, agent transcripts, thinking status, and audio data
- **Binary and Text Audio**: Supports both base64-encoded and binary audio responses

## Future Enhancements

- **Voice Activity Detection**: Add silence detection to optimize streaming
- **Configuration File**: Allow runtime configuration without code changes
- **Multiple Audio Formats**: Support for different audio input/output formats
- **Error Recovery**: Better handling of network disconnections and audio device issues

## License

This project is provided as an example implementation. Please refer to Deepgram's terms of service for API usage.
