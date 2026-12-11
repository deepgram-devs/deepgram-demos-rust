use std::env;
use std::io::{self, IsTerminal, Write};

use std::time::Duration;

use clap::{Parser, Subcommand};
#[cfg(not(feature = "aec"))]
use cpal::traits::StreamTrait;
use cpal::traits::{DeviceTrait, HostTrait};
#[cfg(not(feature = "aec"))]
use cpal::Stream;
use cpal::{Device, SampleFormat, StreamConfig};
use futures_util::{SinkExt, StreamExt};
use log::{debug, error, info, warn};
#[cfg(not(feature = "aec"))]
use rodio::{OutputStream, Sink, Source};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::Arc;
use std::time::Instant;
use std::{fs::File, io::BufWriter, path::PathBuf};
use tokio::sync::mpsc;
use tokio::time::sleep;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use url::Url;

#[cfg(feature = "aec")]
mod aec;
#[cfg(feature = "aec")]
mod audio_aec;
mod cli_keyboard;
mod config;
mod json_logging;
mod tui;

const DEFAULT_SYSTEM_PROMPT: &str =
    "Keep your responses concise and focused. Answer in as few words as possible while remaining helpful. Do not use Markdown formatting in your responses.";

#[derive(Parser, Debug)]
#[command(name = "voice-agent")]
#[command(about = "A Deepgram Voice Agent client")]
#[command(version)]
struct Args {
    #[command(subcommand)]
    command: Option<Command>,

    #[command(flatten)]
    launch: LaunchOptions,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Run the interactive terminal UI
    Tui {
        /// Deepgram project that owns reusable agent configurations
        #[arg(long, env = "DEEPGRAM_PROJECT_ID")]
        project_id: Option<String>,

        #[command(flatten)]
        launch: LaunchOptions,
    },
    /// Manage reusable Deepgram agent configurations
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
}

#[derive(Subcommand, Debug)]
enum ConfigCommand {
    /// Create an agent configuration without opening a voice connection
    Create(ConfigCreateArgs),
    /// Open a voice connection using a saved agent configuration UUID
    Use(ConfigUseArgs),
    /// Delete a saved agent configuration
    Delete(ConfigDeleteArgs),
    /// Manage reusable agent template variables
    #[command(alias = "variables")]
    Variable {
        #[command(subcommand)]
        command: ConfigVariableCommand,
    },
}

#[derive(Parser, Debug)]
struct ConfigCreateArgs {
    /// Deepgram project ID where the configuration will be saved
    #[arg(long, env = "DEEPGRAM_PROJECT_ID")]
    project_id: Option<String>,

    /// Metadata name for the saved configuration
    #[arg(long, value_name = "NAME")]
    name: String,

    #[command(flatten)]
    launch: LaunchOptions,
}

#[derive(Parser, Debug)]
struct ConfigUseArgs {
    /// UUID returned when the reusable configuration was saved
    #[arg(value_name = "AGENT_CONFIG_ID")]
    agent_config_id: String,

    #[command(flatten)]
    launch: LaunchOptions,
}

#[derive(Parser, Debug)]
struct ConfigDeleteArgs {
    /// UUID returned when the reusable configuration was saved
    #[arg(value_name = "AGENT_CONFIG_ID")]
    agent_config_id: String,

    /// Deepgram project containing the configuration
    #[arg(long, env = "DEEPGRAM_PROJECT_ID")]
    project_id: Option<String>,

    /// Skip the interactive deletion confirmation
    #[arg(long)]
    yes: bool,

    /// Print the exact API URL and payload
    #[arg(long)]
    verbose: bool,
}

#[derive(Subcommand, Debug)]
enum ConfigVariableCommand {
    /// Create a template variable
    Create(ConfigVariableCreateArgs),
    /// List template variables
    List(ConfigVariableProjectArgs),
    /// Get a template variable
    Get(ConfigVariableGetArgs),
    /// Update a template variable value
    Update(ConfigVariableUpdateArgs),
    /// Delete a template variable
    Delete(ConfigVariableDeleteArgs),
}

#[derive(Parser, Debug)]
struct ConfigVariableProjectArgs {
    /// Deepgram project containing the variable
    #[arg(long, env = "DEEPGRAM_PROJECT_ID")]
    project_id: Option<String>,

    /// Print the exact API URL and payload
    #[arg(long)]
    verbose: bool,
}

#[derive(Parser, Debug)]
struct ConfigVariableCreateArgs {
    /// Variable key, for example DG_SYSTEM_PROMPT
    #[arg(long)]
    key: String,

    /// Value to store; valid JSON is preserved, otherwise the value is stored as a string
    #[arg(long)]
    value: String,

    #[command(flatten)]
    project: ConfigVariableProjectArgs,
}

#[derive(Parser, Debug)]
struct ConfigVariableGetArgs {
    /// Variable ID returned by the API
    #[arg(value_name = "VARIABLE_ID")]
    variable_id: String,

    #[command(flatten)]
    project: ConfigVariableProjectArgs,
}

#[derive(Parser, Debug)]
struct ConfigVariableUpdateArgs {
    /// Variable ID returned by the API
    #[arg(value_name = "VARIABLE_ID")]
    variable_id: String,

    /// New value; valid JSON is preserved, otherwise the value is stored as a string
    #[arg(long)]
    value: String,

    #[command(flatten)]
    project: ConfigVariableProjectArgs,
}

#[derive(Parser, Debug)]
struct ConfigVariableDeleteArgs {
    /// Variable ID returned by the API
    #[arg(value_name = "VARIABLE_ID")]
    variable_id: String,

    #[command(flatten)]
    project: ConfigVariableProjectArgs,

    /// Skip the interactive deletion confirmation
    #[arg(long)]
    yes: bool,
}

#[derive(Parser, Debug, Clone)]
struct LaunchOptions {
    /// Custom Deepgram endpoint URL to connect to
    #[arg(long, default_value = "wss://agent.deepgram.com")]
    endpoint: String,

    /// Speak provider type (deepgram or eleven_labs)
    #[arg(long, default_value = "deepgram")]
    speak_provider: String,

    /// Speak provider model to use for text-to-speech (Deepgram model name)
    #[arg(long, default_value = "aura-2-thalia-en")]
    speak_model: String,

    /// Speak provider model ID (for Eleven Labs: e.g. eleven_turbo_v2_5)
    #[arg(long, default_value = "eleven_turbo_v2_5")]
    speak_model_id: String,

    /// Speak language code (for Eleven Labs: e.g. en-US)
    #[arg(long, default_value = "en-US")]
    speak_language_code: String,

    /// Listen provider type to use for speech-to-text
    #[arg(long, default_value = "deepgram")]
    listen_provider: String,

    /// Listen provider model to use for speech-to-text
    #[arg(long, default_value = "nova-3")]
    listen_model: String,

    /// Listen provider model version
    #[arg(long)]
    listen_version: Option<String>,

    /// Listen provider language code
    #[arg(long, default_value = "en")]
    listen_language: String,

    /// Listen provider language hints as comma-separated language codes
    #[arg(long = "language-hint", value_delimiter = ',')]
    language_hints: Vec<String>,

    /// Listen provider keyterms as comma-separated values
    #[arg(long, value_delimiter = ',')]
    listen_keyterms: Vec<String>,

    /// Listen provider end-of-turn threshold
    #[arg(long)]
    listen_eot_threshold: Option<f32>,

    /// Listen provider eager end-of-turn threshold
    #[arg(long)]
    listen_eager_eot_threshold: Option<f32>,

    /// Listen provider smart formatting; omit this option to leave it out of the Settings JSON
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    listen_smart_format: Option<bool>,

    /// Audio encoding sent to the Voice Agent listen provider
    #[arg(long, value_parser = ["linear16", "linear32", "mulaw", "alaw"], default_value = "linear16")]
    audio_encoding: String,

    /// Microphone capture and input audio sample rate in Hz
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    audio_sample_rate: Option<u32>,

    /// Initial playback-to-microphone delay estimate for the AEC feature (0–500 ms)
    #[cfg(feature = "aec")]
    #[arg(long, env = "AEC_DELAY_MS", value_parser = clap::value_parser!(u16).range(0..=500))]
    aec_delay_ms: Option<u16>,

    /// Save the encoded microphone stream to a raw local file
    #[arg(long, value_name = "PATH")]
    save_audio: Option<PathBuf>,

    /// Append sent and received Voice Agent JSON messages to a file
    #[arg(long, value_name = "PATH")]
    json_log: Option<PathBuf>,

    /// Eleven Labs voice ID (used in the endpoint URL)
    #[arg(long)]
    speak_voice_id: Option<String>,

    /// Think provider type to use for LLM processing
    #[arg(long, default_value = "open_ai")]
    think_type: String,

    /// Think provider model to use for LLM processing
    #[arg(long, default_value = "gpt-4o-mini")]
    think_model: String,

    /// Think provider temperature
    #[arg(long)]
    think_temperature: Option<f32>,

    /// Custom endpoint URL for think provider
    #[arg(long)]
    think_endpoint: Option<String>,

    /// Custom headers for think provider in format "key=value" (can be specified multiple times)
    #[arg(long)]
    think_header: Vec<String>,

    /// AWS Bedrock credential type: iam or sts
    #[arg(long, value_parser = ["iam", "sts"])]
    think_credentials_type: Option<String>,

    /// AWS Bedrock region
    #[arg(long, env = "AWS_REGION")]
    think_aws_region: Option<String>,

    /// AWS Bedrock access key ID
    #[arg(long, env = "AWS_ACCESS_KEY_ID")]
    think_aws_access_key_id: Option<String>,

    /// AWS Bedrock secret access key
    #[arg(long, env = "AWS_SECRET_ACCESS_KEY")]
    think_aws_secret_access_key: Option<String>,

    /// AWS STS session token, required for temporary STS credentials
    #[arg(long, env = "AWS_SESSION_TOKEN")]
    think_aws_session_token: Option<String>,

    /// Enable Deepgram Think Live orchestration alongside the reasoning LLM
    #[arg(long)]
    think_live: bool,

    /// Probability of Think Live backchannel responses, from 0 through 1
    #[arg(long)]
    think_live_backchannel_sensitivity: Option<f32>,

    /// Maximum presence-check prompts after user silence (0 disables checks)
    #[arg(long, value_parser = clap::value_parser!(u32))]
    think_live_presence_check_max_count: Option<u32>,

    /// Milliseconds between presence-check prompts (1–60000)
    #[arg(long, value_parser = clap::value_parser!(u32))]
    think_live_presence_check_interval_ms: Option<u32>,

    /// Maximum frustration events before the escalated flag is set (0 disables events)
    #[arg(long, value_parser = clap::value_parser!(u32))]
    think_live_frustration_max_count: Option<u32>,

    /// Think Live terms it must not say (repeatable or comma-separated)
    #[arg(long = "think-live-restricted-term", value_delimiter = ',')]
    think_live_restricted_terms: Vec<String>,

    /// Enable a model-generated initial filler for the sample client functions
    #[arg(long)]
    function_initial_agent_filler: bool,

    /// Maximum additional model-generated fillers for sample functions
    #[arg(long, value_parser = clap::value_parser!(u32))]
    function_agent_filler_max_count: Option<u32>,

    /// Silence in milliseconds between additional sample-function fillers (1000–60000)
    #[arg(long, value_parser = clap::value_parser!(u32))]
    function_agent_filler_interval_ms: Option<u32>,

    /// Agent system prompt / instructions
    #[arg(long)]
    prompt: Option<String>,

    /// Enable verbose output including full Settings JSON message and request ID
    #[arg(long)]
    verbose: bool,

    /// Mute microphone capture during agent audio playback
    #[arg(long)]
    mic_mute: bool,

    /// Register sample client-side functions (get_current_time, roll_dice, get_weather,
    /// wait_a_few_seconds) so the agent can call tools mid-conversation
    #[arg(long)]
    enable_sample_functions: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct VoiceAgentConfig {
    #[serde(rename = "type")]
    message_type: String,
    tags: Vec<String>,
    audio: AudioSettings,
    agent: AgentConfiguration,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum AgentConfiguration {
    Inline(AgentSettings),
    Reference(String),
}

#[derive(Debug, Serialize, Deserialize)]
struct AudioSettings {
    input: AudioInputConfig,
    output: AudioOutputConfig,
}

#[derive(Debug, Serialize, Deserialize)]
struct AudioInputConfig {
    encoding: String,
    sample_rate: u32,
}

#[derive(Debug, Serialize, Deserialize)]
struct AudioOutputConfig {
    encoding: String,
    sample_rate: u32,
    container: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct AgentSettings {
    listen: ListenConfig,
    think: ThinkConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    think_live: Option<ThinkLiveConfig>,
    speak: SpeakConfig,
}

#[derive(Debug, Serialize, Deserialize)]
struct ListenConfig {
    provider: ListenProviderConfig,
}

#[derive(Debug, Serialize, Deserialize)]
struct ThinkConfig {
    provider: ThinkProviderConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    functions: Vec<FunctionDefinition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint: Option<ThinkEndpointConfig>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ThinkLiveConfig {
    provider: ThinkLiveProviderConfig,
}

#[derive(Debug, Serialize, Deserialize)]
struct ThinkLiveProviderConfig {
    #[serde(rename = "type")]
    provider_type: String,
    version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_backchannel_sensitivity: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    presence_check_max_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    presence_check_interval_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    frustration_max_count: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    restricted_terms: Vec<String>,
}

/// A client-side function/tool definition sent in `agent.think.functions`.
///
/// Omitting `endpoint` (as this demo always does) marks the function as
/// client-side: the agent emits a `FunctionCallRequest` over the WebSocket
/// and expects this client to reply with a `FunctionCallResponse`, rather
/// than the server invoking a webhook itself.
#[derive(Debug, Serialize, Deserialize)]
struct FunctionDefinition {
    name: String,
    description: String,
    parameters: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    initial_agent_filler: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_filler_max_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_filler_interval_ms: Option<u32>,
}

/// Sample client-side function definitions used to demonstrate and test
/// tool-calling. Enabled with `--enable-sample-functions`; the wait function
/// leaves time for Think Live filler to arrive.
fn sample_functions(
    initial_agent_filler: bool,
    agent_filler_max_count: Option<u32>,
    agent_filler_interval_ms: Option<u32>,
) -> Vec<FunctionDefinition> {
    vec![
        FunctionDefinition {
            name: "get_current_time".to_string(),
            description: "Get the current date and time in UTC".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {},
            }),
            initial_agent_filler: initial_agent_filler.then_some(true),
            agent_filler_max_count,
            agent_filler_interval_ms,
        },
        FunctionDefinition {
            name: "roll_dice".to_string(),
            description: "Roll a die with a given number of sides and return the result"
                .to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "sides": {
                        "type": "integer",
                        "description": "Number of sides on the die (default 6)"
                    }
                },
                "required": []
            }),
            initial_agent_filler: initial_agent_filler.then_some(true),
            agent_filler_max_count,
            agent_filler_interval_ms,
        },
        FunctionDefinition {
            name: "get_weather".to_string(),
            description: "Get the current weather conditions for a location".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "location": {
                        "type": "string",
                        "description": "City and state/country, e.g. 'Austin, TX'"
                    }
                },
                "required": ["location"]
            }),
            initial_agent_filler: initial_agent_filler.then_some(true),
            agent_filler_max_count,
            agent_filler_interval_ms,
        },
        FunctionDefinition {
            name: "wait_a_few_seconds".to_string(),
            description: "Wait for three seconds so you can hear Think Live filler".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {},
            }),
            initial_agent_filler: initial_agent_filler.then_some(true),
            agent_filler_max_count,
            agent_filler_interval_ms,
        },
    ]
}

/// Produces a canned JSON result for one of the [`sample_functions`] by name.
///
/// These are stubs for demonstrating and testing the function-calling round
/// trip, not real integrations: `get_weather` always returns mock data,
/// `roll_dice` uses the system clock as a source of pseudo-randomness (this
/// crate has no `rand` dependency), and `get_current_time` has no timezone
/// support. `wait_a_few_seconds` is handled asynchronously in the response
/// loop so it does not block incoming server messages.
fn execute_sample_function(name: &str, arguments_json: &str) -> String {
    let arguments: serde_json::Value =
        serde_json::from_str(arguments_json).unwrap_or(serde_json::Value::Null);

    match name {
        "get_current_time" => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            serde_json::json!({ "unix_time": now.as_secs(), "timezone": "UTC" }).to_string()
        }
        "roll_dice" => {
            let sides = arguments
                .get("sides")
                .and_then(|v| v.as_u64())
                .filter(|&sides| sides > 0)
                .unwrap_or(6);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .subsec_nanos() as u64;
            let result = (nanos % sides) + 1;
            serde_json::json!({ "sides": sides, "result": result }).to_string()
        }
        "get_weather" => {
            let location = arguments
                .get("location")
                .and_then(|v| v.as_str())
                .unwrap_or("an unknown location");
            serde_json::json!({
                "location": location,
                "conditions": "partly cloudy",
                "temperature_f": 72,
                "note": "This is mock data from the voice-agent CLI's sample functions."
            })
            .to_string()
        }
        other => serde_json::json!({ "error": format!("Unknown function: {other}") }).to_string(),
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct ThinkEndpointConfig {
    url: String,
    headers: std::collections::HashMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SpeakConfig {
    provider: SpeakProviderConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint: Option<SpeakEndpointConfig>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SpeakEndpointConfig {
    url: String,
    headers: std::collections::HashMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ListenProviderConfig {
    #[serde(rename = "type")]
    provider_type: String,
    model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    language_hints: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    keyterms: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    eot_threshold: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    eager_eot_threshold: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    smart_format: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ThinkProviderConfig {
    #[serde(rename = "type")]
    provider_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    credentials: Option<ThinkCredentials>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ThinkCredentials {
    #[serde(rename = "type")]
    credential_type: String,
    region: String,
    access_key_id: String,
    secret_access_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    session_token: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SpeakProviderConfig {
    #[serde(rename = "type")]
    provider_type: String,
    /// Deepgram TTS API version: v1 for Aura-2 and v2 for Flux TTS.
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    /// Deepgram model name (used when provider_type is "deepgram")
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    /// Eleven Labs model ID (used when provider_type is "eleven_labs")
    #[serde(skip_serializing_if = "Option::is_none")]
    model_id: Option<String>,
    /// Language code (used when provider_type is "eleven_labs")
    #[serde(skip_serializing_if = "Option::is_none")]
    language_code: Option<String>,
}

#[derive(Debug, Deserialize)]
struct VoiceAgentResponse {
    #[serde(rename = "type")]
    message_type: String,
    #[serde(flatten)]
    data: serde_json::Value,
}

struct AudioCapture {
    device: Device,
    config: StreamConfig,
    sample_format: SampleFormat,
}

struct CaptureThreadGuard {
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl CaptureThreadGuard {
    fn new(stop: Arc<AtomicBool>, join: std::thread::JoinHandle<()>) -> Self {
        Self {
            stop,
            join: Some(join),
        }
    }
}

impl Drop for CaptureThreadGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl AudioCapture {
    fn new(sample_rate: Option<u32>) -> Result<Self, Box<dyn std::error::Error>> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or("No input device available")?;

        debug!("Input device: {}", device.name()?);

        let default_config = device.default_input_config()?;
        debug!("Default input config: {:?}", default_config);

        let selected_config = if let Some(sample_rate) = sample_rate {
            let supported_config = device
                .supported_input_configs()?
                .find(|config| {
                    config.channels() == default_config.channels()
                        && config.sample_format() == default_config.sample_format()
                        && config.min_sample_rate().0 <= sample_rate
                        && config.max_sample_rate().0 >= sample_rate
                })
                .ok_or_else(|| {
                    format!(
                        "Input device does not support {} Hz with its default channel count ({}) and sample format ({:?})",
                        sample_rate,
                        default_config.channels(),
                        default_config.sample_format()
                    )
                })?;
            supported_config.with_sample_rate(cpal::SampleRate(sample_rate))
        } else {
            default_config
        };

        let sample_format = selected_config.sample_format();
        let config: StreamConfig = selected_config.into();
        debug!(
            "Selected input config: {:?} ({})",
            config,
            if sample_rate.is_some() {
                "requested sample rate"
            } else {
                "operating system default"
            }
        );

        Ok(AudioCapture {
            device,
            config,
            sample_format,
        })
    }

    #[cfg(not(feature = "aec"))]
    fn start_capture(
        &self,
        tx: mpsc::UnboundedSender<Vec<u8>>,
        mic_enabled: Arc<AtomicBool>,
        encoding: &str,
    ) -> Result<Stream, Box<dyn std::error::Error>> {
        let config = self.config.clone();
        let encoding = encoding.to_string();

        let stream = match self.sample_format {
            SampleFormat::F32 => self.build_stream::<f32>(config, tx, mic_enabled, &encoding)?,
            SampleFormat::I16 => self.build_stream::<i16>(config, tx, mic_enabled, &encoding)?,
            SampleFormat::U16 => self.build_stream::<u16>(config, tx, mic_enabled, &encoding)?,
            _ => return Err("Unsupported sample format".into()),
        };

        stream.play()?;
        Ok(stream)
    }

    #[cfg(not(feature = "aec"))]
    fn build_stream<T>(
        &self,
        config: StreamConfig,
        tx: mpsc::UnboundedSender<Vec<u8>>,
        mic_enabled: Arc<AtomicBool>,
        encoding: &str,
    ) -> Result<Stream, Box<dyn std::error::Error>>
    where
        T: cpal::Sample + cpal::SizedSample + Send + 'static,
        f32: cpal::FromSample<T>,
    {
        let encoding = encoding.to_string();
        let stream = self.device.build_input_stream(
            &config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let audio_data = if mic_enabled.load(Ordering::Relaxed) {
                    encode_audio_samples(data, &encoding)
                } else {
                    // Mic is muted — send silence to keep the connection alive
                    vec![0u8; data.len() * encoded_sample_width(&encoding)]
                };

                if let Err(_e) = tx.send(audio_data) {
                    // Channel closed during shutdown, expected
                }
            },
            |err| error!("Audio stream error: {}", err),
            None,
        )?;

        Ok(stream)
    }
}

#[cfg(not(feature = "aec"))]
fn encoded_sample_width(encoding: &str) -> usize {
    match encoding {
        "linear16" => 2,
        "linear32" => 4,
        "mulaw" | "alaw" => 1,
        _ => unreachable!("audio encoding is validated by clap"),
    }
}

#[cfg(not(feature = "aec"))]
fn encode_audio_samples<T>(samples: &[T], encoding: &str) -> Vec<u8>
where
    T: cpal::Sample,
    f32: cpal::FromSample<T>,
{
    let mut buf = Vec::with_capacity(samples.len() * encoded_sample_width(encoding));
    for &sample in samples {
        let sample: f32 = cpal::Sample::from_sample(sample);
        match encoding {
            "linear16" => buf.extend_from_slice(
                &((sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes(),
            ),
            "linear32" => buf.extend_from_slice(
                &((sample.clamp(-1.0, 1.0) * i32::MAX as f32) as i32).to_le_bytes(),
            ),
            "mulaw" => buf.push(encode_mulaw(sample)),
            "alaw" => buf.push(encode_alaw(sample)),
            _ => unreachable!("audio encoding is validated by clap"),
        }
    }
    buf
}

#[cfg(not(feature = "aec"))]
fn encode_mulaw(sample: f32) -> u8 {
    const BIAS: i32 = 0x84;
    const CLIP: i32 = 32635;

    let mut sample = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i32;
    let sign = if sample < 0 { 0x80 } else { 0 };
    if sample < 0 {
        sample = -sample;
    }
    sample = sample.min(CLIP) + BIAS;

    let mut exponent = 7u8;
    let mut mask = 0x4000;
    while exponent > 0 && sample & mask == 0 {
        exponent -= 1;
        mask >>= 1;
    }
    let mantissa = (sample >> (exponent + 3)) & 0x0f;

    (!(sign | ((exponent as i32) << 4) | mantissa)) as u8
}

#[cfg(not(feature = "aec"))]
fn encode_alaw(sample: f32) -> u8 {
    let sample = (sample.clamp(-1.0, 1.0) * 32767.0) as i16;
    let sign = if sample < 0 { 0x80 } else { 0 };
    let magnitude = sample.unsigned_abs().min(32767);
    if magnitude < 256 {
        (sign | ((magnitude >> 4) as u8)) ^ 0x55
    } else {
        let exponent = (15 - magnitude.leading_zeros()).min(7) as u8;
        let mantissa = ((magnitude >> (exponent - 3)) & 0x0f) as u8;
        (sign | ((exponent << 4) | mantissa)) ^ 0x55
    }
}

enum PlaybackCommand {
    Audio { generation: u64, data: Vec<u8> },
    Clear { generation: u64 },
}

#[derive(Clone)]
struct PlaybackControl {
    tx: std_mpsc::Sender<PlaybackCommand>,
    generation: Arc<AtomicU64>,
}

impl PlaybackControl {
    fn channel() -> (Self, std_mpsc::Receiver<PlaybackCommand>) {
        let (tx, rx) = std_mpsc::channel();
        (
            Self {
                tx,
                generation: Arc::new(AtomicU64::new(0)),
            },
            rx,
        )
    }

    fn play_audio(&self, data: Vec<u8>) -> Result<(), std_mpsc::SendError<PlaybackCommand>> {
        let generation = self.generation.load(Ordering::Acquire);
        self.tx.send(PlaybackCommand::Audio { generation, data })
    }

    fn clear(&self) {
        let generation = self
            .generation
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        let _ = self.tx.send(PlaybackCommand::Clear { generation });
    }
}

#[cfg(not(feature = "aec"))]
struct AudioPlayer {
    _stream_handle: OutputStream,
    sink: Arc<Sink>,
    mic_enabled: Arc<AtomicBool>,
    mute_on_playback: bool,
}

#[cfg(feature = "aec")]
type AudioPlayer = audio_aec::AudioPlayer;

#[cfg(not(feature = "aec"))]
impl AudioPlayer {
    fn new(
        mic_enabled: Arc<AtomicBool>,
        mute_on_playback: bool,
        suppress_drop_message: bool,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let mut stream_handle = rodio::OutputStreamBuilder::open_default_stream()
            .map_err(|e| format!("Failed to create audio output stream: {}", e))?;
        if suppress_drop_message {
            stream_handle.log_on_drop(false);
        }
        let sink = Arc::new(Sink::connect_new(&stream_handle.mixer()));

        if mute_on_playback {
            // Background thread polls the sink to detect when audio finishes and
            // re-enables the microphone after a short silence period.
            let mic_enabled_clone = Arc::clone(&mic_enabled);
            let sink_clone = Arc::clone(&sink);
            std::thread::spawn(move || {
                let mut playback_ended_at: Option<Instant> = None;

                loop {
                    std::thread::sleep(Duration::from_millis(50));

                    let is_playing = !sink_clone.empty();

                    if is_playing {
                        // Audio is actively playing — keep mic disabled and reset timer
                        if mic_enabled_clone.load(Ordering::Relaxed) {
                            mic_enabled_clone.store(false, Ordering::Relaxed);
                            debug!("🎤 Microphone disabled — audio playing");
                        }
                        playback_ended_at = None;
                    } else {
                        // Sink is empty (no audio playing)
                        match playback_ended_at {
                            None => {
                                // If mic is still disabled, audio just finished — start the silence timer
                                if !mic_enabled_clone.load(Ordering::Relaxed) {
                                    playback_ended_at = Some(Instant::now());
                                    debug!("🔊 Audio playback ended, waiting 600ms before re-enabling mic");
                                }
                            }
                            Some(ended_at) => {
                                if ended_at.elapsed() >= Duration::from_millis(600) {
                                    mic_enabled_clone.store(true, Ordering::Relaxed);
                                    debug!("🎤 Microphone re-enabled after 600ms of silence");
                                    playback_ended_at = None;
                                }
                            }
                        }
                    }
                }
            });
        }

        Ok(AudioPlayer {
            _stream_handle: stream_handle,
            sink,
            mic_enabled,
            mute_on_playback,
        })
    }

    fn clear(&self) {
        self.sink.clear();
    }

    fn play_audio(&self, audio_data: Vec<u8>) -> Result<(), Box<dyn std::error::Error>> {
        debug!(
            "🔊 Received audio data for playback: {} bytes",
            audio_data.len()
        );

        if audio_data.is_empty() {
            return Ok(());
        }

        // Disable microphone immediately so we don't capture our own output
        if self.mute_on_playback {
            self.mic_enabled.store(false, Ordering::Relaxed);
        }

        // Convert linear16 PCM bytes to f32 samples for rodio
        let mut samples = Vec::with_capacity(audio_data.len() / 2);
        for chunk in audio_data.chunks_exact(2) {
            let sample = i16::from_le_bytes([chunk[0], chunk[1]]);
            samples.push(sample as f32 / i16::MAX as f32);
        }

        self.sink.append(PCMSource::new(samples, 24000, 1));

        Ok(())
    }
}

// Custom PCM source for rodio
#[cfg(not(feature = "aec"))]
struct PCMSource {
    samples: std::vec::IntoIter<f32>,
    sample_rate: u32,
    channels: u16,
}

#[cfg(not(feature = "aec"))]
impl PCMSource {
    fn new(samples: Vec<f32>, sample_rate: u32, channels: u16) -> Self {
        Self {
            samples: samples.into_iter(),
            sample_rate,
            channels,
        }
    }
}

#[cfg(not(feature = "aec"))]
impl Iterator for PCMSource {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        self.samples.next()
    }
}

#[cfg(not(feature = "aec"))]
impl Source for PCMSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

async fn connect_to_voice_agent(
    api_key: &str,
    endpoint: &str,
    _sample_rate: u32,
    _channels: u16,
    verbose: bool,
    console_diagnostics: bool,
) -> Result<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    Box<dyn std::error::Error>,
> {
    let url = Url::parse(format!("{0}/v1/agent/converse", endpoint).as_str())?;

    if verbose && console_diagnostics {
        info!("Voice Agent WebSocket URL: {}", url);
        info!(
            "Voice Agent WebSocket request headers: Authorization: Token <redacted>, Host: {}, Upgrade: websocket, Connection: Upgrade, Sec-WebSocket-Key: <redacted>, Sec-WebSocket-Version: 13",
            url.host_str().unwrap_or("agent.deepgram.com")
        );
    }

    let request = tokio_tungstenite::tungstenite::handshake::client::Request::get(url.as_str())
        .header("Authorization", format!("Token {}", api_key))
        .header("Host", url.host_str().unwrap_or("agent.deepgram.com"))
        .header("Upgrade", "websocket")
        .header("Connection", "Upgrade")
        .header(
            "Sec-WebSocket-Key",
            tokio_tungstenite::tungstenite::handshake::client::generate_key(),
        )
        .header("Sec-WebSocket-Version", "13")
        .body(())?;

    if console_diagnostics {
        debug!("Connecting to Deepgram Voice Agent WebSocket...");
    }
    let upgrade_started_at = Instant::now();
    let (ws_stream, _response) = match connect_async(request).await {
        Ok(result) => result,
        Err(error) => {
            if console_diagnostics {
                debug!(
                    "Voice Agent HTTP-to-WebSocket upgrade failed after {} ms",
                    upgrade_started_at.elapsed().as_millis()
                );
            }
            return Err(error.into());
        }
    };
    if console_diagnostics {
        debug!(
            "Voice Agent HTTP-to-WebSocket upgrade completed in {} ms",
            upgrade_started_at.elapsed().as_millis()
        );
    }
    if console_diagnostics {
        debug!("Connected to Deepgram Voice Agent successfully");
    }

    Ok(ws_stream)
}

struct SpeakArgs<'a> {
    provider: &'a str,
    model: &'a str,
    model_id: &'a str,
    language_code: &'a str,
    voice_id: Option<&'a str>,
    eleven_labs_api_key: Option<String>,
}

struct ListenArgs<'a> {
    provider: &'a str,
    model: &'a str,
    version: Option<&'a str>,
    language: &'a str,
    language_hints: &'a [String],
    keyterms: &'a [String],
    eot_threshold: Option<f32>,
    eager_eot_threshold: Option<f32>,
    smart_format: Option<bool>,
}

fn listen_language_for_model(model: &str, language: &str) -> Option<String> {
    if model.to_ascii_lowercase().starts_with("flux-") {
        None
    } else {
        Some(language.to_string())
    }
}

fn cleaned_values(values: &[String]) -> Vec<String> {
    values
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(|value| value.to_string())
        .collect()
}

/// Deepgram Voice Agent selects Flux through V2 and Aura through V1.
/// See https://developers.deepgram.com/docs/voice-agent-tts-models.
fn deepgram_speak_version(model: &str) -> Option<&'static str> {
    if model.starts_with("flux-") {
        Some("v2")
    } else if model.starts_with("aura-") {
        Some("v1")
    } else {
        None
    }
}

fn create_agent_config(
    audio_encoding: &str,
    sample_rate: u32,
    listen: ListenArgs<'_>,
    speak: SpeakArgs<'_>,
    think_type: &str,
    think_model: &str,
    think_temperature: Option<f32>,
    think_endpoint: Option<&str>,
    think_headers: &[String],
    think_credentials_type: Option<&str>,
    think_aws_region: Option<&str>,
    think_aws_access_key_id: Option<&str>,
    think_aws_secret_access_key: Option<&str>,
    think_aws_session_token: Option<&str>,
    prompt: Option<&str>,
    enable_sample_functions: bool,
    think_live: Option<ThinkLiveConfig>,
    function_initial_agent_filler: bool,
    function_agent_filler_max_count: Option<u32>,
    function_agent_filler_interval_ms: Option<u32>,
) -> VoiceAgentConfig {
    // Parse think headers from "key=value" format
    let mut headers = std::collections::HashMap::new();
    for header in think_headers {
        if let Some((key, value)) = header.split_once('=') {
            headers.insert(key.to_string(), value.to_string());
        }
    }

    // Create endpoint config if think_endpoint is provided
    let endpoint_config = think_endpoint.map(|url| ThinkEndpointConfig {
        url: url.to_string(),
        headers,
    });

    // Custom Google endpoints must not carry a model in the settings JSON — the
    // model belongs in the endpoint URL path (e.g. ".../models/<model>:streamGenerateContent"),
    // and Stem rejects Settings that specify both.
    if think_type == "google" && think_endpoint.is_some() && !think_model.is_empty() {
        log::warn!(
            "--think-model is ignored for a custom Google endpoint; include the model in --think-endpoint instead (e.g. '.../models/{think_model}:streamGenerateContent?alt=sse')"
        );
    }
    let think_model_for_settings = if think_type == "google" && think_endpoint.is_some() {
        None
    } else if think_model.is_empty() {
        None
    } else {
        Some(think_model.to_string())
    };

    // Build speak config based on provider type
    let speak_config = match speak.provider {
        "eleven_labs" => {
            let voice_id = speak.voice_id.unwrap_or("rachel");
            let endpoint_url = format!(
                "wss://api.elevenlabs.io/v1/text-to-speech/{}/multi-stream-input",
                voice_id
            );
            let mut speak_headers = std::collections::HashMap::new();
            if let Some(key) = speak.eleven_labs_api_key {
                speak_headers.insert("xi-api-key".to_string(), key);
            }
            SpeakConfig {
                provider: SpeakProviderConfig {
                    provider_type: "eleven_labs".to_string(),
                    version: None,
                    model: None,
                    model_id: Some(speak.model_id.to_string()),
                    language_code: Some(speak.language_code.to_string()),
                },
                endpoint: Some(SpeakEndpointConfig {
                    url: endpoint_url,
                    headers: speak_headers,
                }),
            }
        }
        "deepgram" => SpeakConfig {
            provider: SpeakProviderConfig {
                provider_type: "deepgram".to_string(),
                version: Some(
                    deepgram_speak_version(speak.model)
                        .expect("Deepgram speak model is validated before creating Settings")
                        .to_string(),
                ),
                model: Some(speak.model.to_string()),
                model_id: None,
                language_code: None,
            },
            endpoint: None,
        },
        _ => unreachable!("speak provider is validated before creating Settings"),
    };

    VoiceAgentConfig {
        message_type: "Settings".to_string(),
        tags: vec!["demo".to_string(), "voice_agent".to_string()],
        audio: AudioSettings {
            input: AudioInputConfig {
                encoding: audio_encoding.to_string(),
                sample_rate,
            },
            output: AudioOutputConfig {
                encoding: "linear16".to_string(),
                sample_rate: 24000,
                container: "none".to_string(),
            },
        },
        agent: AgentConfiguration::Inline(AgentSettings {
            listen: ListenConfig {
                provider: ListenProviderConfig {
                    provider_type: listen.provider.to_string(),
                    model: listen.model.to_string(),
                    version: listen.version.map(|version| version.to_string()),
                    language: listen_language_for_model(listen.model, listen.language),
                    language_hints: cleaned_values(listen.language_hints),
                    keyterms: cleaned_values(listen.keyterms),
                    eot_threshold: listen.eot_threshold,
                    eager_eot_threshold: listen.eager_eot_threshold,
                    smart_format: listen.smart_format,
                },
            },
            think: ThinkConfig {
                provider: ThinkProviderConfig {
                    provider_type: think_type.to_string(),
                    model: think_model_for_settings,
                    temperature: think_temperature,
                    credentials: (think_type == "aws_bedrock")
                        .then(|| {
                            think_credentials_type
                                .or(think_aws_region)
                                .or(think_aws_access_key_id)
                                .or(think_aws_secret_access_key)
                                .or(think_aws_session_token)
                                .map(|_| ThinkCredentials {
                                    credential_type: think_credentials_type
                                        .unwrap_or("iam")
                                        .to_string(),
                                    region: think_aws_region.unwrap_or_default().to_string(),
                                    access_key_id: think_aws_access_key_id
                                        .unwrap_or_default()
                                        .to_string(),
                                    secret_access_key: think_aws_secret_access_key
                                        .unwrap_or_default()
                                        .to_string(),
                                    session_token: think_aws_session_token.map(str::to_string),
                                })
                        })
                        .flatten(),
                },
                prompt: Some(prompt.unwrap_or(DEFAULT_SYSTEM_PROMPT).to_string()),
                functions: if enable_sample_functions {
                    sample_functions(
                        function_initial_agent_filler,
                        function_agent_filler_max_count,
                        function_agent_filler_interval_ms,
                    )
                } else {
                    Vec::new()
                },
                endpoint: endpoint_config,
            },
            think_live,
            speak: speak_config,
        }),
    }
}

fn config_from_options(
    options: &LaunchOptions,
    sample_rate: u32,
    eleven_labs_api_key: Option<String>,
) -> VoiceAgentConfig {
    create_agent_config(
        &options.audio_encoding,
        sample_rate,
        ListenArgs {
            provider: &options.listen_provider,
            model: &options.listen_model,
            version: options.listen_version.as_deref(),
            language: &options.listen_language,
            language_hints: &options.language_hints,
            keyterms: &options.listen_keyterms,
            eot_threshold: options.listen_eot_threshold,
            eager_eot_threshold: options.listen_eager_eot_threshold,
            smart_format: options.listen_smart_format,
        },
        SpeakArgs {
            provider: &options.speak_provider,
            model: &options.speak_model,
            model_id: &options.speak_model_id,
            language_code: &options.speak_language_code,
            voice_id: options.speak_voice_id.as_deref(),
            eleven_labs_api_key,
        },
        &options.think_type,
        &options.think_model,
        options.think_temperature,
        options.think_endpoint.as_deref(),
        &options.think_header,
        options.think_credentials_type.as_deref(),
        options.think_aws_region.as_deref(),
        options.think_aws_access_key_id.as_deref(),
        options.think_aws_secret_access_key.as_deref(),
        options.think_aws_session_token.as_deref(),
        options.prompt.as_deref(),
        options.enable_sample_functions,
        think_live_config(options),
        options.function_initial_agent_filler,
        options.function_agent_filler_max_count,
        options.function_agent_filler_interval_ms,
    )
}

fn think_live_config(options: &LaunchOptions) -> Option<ThinkLiveConfig> {
    options.think_live.then(|| ThinkLiveConfig {
        provider: ThinkLiveProviderConfig {
            provider_type: "deepgram".to_string(),
            version: "v1".to_string(),
            agent_backchannel_sensitivity: options.think_live_backchannel_sensitivity,
            presence_check_max_count: options.think_live_presence_check_max_count,
            presence_check_interval_ms: options.think_live_presence_check_interval_ms,
            frustration_max_count: options.think_live_frustration_max_count,
            restricted_terms: cleaned_values(&options.think_live_restricted_terms),
        },
    })
}

fn think_live_provider_json(options: &LaunchOptions) -> Option<serde_json::Value> {
    think_live_config(options).map(|config| serde_json::to_value(config.provider).unwrap())
}

fn validate_think_live_options(options: &LaunchOptions) -> Result<(), Box<dyn std::error::Error>> {
    let has_think_live_parameters = options.think_live_backchannel_sensitivity.is_some()
        || options.think_live_presence_check_max_count.is_some()
        || options.think_live_presence_check_interval_ms.is_some()
        || options.think_live_frustration_max_count.is_some()
        || !options.think_live_restricted_terms.is_empty();
    if has_think_live_parameters && !options.think_live {
        return Err("Think Live options require --think-live".into());
    }
    if let Some(sensitivity) = options.think_live_backchannel_sensitivity {
        if !sensitivity.is_finite() || !(0.0..=1.0).contains(&sensitivity) {
            return Err("--think-live-backchannel-sensitivity must be from 0 through 1".into());
        }
    }
    if let Some(interval) = options.think_live_presence_check_interval_ms {
        if !(1..=60_000).contains(&interval) {
            return Err(
                "--think-live-presence-check-interval-ms must be from 1 through 60000".into(),
            );
        }
    }
    let has_function_filler = options.function_initial_agent_filler
        || options.function_agent_filler_max_count.is_some()
        || options.function_agent_filler_interval_ms.is_some();
    if has_function_filler && !options.enable_sample_functions {
        return Err("Sample-function filler options require --enable-sample-functions".into());
    }
    if has_function_filler && !options.think_live {
        return Err("Sample-function filler options require --think-live".into());
    }
    if options.function_agent_filler_max_count.unwrap_or(0) > 0 {
        if let Some(interval) = options.function_agent_filler_interval_ms {
            if !(1_000..=60_000).contains(&interval) {
                return Err("--function-agent-filler-interval-ms must be from 1000 through 60000 when additional filler is enabled".into());
            }
        }
    }
    Ok(())
}

fn voice_agent_input_sample_rate(device_sample_rate: u32) -> u32 {
    #[cfg(feature = "aec")]
    {
        let _ = device_sample_rate;
        aec::VOICE_AGENT_SAMPLE_RATE
    }
    #[cfg(not(feature = "aec"))]
    {
        device_sample_rate
    }
}

#[cfg(feature = "aec")]
fn validate_aec_options(options: &LaunchOptions) -> Result<(), Box<dyn std::error::Error>> {
    if options.audio_encoding != "linear16" {
        return Err("AEC builds require --audio-encoding linear16".into());
    }
    Ok(())
}

#[cfg(not(feature = "aec"))]
fn validate_aec_options(_options: &LaunchOptions) -> Result<(), Box<dyn std::error::Error>> {
    Ok(())
}

fn validate_think_options(options: &LaunchOptions) -> Result<(), Box<dyn std::error::Error>> {
    // AWS_* environment variables may be present in a developer shell even
    // when another think provider is explicitly selected. Provider-specific
    // credentials must not override the selected provider.
    if options.think_type != "aws_bedrock" {
        return Ok(());
    }

    let has_bedrock_credentials = options.think_credentials_type.is_some()
        || options.think_aws_region.is_some()
        || options.think_aws_access_key_id.is_some()
        || options.think_aws_secret_access_key.is_some()
        || options.think_aws_session_token.is_some();

    if has_bedrock_credentials && options.think_type != "aws_bedrock" {
        return Err("AWS Bedrock credentials require --think-type aws_bedrock".into());
    }

    if options.think_endpoint.as_deref().is_none_or(str::is_empty) {
        return Err("AWS Bedrock requires --think-endpoint".into());
    }

    let missing = [
        (
            "--think-credentials-type",
            options.think_credentials_type.is_none(),
        ),
        ("--think-aws-region", options.think_aws_region.is_none()),
        (
            "--think-aws-access-key-id",
            options.think_aws_access_key_id.is_none(),
        ),
        (
            "--think-aws-secret-access-key",
            options.think_aws_secret_access_key.is_none(),
        ),
    ];
    if let Some((name, _)) = missing.iter().find(|(_, missing)| *missing) {
        return Err(format!("AWS Bedrock requires {name}").into());
    }

    if options.think_credentials_type.as_deref() == Some("sts")
        && options.think_aws_session_token.is_none()
    {
        return Err("AWS STS credentials require --think-aws-session-token".into());
    }

    Ok(())
}

fn validate_speak_options(options: &LaunchOptions) -> Result<(), Box<dyn std::error::Error>> {
    match options.speak_provider.as_str() {
        "eleven_labs" => Ok(()),
        "deepgram" if deepgram_speak_version(&options.speak_model).is_some() => Ok(()),
        "deepgram" => Err("Deepgram TTS requires an Aura or Flux model identifier".into()),
        other => Err(format!(
            "unsupported speak provider: {other}; expected deepgram or eleven_labs"
        )
        .into()),
    }
}

fn load_eleven_labs_api_key(
    options: &LaunchOptions,
) -> Result<Option<String>, Box<dyn std::error::Error>> {
    if options.speak_provider == "eleven_labs" {
        Ok(Some(env::var("ELEVEN_LABS_API_KEY").map_err(|_| {
            "ELEVEN_LABS_API_KEY environment variable not set (required for eleven_labs speak provider)"
        })?))
    } else {
        Ok(None)
    }
}

#[derive(Debug, Deserialize)]
struct CreateAgentConfigResponse {
    agent_id: String,
}

#[derive(Debug, Deserialize)]
struct ProjectsResponse {
    projects: Vec<ProjectSummary>,
}

#[derive(Debug, Deserialize)]
struct ProjectSummary {
    project_id: String,
    name: String,
}

fn log_api_request(
    verbose: bool,
    method: &reqwest::Method,
    url: &str,
    payload: Option<&serde_json::Value>,
) {
    if verbose {
        info!("API request: {} {}", method, url);
        info!(
            "API request headers: Authorization: Token <redacted>{}",
            if payload.is_some() {
                ", Content-Type: application/json"
            } else {
                ""
            }
        );
        info!(
            "API payload: {}",
            payload
                .map(|value| value.to_string())
                .unwrap_or_else(|| "<none>".to_string())
        );
    }
}

async fn resolve_project_id(
    api_key: &str,
    requested_project_id: Option<&str>,
    verbose: bool,
) -> Result<String, Box<dyn std::error::Error>> {
    if let Some(project_id) = requested_project_id {
        return Ok(project_id.to_string());
    }

    let url = "https://api.deepgram.com/v1/projects";
    log_api_request(verbose, &reqwest::Method::GET, url, None);
    let response = reqwest::Client::new()
        .get(url)
        .header(reqwest::header::AUTHORIZATION, format!("Token {api_key}"))
        .send()
        .await?;
    let status = response.status();
    let body = response.text().await?;
    if !status.is_success() {
        return Err(format!("Deepgram project listing failed ({status}): {body}").into());
    }

    let projects: ProjectsResponse = serde_json::from_str(&body)
        .map_err(|error| format!("invalid response from project API: {error}; body: {body}"))?;
    select_default_project_id(&projects.projects)
}

fn select_default_project_id(
    projects: &[ProjectSummary],
) -> Result<String, Box<dyn std::error::Error>> {
    let project = projects
        .first()
        .ok_or("the API key has access to no Deepgram projects")?;
    debug!(
        "Using the first Deepgram project returned by the List Projects API: {} ({})",
        project.name, project.project_id
    );
    Ok(project.project_id.clone())
}

async fn create_reusable_agent_config(
    api_key: &str,
    project_id: &str,
    config: &VoiceAgentConfig,
    name: &str,
    verbose: bool,
) -> Result<String, Box<dyn std::error::Error>> {
    let agent = match &config.agent {
        AgentConfiguration::Inline(agent) => agent,
        AgentConfiguration::Reference(_) => {
            return Err("cannot create a configuration that is already an agent reference".into())
        }
    };

    if agent
        .think
        .endpoint
        .as_ref()
        .is_some_and(|endpoint| !endpoint.headers.is_empty())
        || agent
            .speak
            .endpoint
            .as_ref()
            .is_some_and(|endpoint| !endpoint.headers.is_empty())
    {
        return Err(
            "cannot create agent configurations containing provider headers; headers may contain secrets"
                .into(),
        );
    }

    if agent.think.provider.credentials.is_some() {
        return Err(
            "cannot create reusable agent configurations containing AWS credentials; use an inline Voice Agent launch"
                .into(),
        );
    }

    let request = serde_json::json!({
        "config": serde_json::to_string(agent)?,
        "metadata": { "name": name },
    });
    let url = format!("https://api.deepgram.com/v1/projects/{project_id}/agents");
    log_api_request(verbose, &reqwest::Method::POST, &url, Some(&request));
    let response = reqwest::Client::new()
        .post(url)
        .header(reqwest::header::AUTHORIZATION, format!("Token {api_key}"))
        .json(&request)
        .send()
        .await?;
    let status = response.status();
    let body = response.text().await?;
    if !status.is_success() {
        return Err(
            format!("Deepgram agent configuration create failed ({status}): {body}").into(),
        );
    }

    let result: CreateAgentConfigResponse = serde_json::from_str(&body).map_err(|error| {
        format!("invalid response from agent configuration API: {error}; body: {body}")
    })?;
    Ok(result.agent_id)
}

async fn delete_agent_config(
    api_key: &str,
    project_id: &str,
    agent_id: &str,
    verbose: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let url = format!("https://api.deepgram.com/v1/projects/{project_id}/agents/{agent_id}");
    log_api_request(verbose, &reqwest::Method::DELETE, &url, None);
    let response = reqwest::Client::new()
        .delete(url)
        .header(reqwest::header::AUTHORIZATION, format!("Token {api_key}"))
        .send()
        .await?;
    let status = response.status();
    let body = response.text().await?;
    if !status.is_success() {
        return Err(
            format!("Deepgram agent configuration deletion failed ({status}): {body}").into(),
        );
    }
    Ok(())
}

async fn delete_agent_configuration(
    args: ConfigDeleteArgs,
) -> Result<(), Box<dyn std::error::Error>> {
    let api_key = env::var("DEEPGRAM_API_KEY")
        .map_err(|_| "DEEPGRAM_API_KEY environment variable not set")?;
    let project_id = resolve_project_id(&api_key, args.project_id.as_deref(), args.verbose).await?;

    if !args.yes {
        print!(
            "Delete reusable agent configuration '{}' from project '{}' [y/N]? ",
            args.agent_config_id, project_id
        );
        io::stdout().flush()?;
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            println!("Deletion cancelled.");
            return Ok(());
        }
    }

    delete_agent_config(&api_key, &project_id, &args.agent_config_id, args.verbose).await?;
    println!(
        "Deleted reusable agent configuration {}",
        args.agent_config_id
    );
    Ok(())
}

fn parse_variable_value(raw: &str) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    Ok(serde_json::from_str(raw).unwrap_or_else(|_| serde_json::Value::String(raw.to_string())))
}

fn print_json_response(body: &str) {
    match serde_json::from_str::<serde_json::Value>(body) {
        Ok(value) => println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_else(|_| body.to_string())
        ),
        Err(_) if !body.is_empty() => println!("{body}"),
        Err(_) => {}
    }
}

fn redact_voice_agent_credentials(config: &VoiceAgentConfig) -> serde_json::Value {
    redact_voice_agent_json(
        serde_json::to_value(config).expect("voice agent config should serialize"),
    )
}

fn redact_voice_agent_json(mut value: serde_json::Value) -> serde_json::Value {
    if let Some(credentials) = value
        .get_mut("agent")
        .and_then(|agent| agent.get_mut("think"))
        .and_then(|think| think.get_mut("provider"))
        .and_then(|provider| provider.get_mut("credentials"))
        .and_then(|credentials| credentials.as_object_mut())
    {
        for key in ["access_key_id", "secret_access_key", "session_token"] {
            if credentials.contains_key(key) {
                credentials.insert(key.to_string(), serde_json::json!("<redacted>"));
            }
        }
    }

    if let Some(headers) = value
        .get_mut("agent")
        .and_then(|agent| agent.get_mut("think"))
        .and_then(|think| think.get_mut("endpoint"))
        .and_then(|endpoint| endpoint.get_mut("headers"))
        .and_then(|headers| headers.as_object_mut())
    {
        let sensitive_headers: Vec<String> = headers
            .keys()
            .filter(|key| {
                let normalized = key.to_ascii_lowercase().replace('_', "-");
                normalized == "authorization"
                    || normalized == "proxy-authorization"
                    || normalized.contains("api-key")
                    || normalized.contains("token")
                    || normalized.contains("secret")
                    || normalized.contains("credential")
            })
            .cloned()
            .collect();
        for key in sensitive_headers {
            headers.insert(key, serde_json::json!("<redacted>"));
        }
    }

    value
}

fn settings_json_for_diagnostics(settings_json: &str) -> String {
    serde_json::from_str::<serde_json::Value>(settings_json)
        .map(redact_voice_agent_json)
        .and_then(|value| serde_json::to_string_pretty(&value))
        .unwrap_or_else(|_| settings_json.to_string())
}

fn print_settings_json_for_validation_error(settings_json: &str) {
    let pretty_json = settings_json_for_diagnostics(settings_json);
    let use_color = io::stderr().is_terminal()
        && env::var_os("NO_COLOR").is_none()
        && env::var("TERM").as_deref() != Ok("dumb");
    let pretty_json = if use_color {
        colorize_json(&pretty_json)
    } else {
        pretty_json
    };
    let heading = if use_color {
        "\x1b[1;36mVoice Agent Settings JSON (credential values redacted):\x1b[0m"
    } else {
        "Voice Agent Settings JSON (credential values redacted):"
    };
    let mut output = format!("\r\n{heading}\r\n");
    for line in pretty_json.lines() {
        output.push_str(line);
        output.push_str("\r\n");
    }

    let mut stderr = io::stderr().lock();
    if let Err(error) = stderr.write_all(output.as_bytes()) {
        error!("Failed to print Voice Agent Settings JSON: {error}");
    } else if let Err(error) = stderr.flush() {
        error!("Failed to flush Voice Agent Settings JSON: {error}");
    }
}

fn colorize_json(json: &str) -> String {
    const RESET: &str = "\x1b[0m";
    const KEY: &str = "\x1b[96m";
    const STRING: &str = "\x1b[92m";
    const NUMBER: &str = "\x1b[93m";
    const LITERAL: &str = "\x1b[95m";
    const PUNCTUATION: &str = "\x1b[90m";

    let bytes = json.as_bytes();
    let mut output = String::with_capacity(json.len() + json.len() / 3);
    let mut index = 0;

    while index < bytes.len() {
        match bytes[index] {
            b'"' => {
                let start = index;
                index += 1;
                let mut escaped = false;
                while index < bytes.len() {
                    match bytes[index] {
                        b'\\' if !escaped => escaped = true,
                        b'"' if !escaped => {
                            index += 1;
                            break;
                        }
                        _ => escaped = false,
                    }
                    index += 1;
                }

                let next_non_whitespace = bytes[index..]
                    .iter()
                    .find(|byte| !byte.is_ascii_whitespace());
                let color = if next_non_whitespace == Some(&b':') {
                    KEY
                } else {
                    STRING
                };
                output.push_str(color);
                output.push_str(&json[start..index]);
                output.push_str(RESET);
            }
            b'0'..=b'9' | b'-' => {
                let start = index;
                while index < bytes.len()
                    && matches!(bytes[index], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    index += 1;
                }
                output.push_str(NUMBER);
                output.push_str(&json[start..index]);
                output.push_str(RESET);
            }
            b't' if json[index..].starts_with("true") => {
                output.push_str(LITERAL);
                output.push_str("true");
                output.push_str(RESET);
                index += 4;
            }
            b'f' if json[index..].starts_with("false") => {
                output.push_str(LITERAL);
                output.push_str("false");
                output.push_str(RESET);
                index += 5;
            }
            b'n' if json[index..].starts_with("null") => {
                output.push_str(LITERAL);
                output.push_str("null");
                output.push_str(RESET);
                index += 4;
            }
            b'{' | b'}' | b'[' | b']' | b',' | b':' => {
                output.push_str(PUNCTUATION);
                output.push(bytes[index] as char);
                output.push_str(RESET);
                index += 1;
            }
            _ => {
                let character = json[index..]
                    .chars()
                    .next()
                    .expect("index remains inside the JSON string");
                output.push(character);
                index += character.len_utf8();
            }
        }
    }

    output
}

async fn agent_variable_request(
    method: reqwest::Method,
    url: String,
    api_key: &str,
    payload: Option<serde_json::Value>,
    verbose: bool,
) -> Result<String, Box<dyn std::error::Error>> {
    log_api_request(verbose, &method, &url, payload.as_ref());
    let client = reqwest::Client::new();
    let mut request = client
        .request(method, url)
        .header(reqwest::header::AUTHORIZATION, format!("Token {api_key}"));
    if let Some(payload) = payload {
        request = request.json(&payload);
    }
    let response = request.send().await?;
    let status = response.status();
    let body = response.text().await?;
    if !status.is_success() {
        return Err(format!("Deepgram agent variable request failed ({status}): {body}").into());
    }
    Ok(body)
}

fn agent_variables_url(project_id: &str, variable_id: Option<&str>) -> String {
    match variable_id {
        Some(variable_id) => format!(
            "https://api.deepgram.com/v1/projects/{project_id}/agent-variables/{variable_id}"
        ),
        None => format!("https://api.deepgram.com/v1/projects/{project_id}/agent-variables"),
    }
}

async fn create_agent_variable(
    args: ConfigVariableCreateArgs,
) -> Result<(), Box<dyn std::error::Error>> {
    let api_key = env::var("DEEPGRAM_API_KEY")
        .map_err(|_| "DEEPGRAM_API_KEY environment variable not set")?;
    let verbose = args.project.verbose;
    let project_id =
        resolve_project_id(&api_key, args.project.project_id.as_deref(), verbose).await?;
    let value = parse_variable_value(&args.value)?;
    let body = agent_variable_request(
        reqwest::Method::POST,
        agent_variables_url(&project_id, None),
        &api_key,
        Some(serde_json::json!({
            "key": args.key,
            "value": value,
            "is_sensitive": false
        })),
        verbose,
    )
    .await?;
    print_json_response(&body);
    Ok(())
}

async fn list_agent_variables(
    args: ConfigVariableProjectArgs,
) -> Result<(), Box<dyn std::error::Error>> {
    let api_key = env::var("DEEPGRAM_API_KEY")
        .map_err(|_| "DEEPGRAM_API_KEY environment variable not set")?;
    let verbose = args.verbose;
    let project_id = resolve_project_id(&api_key, args.project_id.as_deref(), verbose).await?;
    let body = agent_variable_request(
        reqwest::Method::GET,
        agent_variables_url(&project_id, None),
        &api_key,
        None,
        verbose,
    )
    .await?;
    print_json_response(&body);
    Ok(())
}

async fn get_agent_variable(args: ConfigVariableGetArgs) -> Result<(), Box<dyn std::error::Error>> {
    let api_key = env::var("DEEPGRAM_API_KEY")
        .map_err(|_| "DEEPGRAM_API_KEY environment variable not set")?;
    let verbose = args.project.verbose;
    let project_id =
        resolve_project_id(&api_key, args.project.project_id.as_deref(), verbose).await?;
    let body = agent_variable_request(
        reqwest::Method::GET,
        agent_variables_url(&project_id, Some(&args.variable_id)),
        &api_key,
        None,
        verbose,
    )
    .await?;
    print_json_response(&body);
    Ok(())
}

async fn update_agent_variable(
    args: ConfigVariableUpdateArgs,
) -> Result<(), Box<dyn std::error::Error>> {
    let api_key = env::var("DEEPGRAM_API_KEY")
        .map_err(|_| "DEEPGRAM_API_KEY environment variable not set")?;
    let verbose = args.project.verbose;
    let project_id =
        resolve_project_id(&api_key, args.project.project_id.as_deref(), verbose).await?;
    let value = parse_variable_value(&args.value)?;
    let body = agent_variable_request(
        reqwest::Method::PATCH,
        agent_variables_url(&project_id, Some(&args.variable_id)),
        &api_key,
        Some(serde_json::json!({"value": value})),
        verbose,
    )
    .await?;
    print_json_response(&body);
    Ok(())
}

async fn delete_agent_variable(
    args: ConfigVariableDeleteArgs,
) -> Result<(), Box<dyn std::error::Error>> {
    let api_key = env::var("DEEPGRAM_API_KEY")
        .map_err(|_| "DEEPGRAM_API_KEY environment variable not set")?;
    let verbose = args.project.verbose;
    let project_id =
        resolve_project_id(&api_key, args.project.project_id.as_deref(), verbose).await?;
    if !args.yes {
        print!(
            "Delete agent template variable '{}' from project '{}' [y/N]? ",
            args.variable_id, project_id
        );
        io::stdout().flush()?;
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            println!("Deletion cancelled.");
            return Ok(());
        }
    }

    agent_variable_request(
        reqwest::Method::DELETE,
        agent_variables_url(&project_id, Some(&args.variable_id)),
        &api_key,
        None,
        verbose,
    )
    .await?;
    println!("Deleted agent template variable {}", args.variable_id);
    Ok(())
}

async fn handle_voice_agent_responses(
    mut ws_receiver: futures_util::stream::SplitStream<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
    >,
    playback: PlaybackControl,
    mic_enabled: Arc<AtomicBool>,
    mute_on_playback: bool,
    verbose: bool,
    function_response_tx: mpsc::UnboundedSender<String>,
    json_logger: Option<Arc<tokio::sync::Mutex<json_logging::JsonPayloadLogger>>>,
    settings_json: String,
) {
    let mut settings_applied = false;
    while let Some(message) = ws_receiver.next().await {
        match message {
            Ok(Message::Text(text)) => {
                if let Some(logger) = &json_logger {
                    if let Err(error) = logger.lock().await.record("SERVER", &text) {
                        error!("Failed to write Voice Agent JSON log: {}", error);
                    }
                }
                match serde_json::from_str::<VoiceAgentResponse>(&text) {
                    Ok(response) => {
                        debug!("📨 Message Type: {}", response.message_type);

                        match response.message_type.as_str() {
                            "ConversationText" => {
                                let role = response
                                    .data
                                    .get("role")
                                    .and_then(|r| r.as_str())
                                    .unwrap_or("");
                                let content = response
                                    .data
                                    .get("content")
                                    .and_then(|c| c.as_str())
                                    .unwrap_or("");
                                let behavior = response
                                    .data
                                    .get("conversational_behavior")
                                    .and_then(|value| value.as_str())
                                    .unwrap_or("default");
                                match role {
                                    "user" => info!("👤 You: {}", content),
                                    "assistant" if behavior != "default" => {
                                        info!("🤖 Agent ({}): {}", behavior, content)
                                    }
                                    "assistant" => info!("🤖 Agent: {}", content),
                                    _ => debug!("ConversationText ({}): {}", role, content),
                                }
                            }
                            "FrustrationDetected" => {
                                let count = response
                                    .data
                                    .get("count")
                                    .and_then(|value| value.as_u64())
                                    .unwrap_or(0);
                                let escalated = response
                                    .data
                                    .get("escalated")
                                    .and_then(|value| value.as_bool())
                                    .unwrap_or(false);
                                if escalated {
                                    warn!("Think Live detected frustration (count {count}); escalation threshold reached");
                                } else {
                                    info!("Think Live detected frustration (count {count})");
                                }
                            }
                            "ThinkLiveUpdated" => info!("Think Live settings updated"),
                            "AgentThinking" => {
                                debug!("🤔 Agent is thinking...");
                            }
                            "AgentStartedSpeaking" => {
                                playback.clear();
                                debug!("🗣️ Agent is speaking...");
                            }
                            "UserStartedSpeaking" => {
                                playback.clear();
                                debug!("🎙️ User started speaking");
                            }
                            "AgentAudioDone" => {
                                debug!("🔊 Agent audio done");
                            }
                            "EndOfTurn" => log_end_of_turn(&response.data),
                            "TurnInfo"
                                if response.data.get("event").and_then(|value| value.as_str())
                                    == Some("EndOfTurn") =>
                            {
                                log_end_of_turn(&response.data);
                            }
                            "Welcome" => {
                                let request_id = response
                                    .data
                                    .get("request_id")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("");
                                debug!("👋 Connected: request_id={}", request_id);
                                if verbose {
                                    info!("Request ID: {}", request_id);
                                }
                            }
                            "SettingsApplied" => {
                                settings_applied = true;
                                debug!("✅ Settings applied");
                            }
                            "Error" => {
                                let desc = response
                                    .data
                                    .get("description")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("unknown");
                                let code = response
                                    .data
                                    .get("code")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("");
                                error!("❌ Agent error [{}]: {}", code, desc);
                                if !settings_applied {
                                    print_settings_json_for_validation_error(&settings_json);
                                }
                            }
                            "Warning" => {
                                let desc = response
                                    .data
                                    .get("description")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("unknown");
                                let code = response
                                    .data
                                    .get("code")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("");
                                log::warn!("⚠️ Agent warning [{}]: {}", code, desc);
                            }
                            "FunctionCallRequest" => {
                                let functions = response
                                    .data
                                    .get("functions")
                                    .and_then(|f| f.as_array())
                                    .cloned()
                                    .unwrap_or_default();

                                for function in functions {
                                    let id = function
                                        .get("id")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or_default()
                                        .to_string();
                                    let name = function
                                        .get("name")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or_default()
                                        .to_string();
                                    let arguments = function
                                        .get("arguments")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("{}");
                                    let client_side = function
                                        .get("client_side")
                                        .and_then(|v| v.as_bool())
                                        .unwrap_or(false);

                                    if !client_side {
                                        debug!(
                                            "Ignoring server-side function call request: {}",
                                            name
                                        );
                                        continue;
                                    }

                                    info!("🔧 Function call: {}({})", name, arguments);
                                    if name == "wait_a_few_seconds" {
                                        let response_tx = function_response_tx.clone();
                                        tokio::spawn(async move {
                                            tokio::time::sleep(std::time::Duration::from_secs(3))
                                                .await;
                                            let function_response = serde_json::json!({
                                                "type": "FunctionCallResponse",
                                                "id": id,
                                                "name": name,
                                                "content": serde_json::json!({
                                                    "message": "Finished waiting after three seconds."
                                                }).to_string(),
                                            });
                                            if let Err(error) =
                                                response_tx.send(function_response.to_string())
                                            {
                                                error!(
                                                    "Failed to queue delayed function response: {}",
                                                    error
                                                );
                                            }
                                        });
                                        continue;
                                    }
                                    let content = execute_sample_function(&name, arguments);

                                    let function_response = serde_json::json!({
                                        "type": "FunctionCallResponse",
                                        "id": id,
                                        "name": name,
                                        "content": content,
                                    });
                                    match serde_json::to_string(&function_response) {
                                        Ok(text) => {
                                            if let Err(e) = function_response_tx.send(text) {
                                                error!(
                                                    "Failed to queue function call response: {}",
                                                    e
                                                );
                                            }
                                        }
                                        Err(e) => {
                                            error!(
                                                "Failed to serialize function call response: {}",
                                                e
                                            );
                                        }
                                    }
                                }
                            }
                            _ => {
                                debug!(
                                    "📄 {}: {}",
                                    response.message_type,
                                    serde_json::to_string_pretty(&response.data)
                                        .unwrap_or_default()
                                );
                            }
                        }
                    }
                    Err(e) => {
                        error!("Failed to parse response: {}", e);
                        debug!("📨 Raw response: {}", text);
                    }
                }
            }
            Ok(Message::Binary(data)) => {
                debug!("🔊 Received binary audio data: {} bytes", data.len());
                if mute_on_playback {
                    mic_enabled.store(false, Ordering::Relaxed);
                    debug!("🎤 Microphone disabled immediately upon receiving binary audio");
                }

                // Handle binary audio data directly
                if let Err(e) = playback.play_audio(data.to_vec()) {
                    error!("Failed to send binary audio to player: {}", e);
                }
            }
            Ok(Message::Close(frame)) => {
                debug!("📨 WebSocket connection closed");
                if let Some(frame) = frame {
                    debug!("Close frame: code={}, reason={}", frame.code, frame.reason);
                }
                break;
            }
            Ok(Message::Ping(_)) => {
                debug!("📨 Received ping");
            }
            Ok(Message::Pong(_)) => {
                debug!("📨 Received pong");
            }
            Err(e) => {
                error!("WebSocket error: {}", e);
                break;
            }
            _ => {}
        }
    }
}

fn log_end_of_turn(data: &serde_json::Value) {
    let trigger = data.get("trigger").and_then(|value| value.as_str());
    let transcript = data.get("transcript").and_then(|value| value.as_str());

    match (trigger, transcript) {
        (Some(trigger), Some(transcript)) => {
            info!("🛑 End of turn ({trigger}): {transcript}");
        }
        (Some(trigger), None) => info!("🛑 End of turn ({trigger})"),
        (None, Some(transcript)) => info!("🛑 End of turn: {transcript}"),
        (None, None) => info!("🛑 End of turn"),
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Initialize logging; defaults to "info" but RUST_LOG overrides (e.g. RUST_LOG=debug)
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .target(env_logger::Target::Stdout)
        .format_suffix("\r\n")
        .init();

    dotenvy::dotenv().ok();

    let args = Args::parse();
    match args.command {
        None => run_voice_agent(args.launch, None).await,
        Some(Command::Config { command }) => match command {
            ConfigCommand::Create(create) => create_agent_configuration(create).await,
            ConfigCommand::Use(use_config) => {
                run_voice_agent(use_config.launch, Some(use_config.agent_config_id)).await
            }
            ConfigCommand::Delete(delete) => delete_agent_configuration(delete).await,
            ConfigCommand::Variable { command } => match command {
                ConfigVariableCommand::Create(create) => create_agent_variable(create).await,
                ConfigVariableCommand::List(list) => list_agent_variables(list).await,
                ConfigVariableCommand::Get(get) => get_agent_variable(get).await,
                ConfigVariableCommand::Update(update) => update_agent_variable(update).await,
                ConfigVariableCommand::Delete(delete) => delete_agent_variable(delete).await,
            },
        },
        Some(Command::Tui { launch, project_id }) => tui::run(launch, project_id).await,
    }
}

async fn create_agent_configuration(
    args: ConfigCreateArgs,
) -> Result<(), Box<dyn std::error::Error>> {
    validate_aec_options(&args.launch)?;
    validate_think_options(&args.launch)?;
    validate_think_live_options(&args.launch)?;
    validate_speak_options(&args.launch)?;
    let api_key = env::var("DEEPGRAM_API_KEY")
        .map_err(|_| "DEEPGRAM_API_KEY environment variable not set")?;
    let project_id =
        resolve_project_id(&api_key, args.project_id.as_deref(), args.launch.verbose).await?;
    let eleven_labs_api_key = load_eleven_labs_api_key(&args.launch)?;
    let audio_capture = AudioCapture::new(args.launch.audio_sample_rate)?;
    let sample_rate = audio_capture.config.sample_rate.0;
    let config = config_from_options(
        &args.launch,
        voice_agent_input_sample_rate(sample_rate),
        eleven_labs_api_key,
    );
    let agent_id = create_reusable_agent_config(
        &api_key,
        &project_id,
        &config,
        &args.name,
        args.launch.verbose,
    )
    .await?;
    println!(
        "Saved reusable agent configuration '{}' as {}",
        args.name, agent_id
    );
    Ok(())
}

async fn run_voice_agent(
    args: LaunchOptions,
    agent_config_id: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    // Load environment variables

    validate_aec_options(&args)?;
    validate_think_options(&args)?;
    validate_think_live_options(&args)?;
    validate_speak_options(&args)?;

    let api_key = env::var("DEEPGRAM_API_KEY")
        .map_err(|_| "DEEPGRAM_API_KEY environment variable not set")?;

    let mut json_logger = args
        .json_log
        .as_deref()
        .map(json_logging::JsonPayloadLogger::open)
        .transpose()?;
    if let Some(logger) = &json_logger {
        info!(
            "Logging Voice Agent JSON messages to {}",
            logger.path().display()
        );
    }

    // Load Eleven Labs API key if using eleven_labs speak provider
    let eleven_labs_api_key = load_eleven_labs_api_key(&args)?;

    info!("Starting Deepgram Voice Agent...");
    debug!("Using endpoint: {}", args.endpoint);

    // Initialize audio capture
    let audio_capture = AudioCapture::new(args.audio_sample_rate)?;
    let sample_rate = audio_capture.config.sample_rate.0;
    let channels = audio_capture.config.channels;

    debug!(
        "Audio config - Sample rate: {} Hz, Channels: {}",
        sample_rate, channels
    );

    // Create microphone control flag - start with mic enabled
    let mic_enabled = Arc::new(AtomicBool::new(true));

    // AEC output is bounded so backpressure cannot grow memory or block a
    // device callback. The legacy path retains its existing unbounded queue.
    #[cfg(feature = "aec")]
    let (audio_tx, mut audio_rx) = mpsc::channel::<Vec<u8>>(64);
    #[cfg(not(feature = "aec"))]
    let (audio_tx, mut audio_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let (playback_control, playback_rx) = PlaybackControl::channel();

    // Channel for outbound text messages (e.g. FunctionCallResponse) generated
    // while handling WebSocket responses, forwarded to the socket alongside audio.
    let (function_response_tx, mut function_response_rx) = mpsc::unbounded_channel::<String>();

    let mute_on_playback = args.mic_mute;
    #[cfg(feature = "aec")]
    info!("AEC enabled; microphone capture remains active during speaker playback");
    if !mute_on_playback {
        info!("Microphone muting during playback is disabled");
    }

    #[cfg(feature = "aec")]
    let aec_worker = aec::AecWorker::spawn(args.aec_delay_ms, audio_tx.clone())?;
    #[cfg(feature = "aec")]
    let aec_sender_for_player = aec_worker.sender();
    #[cfg(feature = "aec")]
    let aec_shutdown = aec_worker.stop_handle();

    // Initialize audio player in a separate thread
    let mic_enabled_for_player = Arc::clone(&mic_enabled);
    let player_generation = Arc::clone(&playback_control.generation);
    std::thread::spawn(move || {
        #[cfg(feature = "aec")]
        let audio_player = match AudioPlayer::new(
            aec_sender_for_player,
            Arc::clone(&player_generation),
            mic_enabled_for_player,
            mute_on_playback,
            true,
        ) {
            Ok(player) => player,
            Err(e) => {
                error!("Failed to create AEC speaker output: {}", e);
                return;
            }
        };
        #[cfg(not(feature = "aec"))]
        let audio_player = match AudioPlayer::new(mic_enabled_for_player, mute_on_playback, false) {
            Ok(player) => player,
            Err(e) => {
                error!("Failed to create audio player: {}", e);
                return;
            }
        };

        let mut active_generation = player_generation.load(Ordering::Acquire);
        for command in playback_rx {
            let current_generation = player_generation.load(Ordering::Acquire);
            if current_generation != active_generation {
                audio_player.clear();
                active_generation = current_generation;
            }
            match command {
                PlaybackCommand::Clear { generation } => {
                    if generation >= active_generation {
                        audio_player.clear();
                        active_generation = generation;
                    }
                }
                PlaybackCommand::Audio { generation, data } if generation == active_generation => {
                    #[cfg(feature = "aec")]
                    let result = audio_player.play_audio(data, generation);
                    #[cfg(not(feature = "aec"))]
                    let result = audio_player.play_audio(data);
                    if let Err(e) = result {
                        #[cfg(feature = "aec")]
                        audio_aec::log_playback_error(e.as_ref());
                        #[cfg(not(feature = "aec"))]
                        error!("Failed to play audio: {}", e);
                    }
                }
                PlaybackCommand::Audio { .. } => {}
            }
        }
    });

    #[cfg(not(feature = "aec"))]
    let _stream =
        audio_capture.start_capture(audio_tx, Arc::clone(&mic_enabled), &args.audio_encoding)?;

    let mut audio_writer = args
        .save_audio
        .as_ref()
        .map(|path| {
            File::create(path)
                .map(BufWriter::new)
                .map_err(|error| format!("failed to open audio capture file {:?}: {error}", path))
        })
        .transpose()?;
    if let Some(path) = args.save_audio.as_ref() {
        info!("Saving encoded microphone audio to {}", path.display());
    }

    let wire_sample_rate = voice_agent_input_sample_rate(sample_rate);
    let mut config = config_from_options(&args, wire_sample_rate, eleven_labs_api_key);
    if let Some(agent_id) = agent_config_id {
        config.agent = AgentConfiguration::Reference(agent_id.to_string());
    }

    // Connect to Deepgram Voice Agent
    let mut ws_stream = connect_to_voice_agent(
        &api_key,
        &args.endpoint,
        wire_sample_rate,
        channels,
        args.verbose,
        true,
    )
    .await?;

    // Deepgram requires the server's Welcome message before receiving Settings.
    let welcome_message = ws_stream
        .next()
        .await
        .ok_or("Voice Agent connection closed before Welcome message")??;
    if let (Some(logger), Message::Text(text)) = (&mut json_logger, &welcome_message) {
        logger.record("SERVER", text)?;
    }
    let welcome = match welcome_message {
        Message::Text(text) => serde_json::from_str::<VoiceAgentResponse>(&text)
            .map_err(|error| format!("invalid Voice Agent Welcome message: {error}"))?,
        message => {
            return Err(
                format!("expected Voice Agent Welcome message, received {message:?}").into(),
            )
        }
    };
    if welcome.message_type != "Welcome" {
        return Err(format!(
            "expected Voice Agent Welcome message, received {}",
            welcome.message_type
        )
        .into());
    }
    let request_id = welcome
        .data
        .get("request_id")
        .and_then(|value| value.as_str())
        .ok_or("Voice Agent Welcome message did not include request_id")?;
    debug!("👋 Connected: request_id={}", request_id);
    if args.verbose {
        info!("Request ID: {}", request_id);
    }

    // Send Settings configuration
    let config_json = serde_json::to_string(&config)?;
    debug!("📤 Sending Settings configuration to WebSocket...");

    if args.verbose {
        info!(
            "Voice Agent Settings payload: {}",
            redact_voice_agent_credentials(&config)
        );
    }

    let (mut ws_sender, ws_receiver) = ws_stream.split();
    ws_sender
        .send(Message::Text(config_json.clone().into()))
        .await?;
    if let Some(logger) = &mut json_logger {
        logger.record("CLIENT", &config_json)?;
    }
    debug!("✅ Settings configuration sent successfully");

    // Wait a moment for configuration to be processed
    sleep(Duration::from_millis(500)).await;

    // Spawn task to handle WebSocket responses
    let playback_for_ws = playback_control.clone();
    let mic_enabled_for_ws = Arc::clone(&mic_enabled);
    let json_logger = json_logger.map(|logger| Arc::new(tokio::sync::Mutex::new(logger)));
    let response_json_logger = json_logger.clone();
    let response_settings_json = config_json.clone();
    let verbose = args.verbose;
    let force_end_turn_supported = args.listen_provider == "deepgram"
        && args.listen_model.starts_with("flux-")
        && args.listen_version.as_deref() == Some("v2");
    let mut response_handle = tokio::spawn(async move {
        handle_voice_agent_responses(
            ws_receiver,
            playback_for_ws,
            mic_enabled_for_ws,
            mute_on_playback,
            verbose,
            function_response_tx,
            response_json_logger,
            response_settings_json,
        )
        .await;
    });

    // Main loop: send audio data to WebSocket
    info!("🎤 Voice Agent is ready! Start speaking...");
    let keyboard_controls = cli_keyboard::KeyboardControls::start();
    if keyboard_controls.enabled {
        info!("Keyboard controls: f sends ForceEndTurn (Flux V2 only); Ctrl+C stops");
    } else {
        info!("Press Ctrl+C to stop");
    }

    #[cfg(feature = "aec")]
    let audio_aec_shutdown = aec_shutdown.clone();
    let mut audio_handle = tokio::spawn(async move {
        let mut packet_count = 0u64;
        let mut function_responses_closed = false;
        let mut keyboard_controls = keyboard_controls;
        let mut keyboard_controls_open = keyboard_controls.enabled;

        loop {
            tokio::select! {
                audio_data = audio_rx.recv() => {
                    let Some(audio_data) = audio_data else { break };
                    packet_count += 1;

                    if let Some(writer) = audio_writer.as_mut() {
                        if let Err(error) = writer.write_all(&audio_data) {
                            error!("Failed to save microphone audio: {}", error);
                            audio_writer = None;
                        }
                    }

                    // Send audio data as binary message
                    if let Err(e) = ws_sender.send(Message::Binary(audio_data.into())).await {
                        error!("❌ Failed to send audio data to WebSocket: {}", e);
                        break;
                    }

                    // Log every 100 packets to avoid spam
                    if packet_count % 100 == 0 {
                        debug!("📤 Sent {} audio packets to WebSocket", packet_count);
                    }
                }
                function_response = function_response_rx.recv(), if !function_responses_closed => {
                    match function_response {
                        Some(text) => {
                            debug!("📤 Sending function call response: {}", text);
                            if let Err(e) = ws_sender.send(Message::Text(text.clone().into())).await {
                                error!("❌ Failed to send function call response: {}", e);
                                break;
                            }
                            if let Some(logger) = &json_logger {
                                if let Err(e) = logger.lock().await.record("CLIENT", &text) {
                                    error!("Failed to write Voice Agent JSON log: {}", e);
                                    break;
                                }
                            }
                        }
                        None => function_responses_closed = true,
                    }
                }
                keyboard_command = keyboard_controls.commands.recv(), if keyboard_controls_open => {
                    match keyboard_command {
                        Some(cli_keyboard::KeyboardCommand::ForceEndTurn) => {
                            if !force_end_turn_supported {
                                warn!("ForceEndTurn requires --listen-provider deepgram, a Flux listen model, and --listen-version v2");
                                continue;
                            }

                            let text = serde_json::json!({"type": "ForceEndTurn"}).to_string();
                            if let Err(error) = ws_sender.send(Message::Text(text.clone().into())).await {
                                error!("Failed to send ForceEndTurn: {}", error);
                                break;
                            }
                            if let Some(logger) = &json_logger {
                                if let Err(error) = logger.lock().await.record("CLIENT", &text) {
                                    error!("Failed to write Voice Agent JSON log: {}", error);
                                    break;
                                }
                            }
                            info!("Sent ForceEndTurn");
                        }
                        Some(cli_keyboard::KeyboardCommand::Stop) => {
                            info!("Received Ctrl+C, shutting down...");
                            #[cfg(feature = "aec")]
                            audio_aec_shutdown.request_stop();
                            break;
                        }
                        None => keyboard_controls_open = false,
                    }
                }
            }
        }

        if let Some(mut writer) = audio_writer {
            if let Err(error) = writer.flush() {
                error!("Failed to flush microphone audio file: {}", error);
            }
        }
    });

    // Start AEC capture after the outbound receiver is polling so slow
    // WebSocket setup cannot fill the bounded AEC audio queue.
    #[cfg(feature = "aec")]
    let _aec_capture_stream = audio_aec::start_capture(
        &audio_capture,
        aec_worker.sender(),
        Arc::clone(&mic_enabled),
        mute_on_playback,
    )?;
    debug!("Audio capture started");

    // Wait for either task to complete or for Ctrl+C
    let mut response_completed = false;
    let mut audio_completed = false;
    tokio::select! {
        _ = &mut response_handle => {
            response_completed = true;
            debug!("Response handler completed");
        }
        _ = &mut audio_handle => {
            audio_completed = true;
            debug!("Audio handler completed");
        }
        _ = tokio::signal::ctrl_c() => {
            info!("Received Ctrl+C, shutting down...");
        }
    }

    if !response_completed {
        response_handle.abort();
        let _ = response_handle.await;
    }
    playback_control.clear();
    #[cfg(feature = "aec")]
    {
        drop(_aec_capture_stream);
        aec_shutdown.request_stop();
    }
    if !audio_completed {
        audio_handle.abort();
        let _ = audio_handle.await;
    }
    info!("🛑 Voice Agent stopped");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_for_listen_model(
        model: &str,
        smart_format: Option<bool>,
        language_hints: &[String],
    ) -> serde_json::Value {
        let keyterms: Vec<String> = Vec::new();
        let config = create_agent_config(
            "linear16",
            16000,
            ListenArgs {
                provider: "deepgram",
                model,
                version: None,
                language: "en",
                language_hints,
                keyterms: &keyterms,
                eot_threshold: None,
                eager_eot_threshold: None,
                smart_format,
            },
            SpeakArgs {
                provider: "deepgram",
                model: "aura-2-thalia-en",
                model_id: "eleven_turbo_v2_5",
                language_code: "en-US",
                voice_id: None,
                eleven_labs_api_key: None,
            },
            "open_ai",
            "gpt-4o-mini",
            None,
            None,
            &[],
            None,
            None,
            None,
            None,
            None,
            None,
            false,
            None,
            false,
            None,
            None,
        );

        serde_json::to_value(config).expect("settings config should serialize")
    }

    #[test]
    fn listen_language_is_omitted_for_flux_models() {
        let config = config_for_listen_model("flux-general-en", None, &[]);
        let provider = &config["agent"]["listen"]["provider"];

        assert!(provider.get("language").is_none());
    }

    #[test]
    fn listen_language_is_included_for_non_flux_models() {
        let config = config_for_listen_model("nova-3", None, &[]);
        let provider = &config["agent"]["listen"]["provider"];

        assert_eq!(provider["language"], "en");
    }

    #[test]
    fn smart_format_is_omitted_when_unspecified() {
        let config = config_for_listen_model("nova-3", None, &[]);
        let provider = &config["agent"]["listen"]["provider"];

        assert!(provider.get("smart_format").is_none());
    }

    #[test]
    fn smart_format_is_included_when_specified() {
        let config = config_for_listen_model("nova-3", Some(true), &[]);
        let provider = &config["agent"]["listen"]["provider"];

        assert_eq!(provider["smart_format"], true);
    }

    #[test]
    fn language_hints_are_omitted_when_unspecified() {
        let config = config_for_listen_model("nova-3", None, &[]);
        let provider = &config["agent"]["listen"]["provider"];

        assert!(provider.get("language_hints").is_none());
    }

    #[test]
    fn language_hints_are_included_when_specified() {
        let language_hints = vec!["en".to_string(), "es".to_string()];
        let config = config_for_listen_model("nova-3", None, &language_hints);
        let provider = &config["agent"]["listen"]["provider"];

        assert_eq!(provider["language_hints"], serde_json::json!(["en", "es"]));
    }

    #[test]
    fn language_hint_cli_accepts_comma_separated_values() {
        let args = Args::try_parse_from(["voice-agent", "--language-hint", "en,es"])
            .expect("language hint CSV should parse");

        assert_eq!(args.launch.language_hints, vec!["en", "es"]);
    }

    #[test]
    fn audio_options_accept_supported_encoding_and_sample_rate() {
        let args = Args::try_parse_from([
            "voice-agent",
            "--audio-encoding",
            "mulaw",
            "--audio-sample-rate",
            "8000",
            "--save-audio",
            "microphone.mulaw",
        ])
        .expect("audio options should parse");

        assert_eq!(args.launch.audio_encoding, "mulaw");
        assert_eq!(args.launch.audio_sample_rate, Some(8000));
        assert_eq!(
            args.launch.save_audio,
            Some(PathBuf::from("microphone.mulaw"))
        );
    }

    #[test]
    fn audio_sample_rate_defaults_to_operating_system_configuration() {
        let args =
            Args::try_parse_from(["voice-agent"]).expect("audio sample rate should be optional");

        assert_eq!(args.launch.audio_sample_rate, None);
    }

    #[test]
    fn explicit_non_bedrock_provider_ignores_aws_credentials() {
        let mut args = Args::try_parse_from(["voice-agent", "--think-type", "google"])
            .expect("Google think provider should parse");
        args.launch.think_aws_region = Some("us-east-2".to_string());
        args.launch.think_aws_access_key_id = Some("access-key".to_string());
        args.launch.think_aws_secret_access_key = Some("secret-key".to_string());
        args.launch.think_aws_session_token = Some("session-token".to_string());

        assert!(validate_think_options(&args.launch).is_ok());
    }

    #[test]
    fn google_settings_omit_aws_credentials() {
        let keyterms = Vec::new();
        let config = create_agent_config(
            "linear16",
            16000,
            ListenArgs {
                provider: "deepgram",
                model: "nova-3",
                version: None,
                language: "en",
                language_hints: &[],
                keyterms: &keyterms,
                eot_threshold: None,
                eager_eot_threshold: None,
                smart_format: None,
            },
            SpeakArgs {
                provider: "deepgram",
                model: "aura-2-thalia-en",
                model_id: "eleven_turbo_v2_5",
                language_code: "en-US",
                voice_id: None,
                eleven_labs_api_key: None,
            },
            "google",
            "gemini-2.5-flash",
            None,
            None,
            &[],
            Some("iam"),
            Some("us-east-2"),
            Some("access-key"),
            Some("secret-key"),
            Some("session-token"),
            None,
            false,
            None,
            false,
            None,
            None,
        );
        let config = serde_json::to_value(config).expect("settings should serialize");

        assert!(config["agent"]["think"]["provider"]
            .get("credentials")
            .is_none());
    }

    #[test]
    fn audio_encoding_uses_expected_sample_width() {
        assert_eq!(encoded_sample_width("linear16"), 2);
        assert_eq!(encoded_sample_width("linear32"), 4);
        assert_eq!(encoded_sample_width("mulaw"), 1);
        assert_eq!(encoded_sample_width("alaw"), 1);
    }

    #[test]
    fn mulaw_encoding_uses_standard_g711_values() {
        assert_eq!(encode_mulaw(0.0), 0xff);
        assert_eq!(encode_mulaw(1.0), 0x80);
        assert_eq!(encode_mulaw(-1.0), 0x00);
    }

    #[test]
    fn reusable_agent_reference_serializes_as_a_string() {
        let mut config = config_for_listen_model("nova-3", None, &[]);
        config["agent"] = serde_json::json!("a1b2c3d4-e5f6-7890-abcd-ef1234567890");

        assert_eq!(config["agent"], "a1b2c3d4-e5f6-7890-abcd-ef1234567890");
    }

    #[test]
    fn default_system_prompt_requests_concise_responses_without_markdown() {
        let config = config_for_listen_model("nova-3", None, &[]);

        assert_eq!(config["agent"]["think"]["prompt"], DEFAULT_SYSTEM_PROMPT);
        assert!(DEFAULT_SYSTEM_PROMPT.contains("Do not use Markdown formatting"));
    }

    #[test]
    fn deepgram_speak_provider_uses_documented_model_versions() {
        assert_eq!(deepgram_speak_version("flux-alexis-en"), Some("v2"));
        assert_eq!(deepgram_speak_version("aura-2-thalia-en"), Some("v1"));
        assert_eq!(deepgram_speak_version("not-a-deepgram-voice"), None);
    }

    #[test]
    fn verbose_settings_redact_google_api_key_header() {
        let mut config_value = config_for_listen_model("nova-3", None, &[]);
        config_value["agent"]["think"]["endpoint"] = serde_json::json!({
            "url": "https://generativelanguage.googleapis.com/",
            "headers": {
                "x-goog-api-key": "secret-gemini-key",
                "x-custom-header": "visible-value"
            }
        });
        let redacted = redact_voice_agent_json(config_value);

        assert_eq!(
            redacted["agent"]["think"]["endpoint"]["headers"]["x-goog-api-key"],
            "<redacted>"
        );
        assert_eq!(
            redacted["agent"]["think"]["endpoint"]["headers"]["x-custom-header"],
            "visible-value"
        );
    }

    #[test]
    fn config_create_is_a_subcommand() {
        let args = Args::try_parse_from([
            "voice-agent",
            "config",
            "create",
            "--project-id",
            "project",
            "--name",
            "support",
        ])
        .expect("config create should parse");

        assert!(matches!(
            args.command,
            Some(Command::Config {
                command: ConfigCommand::Create(_)
            })
        ));
    }

    #[test]
    fn config_use_accepts_a_positional_agent_id() {
        let args = Args::try_parse_from([
            "voice-agent",
            "config",
            "use",
            "a1b2c3d4-e5f6-7890-abcd-ef1234567890",
        ])
        .expect("config use should parse");

        assert!(matches!(
            args.command,
            Some(Command::Config {
                command: ConfigCommand::Use(ConfigUseArgs { agent_config_id, .. })
            }) if agent_config_id == "a1b2c3d4-e5f6-7890-abcd-ef1234567890"
        ));
    }

    #[test]
    fn config_delete_accepts_project_and_agent_id() {
        let args = Args::try_parse_from([
            "voice-agent",
            "config",
            "delete",
            "--project-id",
            "project",
            "--yes",
            "agent-id",
        ])
        .expect("config delete should parse");

        assert!(matches!(
            args.command,
            Some(Command::Config {
                command: ConfigCommand::Delete(ConfigDeleteArgs {
                    project_id,
                    agent_config_id,
                    yes: true,
                    ..
                })
            }) if project_id == Some("project".to_string()) && agent_config_id == "agent-id"
        ));
    }

    #[test]
    fn projects_response_deserializes_project_id_and_name() {
        let response: ProjectsResponse = serde_json::from_value(serde_json::json!({
            "projects": [{"project_id": "project", "name": "Support"}]
        }))
        .expect("project response should deserialize");

        assert_eq!(response.projects[0].project_id, "project");
        assert_eq!(response.projects[0].name, "Support");
    }

    #[test]
    fn default_project_selection_uses_the_first_list_projects_result() {
        let projects = vec![
            ProjectSummary {
                project_id: "first".into(),
                name: "First".into(),
            },
            ProjectSummary {
                project_id: "second".into(),
                name: "Second".into(),
            },
        ];
        assert_eq!(select_default_project_id(&projects).unwrap(), "first");
    }

    #[test]
    fn plain_text_variable_values_are_encoded_as_json_strings() {
        assert_eq!(
            parse_variable_value("Hello and welcome").expect("value should parse"),
            serde_json::json!("Hello and welcome")
        );
        assert_eq!(
            parse_variable_value("42").expect("JSON number should parse"),
            serde_json::json!(42)
        );
    }
}
