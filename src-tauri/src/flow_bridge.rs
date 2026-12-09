use crate::site_adapters::SiteAdapterConfig;
use crate::storage::GroupMediaAttachment;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use uuid::Uuid;

pub const FLOW_MEDIA_DIR_NAME: &str = "flow-media";
pub const FLOW_MAX_OUTPUTS: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowAction {
  Generate,
  NewProject,
  OpenProject,
  Status,
}

impl FlowAction {
  fn parse(raw: &str) -> Self {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
      "new_project" | "new" | "create_project" => Self::NewProject,
      "open_project" | "open" => Self::OpenProject,
      "status" | "inspect" | "check" => Self::Status,
      _ => Self::Generate,
    }
  }

  pub fn as_str(&self) -> &'static str {
    match self {
      Self::Generate => "generate",
      Self::NewProject => "new_project",
      Self::OpenProject => "open_project",
      Self::Status => "status",
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowMode {
  Auto,
  TextToVideo,
  FramesToVideo,
  IngredientsToVideo,
  TextToImage,
}

impl FlowMode {
  fn parse(raw: &str) -> Self {
    match raw.trim().to_ascii_lowercase().replace(['-', ' '], "_").as_str() {
      "text_to_video" | "t2v" | "video" => Self::TextToVideo,
      "frames_to_video" | "frame_to_video" | "frames" | "f2v" => Self::FramesToVideo,
      "ingredients_to_video" | "ingredients" | "i2v" => Self::IngredientsToVideo,
      "text_to_image" | "t2i" | "image" | "create_image" => Self::TextToImage,
      _ => Self::Auto,
    }
  }

  pub fn as_str(&self) -> &'static str {
    match self {
      Self::Auto => "auto",
      Self::TextToVideo => "text_to_video",
      Self::FramesToVideo => "frames_to_video",
      Self::IngredientsToVideo => "ingredients_to_video",
      Self::TextToImage => "text_to_image",
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowProjectTarget {
  Current,
  New,
  Url(String),
}

impl FlowProjectTarget {
  fn parse(raw: &str) -> Self {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("current") {
      return Self::Current;
    }
    if trimmed.eq_ignore_ascii_case("new") {
      return Self::New;
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
      return Self::Url(trimmed.to_string());
    }
    let clean_id = trimmed.trim_matches('/');
    if !clean_id.is_empty() && clean_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
      return Self::Url(format!("https://labs.google/fx/tools/flow/project/{clean_id}"));
    }
    Self::Current
  }

  pub fn as_js_value(&self) -> String {
    match self {
      Self::Current => "current".to_string(),
      Self::New => "new".to_string(),
      Self::Url(u) => u.clone(),
    }
  }

  pub fn is_new(&self) -> bool {
    matches!(self, Self::New)
  }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowRefSelector {
  Latest,
  All,
  Index(usize),
  NameOrUrl(String),
}

impl FlowRefSelector {
  fn parse(raw: &str) -> Option<Self> {
    let t = raw.trim();
    if t.is_empty() {
      return None;
    }
    if t.eq_ignore_ascii_case("latest") {
      return Some(Self::Latest);
    }
    if t.eq_ignore_ascii_case("all") {
      return Some(Self::All);
    }
    if let Ok(idx) = t.parse::<usize>() {
      return Some(Self::Index(idx));
    }
    Some(Self::NameOrUrl(t.to_string()))
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowFailureKind {
  QuotaExhausted,
  RateLimited,
  NeedsAuth,
  PolicyRejected,
  TransientError,
}

impl FlowFailureKind {
  pub fn should_failover(&self) -> bool {
    !matches!(self, Self::PolicyRejected)
  }

  pub fn label(&self) -> &'static str {
    match self {
      Self::QuotaExhausted => "quota_exhausted",
      Self::RateLimited => "rate_limited",
      Self::NeedsAuth => "needs_auth",
      Self::PolicyRejected => "policy_rejected",
      Self::TransientError => "transient_error",
    }
  }
}

#[derive(Debug, Clone)]
pub struct FlowRemoteCommand {
  pub action: FlowAction,
  pub project: FlowProjectTarget,
  pub mode: FlowMode,
  pub prompt: String,
  pub model: Option<String>,
  pub aspect_ratio: Option<String>,
  pub outputs: Option<u8>,
  pub reference_images: Vec<FlowRefSelector>,
  pub account: Option<String>,
  pub allow_failover: bool,
  pub return_to_sender: bool,
}

impl FlowRemoteCommand {
  pub fn default_generate(prompt: String, return_to_sender: bool) -> Self {
    Self {
      action: FlowAction::Generate,
      project: FlowProjectTarget::Current,
      mode: FlowMode::Auto,
      prompt,
      model: None,
      aspect_ratio: None,
      outputs: None,
      reference_images: Vec::new(),
      account: None,
      allow_failover: true,
      return_to_sender,
    }
  }
}

#[derive(Debug, Clone)]
pub struct FlowRefImage {
  pub filename: String,
  pub mime_type: String,
  pub bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct FlowTurnResult {
  pub text: String,
  pub media: Vec<GroupMediaAttachment>,
  #[allow(dead_code)]
  pub project_url: Option<String>,
  #[allow(dead_code)]
  pub return_to_sender: bool,
  #[allow(dead_code)]
  pub warnings: Vec<String>,
}

fn json_str_field(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
  for key in keys {
    if let Some(val) = obj.get(*key).and_then(|v| v.as_str()) {
      let trimmed = val.trim();
      if !trimmed.is_empty() {
        return Some(trimmed.to_string());
      }
    }
  }
  None
}

fn json_bool_field(obj: &serde_json::Map<String, Value>, keys: &[&str], default: bool) -> bool {
  for key in keys {
    if let Some(b) = obj.get(*key).and_then(|v| v.as_bool()) {
      return b;
    }
  }
  default
}

fn parse_flow_command_object(
  obj: &serde_json::Map<String, Value>,
  default_return_to_sender: bool,
) -> Option<FlowRemoteCommand> {
  let has_flow_key = obj.contains_key("prompt")
    || obj.contains_key("action")
    || obj.contains_key("mode")
    || obj.contains_key("project")
    || obj.contains_key("model")
    || obj.contains_key("aspectRatio")
    || obj.contains_key("aspect_ratio");
  if !has_flow_key {
    return None;
  }

  let action = json_str_field(obj, &["action"])
    .map(|s| FlowAction::parse(&s))
    .unwrap_or(FlowAction::Generate);
  let project = json_str_field(obj, &["project", "projectUrl", "project_url"])
    .map(|s| FlowProjectTarget::parse(&s))
    .unwrap_or(FlowProjectTarget::Current);
  let mode = json_str_field(obj, &["mode"])
    .map(|s| FlowMode::parse(&s))
    .unwrap_or(FlowMode::Auto);
  let prompt = json_str_field(obj, &["prompt", "text"]).unwrap_or_default();
  let model = json_str_field(obj, &["model"]);
  let aspect_ratio = json_str_field(obj, &["aspectRatio", "aspect_ratio"]);
  let outputs = obj
    .get("outputs")
    .or_else(|| obj.get("count"))
    .and_then(|v| v.as_u64())
    .map(|n| (n as u8).clamp(1, FLOW_MAX_OUTPUTS));

  let mut reference_images = Vec::new();
  if let Some(ref_val) = obj
    .get("referenceImages")
    .or_else(|| obj.get("reference_images"))
    .or_else(|| obj.get("refs"))
  {
    match ref_val {
      Value::Array(items) => {
        for item in items {
          if let Some(s) = item.as_str() {
            if let Some(sel) = FlowRefSelector::parse(s) {
              reference_images.push(sel);
            }
          } else if let Some(n) = item.as_u64() {
            reference_images.push(FlowRefSelector::Index(n as usize));
          }
        }
      }
      Value::String(s) => {
        if let Some(sel) = FlowRefSelector::parse(s) {
          reference_images.push(sel);
        }
      }
      _ => {}
    }
  }

  let account = json_str_field(obj, &["account", "targetAccount", "target_account"])
    .filter(|a| !a.eq_ignore_ascii_case("auto"));
  let allow_failover = json_bool_field(obj, &["allowFailover", "allow_failover"], true);
  let return_to_sender = json_bool_field(
    obj,
    &["returnToSender", "return_to_sender"],
    default_return_to_sender,
  );

  if matches!(action, FlowAction::Generate) && prompt.trim().is_empty() && reference_images.is_empty() {
    return None;
  }

  Some(FlowRemoteCommand {
    action,
    project,
    mode,
    prompt,
    model,
    aspect_ratio,
    outputs,
    reference_images,
    account,
    allow_failover,
    return_to_sender,
  })
}

fn extract_fenced_blocks(raw_text: &str) -> Vec<(String, String)> {
  let mut blocks = Vec::new();
  let mut lines = raw_text.lines().peekable();
  while let Some(line) = lines.next() {
    let trimmed = line.trim_start();
    if let Some(rest) = trimmed.strip_prefix("```") {
      let lang = rest.trim().to_ascii_lowercase();
      let mut body = String::new();
      for inner in lines.by_ref() {
        if inner.trim_start().starts_with("```") {
          break;
        }
        if !body.is_empty() {
          body.push('\n');
        }
        body.push_str(inner);
      }
      if !body.trim().is_empty() {
        blocks.push((lang, body));
      }
    }
  }
  blocks
}

pub fn has_flow_command_block(raw_text: &str) -> bool {
  for (lang, body) in extract_fenced_blocks(raw_text) {
    if lang == "flow-cmd" || lang == "flow" {
      return true;
    }
    if lang == "json" || lang.is_empty() {
      if let Ok(val) = serde_json::from_str::<Value>(body.trim()) {
        match val {
          Value::Object(ref map) if parse_flow_command_object(map, true).is_some() => return true,
          Value::Array(ref arr)
            if arr
              .iter()
              .any(|v| v.as_object().is_some_and(|m| parse_flow_command_object(m, true).is_some())) =>
          {
            return true
          }
          _ => {}
        }
      }
    }
  }
  false
}

pub fn strip_relay_headers_and_mentions(raw_text: &str) -> String {
  let mut body = raw_text.trim().to_string();
  if let Some(first_nl) = body.find('\n') {
    let first_line = body[..first_nl].trim();
    if first_line.starts_with("Please follow up on the previous relay result from ")
      && first_line.ends_with(':')
    {
      body = body[first_nl + 1..].trim().to_string();
    }
  }
  let mut tokens: Vec<&str> = body.split_whitespace().collect();
  while tokens.first().is_some_and(|t| t.starts_with('@') && t.len() > 1) {
    tokens.remove(0);
  }
  while tokens.last().is_some_and(|t| t.starts_with('@') && t.len() > 1) {
    tokens.pop();
  }
  let out = tokens.join(" ").trim().to_string();
  if out.is_empty() {
    body
  } else {
    out
  }
}

pub fn parse_flow_commands(raw_text: &str, default_return_to_sender: bool) -> Vec<FlowRemoteCommand> {
  let mut out = Vec::new();
  for (lang, body) in extract_fenced_blocks(raw_text) {
    if lang != "flow-cmd" && lang != "flow" && lang != "json" && !lang.is_empty() {
      continue;
    }
    let Ok(val) = serde_json::from_str::<Value>(body.trim()) else {
      continue;
    };
    match val {
      Value::Object(map) => {
        if let Some(cmd) = parse_flow_command_object(&map, default_return_to_sender) {
          out.push(cmd);
        }
      }
      Value::Array(arr) => {
        for item in arr {
          if let Some(map) = item.as_object() {
            if let Some(cmd) = parse_flow_command_object(map, default_return_to_sender) {
              out.push(cmd);
            }
          }
        }
      }
      _ => {}
    }
  }

  if !out.is_empty() {
    return out;
  }

  let fallback_prompt = strip_relay_headers_and_mentions(raw_text);
  if fallback_prompt.is_empty() {
    Vec::new()
  } else {
    vec![FlowRemoteCommand::default_generate(
      fallback_prompt,
      default_return_to_sender,
    )]
  }
}

pub fn classify_flow_error(raw_err: &str, state: &str) -> FlowFailureKind {
  let low = raw_err.to_ascii_lowercase();
  if state.eq_ignore_ascii_case("needs_auth")
    || low.contains("sign in")
    || low.contains("log in")
    || low.contains("unauthenticated")
    || low.contains("session expired")
    || low.contains("accounts.google.com")
  {
    return FlowFailureKind::NeedsAuth;
  }
  if low.contains("policy")
    || low.contains("violat")
    || low.contains("safety")
    || low.contains("prohibited")
    || low.contains("harmful")
    || low.contains("guidelines")
    || low.contains("blocked by content")
    || low.contains("unsafe")
  {
    return FlowFailureKind::PolicyRejected;
  }
  if low.contains("out of credits")
    || low.contains("insufficient credits")
    || low.contains("no credits")
    || low.contains("0 credits")
    || low.contains("quota exceeded")
    || low.contains("daily limit")
    || low.contains("monthly limit")
    || low.contains("credit limit")
  {
    return FlowFailureKind::QuotaExhausted;
  }
  if low.contains("429")
    || low.contains("too many requests")
    || low.contains("rate limit")
    || low.contains("concurrent")
    || low.contains("try again later")
    || low.contains("server busy")
  {
    return FlowFailureKind::RateLimited;
  }
  FlowFailureKind::TransientError
}

pub fn build_flow_capability_prompt(flow_aliases: &[String]) -> String {
  let aliases_hint = if flow_aliases.is_empty() {
    "@Flow".to_string()
  } else {
    format!("@Flow (auto-picks best account by AI credits) or specific account: {}", flow_aliases.iter().map(|a| format!("@{a}")).collect::<Vec<_>>().join(", "))
  };
  format!(
    "[Flow Remote Control Capabilities]\n\
    You can remotely operate Google Flow (Veo video & Imagen image generation) through this app.\n\
    - ONLY mention {aliases_hint} when you are ready to trigger generation now, AND include a ```flow-cmd JSON block (or JSON array for parallel multi-shot generation) containing a clean visual generation prompt in \"prompt\" (no conversational status notes).\n\
    - IMPORTANT: Do NOT mention @Flow or any Flow account @alias in your text if you are NOT issuing a ```flow-cmd``` block in the same reply, because mentioning it triggers Flow immediately.\n\
    - Schema fields: action (\"generate\"|\"new_project\"|\"open_project\"|\"status\"), project (\"current\"|\"new\"|URL), mode (\"auto\"|\"text_to_video\"|\"frames_to_video\"|\"ingredients_to_video\"|\"text_to_image\"), prompt, model (e.g. \"Veo 3 Fast\", \"Veo 3 Quality\", \"Imagen 4\"), aspectRatio (\"16:9\"|\"9:16\"|\"1:1\"), outputs (1..4), referenceImages ([\"latest\"] or [\"all\"]), account (\"auto\" or alias), returnToSender (true).\n\
    - Example:\n\
    @Flow\n\
    ```flow-cmd\n\
    {{\"action\":\"generate\",\"project\":\"new\",\"mode\":\"text_to_video\",\"model\":\"Veo 3 Fast\",\"aspectRatio\":\"16:9\",\"outputs\":1,\"prompt\":\"Cinematic drone shot over misty volcanic mountains at sunrise\",\"returnToSender\":true}}\n\
    ```\n\
    - When returnToSender is true, the app executes Flow, saves the media locally, and sends the rendered video/image back to you for review."
  )
}

pub fn flow_media_dir(app_data_dir: &Path) -> PathBuf {
  app_data_dir.join(FLOW_MEDIA_DIR_NAME)
}

pub fn sanitize_media_filename(name: &str) -> Option<String> {
  let clean = name.trim();
  if clean.is_empty()
    || clean.contains('/')
    || clean.contains('\\')
    || clean.contains("..")
    || clean.contains('\0')
  {
    return None;
  }
  Some(clean.to_string())
}

pub fn validate_flow_media_path(app_data_dir: &Path, raw_path: &str) -> Result<PathBuf, String> {
  let trimmed = raw_path.trim();
  if trimmed.is_empty() {
    return Err("Media file path cannot be empty".to_string());
  }
  let base_dir = flow_media_dir(app_data_dir);
  let canon_base = fs::canonicalize(&base_dir)
    .map_err(|_| "Local Flow media directory does not exist yet".to_string())?;
  let target = PathBuf::from(trimmed);
  let canon_target = fs::canonicalize(&target)
    .map_err(|e| format!("Local media file not found: {e}"))?;
  if !canon_target.starts_with(&canon_base) {
    return Err("Access denied: file is outside the managed Flow media folder".to_string());
  }
  if !canon_target.is_file() {
    return Err("Target media path is not a file".to_string());
  }
  Ok(canon_target)
}

pub fn ext_for_mime(mime_type: &str, kind: &str) -> &'static str {
  let low = mime_type.trim().to_ascii_lowercase();
  if low.contains("webm") {
    "webm"
  } else if low.contains("quicktime") || low.contains("mov") {
    "mov"
  } else if low.contains("mp4") || kind == "video" {
    "mp4"
  } else if low.contains("jpeg") || low.contains("jpg") {
    "jpg"
  } else if low.contains("webp") {
    "webp"
  } else if low.contains("gif") {
    "gif"
  } else {
    "png"
  }
}

pub fn mime_for_filename(filename: &str) -> &'static str {
  let low = filename.trim().to_ascii_lowercase();
  if low.ends_with(".mp4") {
    "video/mp4"
  } else if low.ends_with(".webm") {
    "video/webm"
  } else if low.ends_with(".mov") {
    "video/quicktime"
  } else if low.ends_with(".jpg") || low.ends_with(".jpeg") {
    "image/jpeg"
  } else if low.ends_with(".webp") {
    "image/webp"
  } else if low.ends_with(".gif") {
    "image/gif"
  } else if low.ends_with(".png") {
    "image/png"
  } else {
    "application/octet-stream"
  }
}

pub fn save_flow_media_bytes(
  app_data_dir: &Path,
  msg_id: &str,
  idx: usize,
  mime_type: &str,
  kind: &str,
  bytes: &[u8],
) -> Result<(PathBuf, String), String> {
  if bytes.is_empty() {
    return Err("Cannot save empty media file".to_string());
  }
  let dir = flow_media_dir(app_data_dir);
  fs::create_dir_all(&dir).map_err(|e| format!("Failed to create flow-media directory: {e}"))?;
  let ext = ext_for_mime(mime_type, kind);
  let short_id: String = msg_id
    .chars()
    .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
    .take(12)
    .collect();
  let ts = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .map(|d| d.as_millis())
    .unwrap_or(0);
  let uid: String = Uuid::new_v4().simple().to_string().chars().take(6).collect();
  let filename = format!("flow_{ts}_{short_id}_{idx}_{uid}.{ext}");
  let dest = dir.join(&filename);
  let tmp = dir.join(format!(".tmp_{filename}"));
  {
    let mut f = File::create(&tmp).map_err(|e| format!("Failed to create media file: {e}"))?;
    f.write_all(bytes)
      .map_err(|e| format!("Failed to write media file: {e}"))?;
    f.flush()
      .map_err(|e| format!("Failed to flush media file: {e}"))?;
  }
  fs::rename(&tmp, &dest).map_err(|e| format!("Failed to finalize media file: {e}"))?;
  Ok((dest, filename))
}

#[derive(Clone)]
pub struct LocalMediaServer {
  port: u16,
  token: String,
  media_dir: Arc<PathBuf>,
  _stop: Arc<Mutex<Option<tokio::sync::oneshot::Sender<()>>>>,
}

impl LocalMediaServer {
  pub fn start(app_data_dir: &Path) -> Result<Self, String> {
    let media_dir = flow_media_dir(app_data_dir);
    let _ = fs::create_dir_all(&media_dir);
    let std_listener = std::net::TcpListener::bind("127.0.0.1:0")
      .map_err(|e| format!("Failed to bind local media server: {e}"))?;
    std_listener
      .set_nonblocking(true)
      .map_err(|e| format!("Failed to configure local media listener: {e}"))?;
    let port = std_listener
      .local_addr()
      .map_err(|e| format!("Failed to read local media port: {e}"))?
      .port();
    let token = Uuid::new_v4().simple().to_string();
    let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel::<()>();
    let srv = Self {
      port,
      token: token.clone(),
      media_dir: Arc::new(media_dir),
      _stop: Arc::new(Mutex::new(Some(stop_tx))),
    };

    let dir_bg = Arc::clone(&srv.media_dir);
    let token_bg = token;
    tauri::async_runtime::spawn(async move {
      let Ok(listener) = TcpListener::from_std(std_listener) else {
        return;
      };
      loop {
        tokio::select! {
          _ = &mut stop_rx => break,
          accepted = listener.accept() => {
            let Ok((stream, _)) = accepted else {
              break;
            };
            let dir_req = Arc::clone(&dir_bg);
            let tok_req = token_bg.clone();
            tauri::async_runtime::spawn(async move {
              let _ = handle_media_http_conn(stream, &dir_req, &tok_req).await;
            });
          }
        }
      }
    });

    Ok(srv)
  }

  pub fn url_for_filename(&self, filename: &str) -> Option<String> {
    let clean = sanitize_media_filename(filename)?;
    Some(format!(
      "http://127.0.0.1:{}/media/{}/{}",
      self.port, self.token, clean
    ))
  }

  pub fn url_for_local_path(&self, app_data_dir: &Path, local_path: &str) -> Option<String> {
    let valid = validate_flow_media_path(app_data_dir, local_path).ok()?;
    let name = valid.file_name()?.to_str()?;
    self.url_for_filename(name)
  }
}

fn parse_byte_range(header_val: &str, total_len: u64) -> Option<(u64, u64)> {
  let raw = header_val.trim();
  let spec = raw.strip_prefix("bytes=")?.split(',').next()?.trim();
  let (start_str, end_str) = spec.split_once('-')?;
  if total_len == 0 {
    return None;
  }
  if start_str.is_empty() {
    let suffix = end_str.trim().parse::<u64>().ok()?;
    if suffix == 0 {
      return None;
    }
    let start = total_len.saturating_sub(suffix);
    return Some((start, total_len - 1));
  }
  let start = start_str.trim().parse::<u64>().ok()?;
  if start >= total_len {
    return None;
  }
  let end = if end_str.trim().is_empty() {
    total_len - 1
  } else {
    end_str.trim().parse::<u64>().ok()?.min(total_len - 1)
  };
  if start > end {
    None
  } else {
    Some((start, end))
  }
}

async fn handle_media_http_conn(
  mut stream: tokio::net::TcpStream,
  media_dir: &Path,
  expected_token: &str,
) -> std::io::Result<()> {
  let mut buf = vec![0u8; 8192];
  let n = tokio::time::timeout(std::time::Duration::from_secs(5), stream.read(&mut buf))
    .await
    .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "timeout"))??;
  if n == 0 {
    return Ok(());
  }
  let req_str = String::from_utf8_lossy(&buf[..n]);
  let mut lines = req_str.lines();
  let req_line = lines.next().unwrap_or("");
  let mut parts = req_line.split_whitespace();
  let method = parts.next().unwrap_or("");
  let target = parts.next().unwrap_or("");

  if method != "GET" && method != "HEAD" {
    stream
      .write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
      .await?;
    return Ok(());
  }

  let path_only = target.split('?').next().unwrap_or("");
  let Some(rest) = path_only.strip_prefix("/media/") else {
    stream
      .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
      .await?;
    return Ok(());
  };
  let Some((tok, raw_filename)) = rest.split_once('/') else {
    stream
      .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
      .await?;
    return Ok(());
  };
  if tok != expected_token {
    stream
      .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
      .await?;
    return Ok(());
  }
  let Some(filename) = sanitize_media_filename(raw_filename) else {
    stream
      .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
      .await?;
    return Ok(());
  };

  let Ok(canon_dir) = fs::canonicalize(media_dir) else {
    stream
      .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
      .await?;
    return Ok(());
  };
  let Ok(canon_file) = fs::canonicalize(canon_dir.join(&filename)) else {
    stream
      .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
      .await?;
    return Ok(());
  };
  if !canon_file.starts_with(&canon_dir) || !canon_file.is_file() {
    stream
      .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
      .await?;
    return Ok(());
  }

  let mut range_hdr: Option<String> = None;
  for hline in lines {
    if hline.trim().is_empty() {
      break;
    }
    if let Some((k, v)) = hline.split_once(':') {
      if k.trim().eq_ignore_ascii_case("range") {
        range_hdr = Some(v.trim().to_string());
      }
    }
  }

  let mut file = File::open(&canon_file)?;
  let total_len = file.metadata()?.len();
  let mime = mime_for_filename(&filename);

  if let Some(rh) = range_hdr {
    if let Some((start, end)) = parse_byte_range(&rh, total_len) {
      let chunk_len = end - start + 1;
      let header = format!(
        "HTTP/1.1 206 Partial Content\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{end}/{total_len}\r\nContent-Length: {chunk_len}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n"
      );
      stream.write_all(header.as_bytes()).await?;
      if method == "GET" {
        file.seek(SeekFrom::Start(start))?;
        let mut remaining = chunk_len;
        let mut copy_buf = vec![0u8; 65536];
        while remaining > 0 {
          let to_read = (remaining as usize).min(copy_buf.len());
          let rd = file.read(&mut copy_buf[..to_read])?;
          if rd == 0 {
            break;
          }
          stream.write_all(&copy_buf[..rd]).await?;
          remaining -= rd as u64;
        }
      }
      return Ok(());
    } else {
      let header = format!(
        "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total_len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
      );
      stream.write_all(header.as_bytes()).await?;
      return Ok(());
    }
  }

  let header = format!(
    "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nContent-Length: {total_len}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n"
  );
  stream.write_all(header.as_bytes()).await?;
  if method == "GET" {
    let mut copy_buf = vec![0u8; 65536];
    loop {
      let rd = file.read(&mut copy_buf)?;
      if rd == 0 {
        break;
      }
      stream.write_all(&copy_buf[..rd]).await?;
    }
  }
  Ok(())
}

#[cfg(desktop)]
pub fn build_flow_stage_file_chunk_js(
  job_id: &str,
  file_idx: usize,
  filename: &str,
  mime_type: &str,
  chunk_idx: usize,
  total_chunks: usize,
  chunk_b64: &str,
) -> String {
  let job_json = serde_json::to_string(job_id).unwrap_or_else(|_| "\"\"".to_string());
  let name_json = serde_json::to_string(filename).unwrap_or_else(|_| "\"ref.png\"".to_string());
  let mime_json = serde_json::to_string(mime_type).unwrap_or_else(|_| "\"image/png\"".to_string());
  let b64_json = serde_json::to_string(chunk_b64).unwrap_or_else(|_| "\"\"".to_string());
  r#"(() => {
  try {
    const jobId = __JOB_ID__;
    const fileIdx = __FILE_IDX__;
    const filename = __FILENAME__;
    const mimeType = __MIME__;
    const chunkIdx = __CHUNK_IDX__;
    const totalChunks = __TOTAL_CHUNKS__;
    const chunkB64 = __B64__;
    const br = (window.__maamFlowBridge = window.__maamFlowBridge || { jobs: {}, stagedChunks: {}, stagedFiles: {}, mediaFetch: {} });
    br.stagedChunks[jobId] = br.stagedChunks[jobId] || {};
    br.stagedChunks[jobId][fileIdx] = br.stagedChunks[jobId][fileIdx] || [];
    br.stagedChunks[jobId][fileIdx][chunkIdx] = chunkB64;
    if (chunkIdx + 1 >= totalChunks) {
      const fullB64 = br.stagedChunks[jobId][fileIdx].join('');
      delete br.stagedChunks[jobId][fileIdx];
      const bin = atob(fullB64);
      const bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      const file = new File([bytes], filename, { type: mimeType });
      br.stagedFiles[jobId] = br.stagedFiles[jobId] || [];
      br.stagedFiles[jobId][fileIdx] = file;
    }
    return JSON.stringify({ ok: true });
  } catch (err) {
    return JSON.stringify({ ok: false, error: String(err) });
  }
})()"#
    .replace("__JOB_ID__", &job_json)
    .replace("__FILE_IDX__", &file_idx.to_string())
    .replace("__FILENAME__", &name_json)
    .replace("__MIME__", &mime_json)
    .replace("__CHUNK_IDX__", &chunk_idx.to_string())
    .replace("__TOTAL_CHUNKS__", &total_chunks.to_string())
    .replace("__B64__", &b64_json)
}

#[cfg(desktop)]
pub fn build_flow_start_job_js(
  adapter: &SiteAdapterConfig,
  job_id: &str,
  cmd: &FlowRemoteCommand,
  expected_ref_count: usize,
) -> String {
  let adapter_json = serde_json::to_string(adapter).unwrap_or_else(|_| "{}".to_string());
  let job_json = serde_json::to_string(job_id).unwrap_or_else(|_| "\"\"".to_string());
  let cmd_json = serde_json::json!({
    "action": cmd.action.as_str(),
    "project": cmd.project.as_js_value(),
    "mode": cmd.mode.as_str(),
    "prompt": cmd.prompt,
    "model": cmd.model,
    "aspectRatio": cmd.aspect_ratio,
    "outputs": cmd.outputs,
    "expectedRefCount": expected_ref_count,
  })
  .to_string();

  r#"(() => {
  try {
    const adapter = __ADAPTER__;
    const jobId = __JOB_ID__;
    const cmd = __CMD__;
    const br = (window.__maamFlowBridge = window.__maamFlowBridge || { jobs: {}, stagedChunks: {}, stagedFiles: {}, mediaFetch: {} });
    const job = {
      state: 'running',
      step: 'Initializing Google Flow automation…',
      projectUrl: location.href,
      media: [],
      warnings: [],
      error: ''
    };
    br.jobs[jobId] = job;

    const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const queryAllDeep = (sel, root = document) => {
      const out = [];
      const seen = new Set();
      const visit = (node) => {
        if (!node || typeof node.querySelectorAll !== 'function') return;
        try {
          for (const el of node.querySelectorAll(sel)) {
            if (!seen.has(el)) { seen.add(el); out.push(el); }
          }
        } catch (_) {}
        try {
          for (const all of node.querySelectorAll('*')) {
            if (all.shadowRoot) visit(all.shadowRoot);
          }
        } catch (_) {}
      };
      visit(root);
      return out;
    };
    const isVis = (el, minW = 14, minH = 14) => {
      if (!el || !el.isConnected) return false;
      const r = el.getBoundingClientRect();
      if (r.width < minW || r.height < minH) return false;
      let cur = el;
      for (let d = 0; cur && cur.nodeType === 1 && d < 8; d++) {
        try {
          const st = getComputedStyle(cur);
          if (st.display === 'none' || st.visibility === 'hidden' || parseFloat(st.opacity) < 0.05) return false;
        } catch (_) {}
        cur = cur.parentElement;
      }
      return true;
    };
    const elText = (el) => ((el.innerText || el.textContent || el.getAttribute('aria-label') || el.getAttribute('title') || '') + '').replace(/\s+/g, ' ').trim();
    const clickEl = (el) => {
      try { el.scrollIntoView({ block: 'center', inline: 'center' }); } catch (_) {}
      try {
        el.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, cancelable: true }));
        el.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }));
        el.dispatchEvent(new MouseEvent('mouseup', { bubbles: true, cancelable: true }));
        el.click();
        return true;
      } catch (_) {
        try { el.click(); return true; } catch (__) { return false; }
      }
    };
    const findComposer = () => {
      const extraSels = [
        '#PINHOLE_TEXT_AREA_ELEMENT_ID',
        'textarea',
        '[contenteditable="true"]',
        '[role="textbox"]',
        '[data-slate-editor="true"]',
        '.ProseMirror'
      ];
      const adapterSels = Array.isArray(adapter.composerSelectors) ? adapter.composerSelectors : [];
      const allSels = [...adapterSels, ...extraSels];
      for (const s of allSels) {
        if (!s) continue;
        const list = queryAllDeep(s).filter((el) => {
          if (el.disabled || el.readOnly) return false;
          if (el.getAttribute('aria-disabled') === 'true') return false;
          if (el.getAttribute('contenteditable') === 'false') return false;
          const ph = ((el.getAttribute('placeholder') || el.getAttribute('aria-label') || '') + '').toLowerCase();
          if (/\b(search|filter)\b|cari/i.test(ph)) return false;
          return isVis(el, 40, 14);
        });
        if (list.length > 0) {
          list.sort((a, b) => b.getBoundingClientRect().bottom - a.getBoundingClientRect().bottom);
          return list[0];
        }
      }
      return null;
    };
    const findClickByRegex = (re, root = document, maxLen = 80) => {
      const candidates = queryAllDeep('button, [role="button"], [role="tab"], [role="menuitem"], [role="option"], a', root);
      for (const el of candidates) {
        if (!isVis(el, 16, 16) || el.disabled || el.getAttribute('aria-disabled') === 'true') continue;
        const txt = elText(el);
        if (!txt || txt.length > maxLen) continue;
        if (re.test(txt)) return el;
      }
      return null;
    };
    const findNewProjectBtn = () => {
      const nSels = Array.isArray(adapter.newChatSelectors) ? adapter.newChatSelectors : [];
      for (const s of nSels) {
        if (!s) continue;
        const hit = queryAllDeep(s).find((el) => isVis(el, 24, 20));
        if (hit) return hit;
      }
      return findClickByRegex(/(?:new\s*project|start\s*new\s*project|proyek\s*baru)/i, document, 80);
    };
    const isAuthBlocked = () => {
      const host = (location.hostname || '').toLowerCase();
      if (host.includes('accounts.google.com')) return true;
      if (findComposer() || findNewProjectBtn()) return false;
      const btns = queryAllDeep('button, a[role="button"], a[href]');
      const hasSignIn = btns.some((b) => {
        if (!isVis(b, 40, 20)) return false;
        const txt = elText(b);
        if (!txt || txt.length > 48) return false;
        if (/new\s*project|create\s*with\s*flow/i.test(txt)) return false;
        return /(?:^|\b)(?:sign\s*in|log\s*in|masuk|登录)(?:\b|$)/i.test(txt);
      });
      return hasSignIn;
    };
    const setComposerText = (el, text) => {
      el.focus();
      if (el.tagName === 'TEXTAREA' || el.tagName === 'INPUT') {
        const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
        const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
        if (setter) setter.call(el, text);
        else el.value = text;
        el.dispatchEvent(new Event('input', { bubbles: true }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
      } else {
        try {
          const sel = window.getSelection();
          const range = document.createRange();
          range.selectNodeContents(el);
          sel.removeAllRanges();
          sel.addRange(range);
          document.execCommand('insertText', false, text);
        } catch (_) {
          el.textContent = text;
        }
        el.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: text }));
      }
    };
    const snapshotDomMedia = () => {
      const urls = new Set();
      for (const v of queryAllDeep('video')) {
        const src = v.currentSrc || v.src || v.querySelector('source')?.src || '';
        if (src) urls.add(src);
      }
      for (const img of queryAllDeep('img')) {
        if (!isVis(img, 120, 120)) continue;
        const src = img.currentSrc || img.src || '';
        if (src && !src.startsWith('data:image/svg')) urls.add(src);
      }
      return urls;
    };
    const detectFlowErrorToast = () => {
      const alerts = queryAllDeep('[role="alert"], [role="status"], [class*="toast" i], [class*="error" i], [class*="snackbar" i]');
      for (const a of alerts) {
        if (!isVis(a, 40, 16)) continue;
        const txt = elText(a);
        if (!txt || txt.length > 260) continue;
        if (/(?:out of credits|insufficient credits|0 credits|quota exceeded|rate limit|too many requests|policy|violat|safety|prohibited|unable to generate|something went wrong|failed to generate)/i.test(txt)) {
          return txt;
        }
      }
      return '';
    };
    const isGenerating = () => {
      const bars = queryAllDeep('[role="progressbar"], [aria-busy="true"]').filter((e) => isVis(e, 12, 12));
      if (bars.length > 0) return true;
      const bodyNodes = queryAllDeep('span, div, p').filter((e) => e.children.length === 0 && isVis(e, 16, 12));
      for (const n of bodyNodes) {
        const t = elText(n);
        if (/^(?:\d{1,3}%|generating\b|queued\b|rendering\b)/i.test(t)) return true;
      }
      return false;
    };

    (async () => {
      try {
        if (cmd.action === 'status') {
          const mediaUrls = Array.from(snapshotDomMedia());
          const credMatch = (document.body?.innerText || '').match(/(\d[\d,]*)\s*(?:ai\s*)?credits?/i);
          const creditsStr = credMatch ? `${credMatch[1]} credits` : 'unknown';
          job.projectUrl = location.href;
          job.state = 'done';
          job.step = `Status OK (credits: ${creditsStr}, media: ${mediaUrls.length})`;
          return;
        }

        if (cmd.project && cmd.project !== 'current' && cmd.project !== 'new' && cmd.project.startsWith('http')) {
          if (!location.href.startsWith(cmd.project)) {
            job.step = 'Opening requested Flow project…';
            location.href = cmd.project;
            for (let i = 0; i < 30; i++) {
              await sleep(500);
              if (findComposer()) break;
            }
          }
        }

        let clickedProjectBtn = false;
        let authTicks = 0;
        for (let waitTick = 0; waitTick < 40; waitTick++) {
          if (isAuthBlocked()) {
            authTicks += 1;
            if (authTicks >= 8) {
              job.state = 'needs_auth';
              job.error = 'Google Flow account is signed out; please sign in on the Flow page.';
              return;
            }
            await sleep(500);
            continue;
          }
          authTicks = 0;

          const hasComp = Boolean(findComposer());
          if (hasComp && cmd.action !== 'new_project' && cmd.project !== 'new') {
            break;
          }

          if (!clickedProjectBtn) {
            const newBtn = findNewProjectBtn()
              || findClickByRegex(/(?:create\s*with\s*flow|open\s*flow|get\s*started)/i, document, 60);
            if (newBtn) {
              job.step = 'Opening Google Flow project workspace…';
              clickedProjectBtn = true;
              clickEl(newBtn);
              for (let i = 0; i < 30; i++) {
                await sleep(500);
                if (findComposer()) break;
                const followNew = findNewProjectBtn();
                if (followNew && followNew !== newBtn) {
                  clickEl(followNew);
                }
              }
              if (findComposer()) break;
            }
          } else if (hasComp) {
            break;
          }
          await sleep(500);
        }

        if (isAuthBlocked()) {
          job.state = 'needs_auth';
          job.error = 'Google Flow requires sign-in.';
          return;
        }

        const composer = findComposer();
        if (!composer) {
          const inpCount = queryAllDeep('textarea, input, [contenteditable="true"], [role="textbox"]').length;
          const btnLabels = queryAllDeep('button, [role="button"], a[role="button"]')
            .filter((b) => isVis(b, 16, 14))
            .map((b) => elText(b).slice(0, 32))
            .filter(Boolean)
            .slice(0, 8);
          job.state = 'error';
          job.error = `Google Flow prompt composer not found on page (url=${location.href}, title=${document.title}, inputs=${inpCount}, buttons=[${btnLabels.join(' | ')}])`;
          return;
        }
        job.projectUrl = location.href;
        if (cmd.action === 'new_project' || cmd.action === 'open_project') {
          job.state = 'done';
          job.step = 'Flow project ready';
          return;
        }

        const findComposerCard = (comp) => {
          if (!comp) return document;
          const compRect = comp.getBoundingClientRect();
          let cur = comp.parentElement;
          for (let d = 0; cur && d < 6; d++) {
            const r = cur.getBoundingClientRect();
            const btns = queryAllDeep('button, [role="button"]', cur).filter((b) => isVis(b, 16, 16));
            if (btns.length >= 2 && r.height > compRect.height + 20 && r.height < 420 && r.width >= compRect.width) {
              return cur;
            }
            cur = cur.parentElement;
          }
          return comp.closest('form') || comp.parentElement?.parentElement || document;
        };

        const baselineMedia = snapshotDomMedia();
        const baseLogLen = Array.isArray(window.__maamFlowMediaLog) ? window.__maamFlowMediaLog.length : 0;

        if (cmd.mode && cmd.mode !== 'auto') {
          job.step = `Switching Flow mode (${cmd.mode})…`;
          const card = findComposerCard(composer);
          const modeRe =
            cmd.mode === 'text_to_video' ? /text\s*to\s*video/i :
            cmd.mode === 'frames_to_video' ? /frames?\s*to\s*video/i :
            cmd.mode === 'ingredients_to_video' ? /ingredients?\s*to\s*video/i :
            /(?:create\s*image|text\s*to\s*image|\bimage\b)/i;
          let modeTarget = findClickByRegex(modeRe, card) || findClickByRegex(modeRe, document);
          if (!modeTarget) {
            const modeDrop = findClickByRegex(/(?:text\s*to\s*video|frames?\s*to\s*video|ingredients?\s*to\s*video|create\s*image|nano\s*banana|veo|imagen)/i, card);
            if (modeDrop) {
              clickEl(modeDrop);
              await sleep(350);
              const wantVideo = cmd.mode !== 'text_to_image';
              const mediaTab = findClickByRegex(wantVideo ? /^\s*(?:video|videos)\s*$/i : /^\s*(?:image|images)\s*$/i, document, 32);
              if (mediaTab) { clickEl(mediaTab); await sleep(250); }
              modeTarget = findClickByRegex(modeRe, document);
            }
          }
          if (modeTarget) {
            clickEl(modeTarget);
            await sleep(400);
          } else {
            job.warnings.push(`Could not find Flow mode control for "${cmd.mode}"; using current mode.`);
          }
        }

        if (cmd.model || cmd.aspectRatio || cmd.outputs) {
          job.step = 'Applying Flow generation settings…';
          const card = findComposerCard(composer);
          const pillRe = /nano\s*banana|veo|imagen|settings|tune|aspect|outputs|16:9|9:16|\bx[1-4]\b/i;
          const settingsBtn = queryAllDeep('button, [role="button"]', card).find((b) => {
            if (!isVis(b, 20, 20)) return false;
            const t = elText(b).toLowerCase();
            return t.length <= 64 && pillRe.test(t) && !/close|clear|dismiss|arrow_forward|send/i.test(t);
          });
          if (settingsBtn) {
            clickEl(settingsBtn);
            await sleep(350);
            if (cmd.mode && cmd.mode !== 'auto') {
              const wantVideo = cmd.mode !== 'text_to_image';
              const tabBtn = findClickByRegex(wantVideo ? /\bvideo\b/i : /\bimage\b/i, document, 36);
              if (tabBtn) { clickEl(tabBtn); await sleep(200); }
            }
            if (cmd.aspectRatio) {
              const arEsc = cmd.aspectRatio.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
              const arBtn = findClickByRegex(new RegExp(arEsc, 'i'));
              if (arBtn) { clickEl(arBtn); await sleep(200); }
              else job.warnings.push(`Aspect ratio "${cmd.aspectRatio}" option not matched.`);
            }
            if (cmd.model) {
              const mEsc = cmd.model.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
              const mBtn = findClickByRegex(new RegExp(mEsc, 'i'));
              if (mBtn) { clickEl(mBtn); await sleep(200); }
              else job.warnings.push(`Model "${cmd.model}" option not matched.`);
            }
            if (cmd.outputs) {
              const oBtn = findClickByRegex(new RegExp(`(?:\\bx${cmd.outputs}\\b|^${cmd.outputs}$)`, 'i'), document, 24);
              if (oBtn) { clickEl(oBtn); await sleep(200); }
            }
            document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
            await sleep(250);
          }
        }

        const staged = Array.isArray(br.stagedFiles[jobId]) ? br.stagedFiles[jobId].filter(Boolean) : [];
        if (staged.length > 0) {
          job.step = `Attaching ${staged.length} reference image(s)…`;
          let fileInput = queryAllDeep('input[type="file"]').find((inp) => !inp.disabled);
          if (!fileInput) {
            const card = findComposerCard(composer);
            const addTrigger = findClickByRegex(/(?:add\s*frame|add\s*ingredient|upload|add\s*image|first\s*frame|add_photo_alternate|\+)/i, card, 48)
              || findClickByRegex(/(?:add\s*frame|add\s*ingredient|upload|add\s*image|first\s*frame|add_photo_alternate|\+)/i, document, 48);
            if (addTrigger) {
              clickEl(addTrigger);
              await sleep(450);
              fileInput = queryAllDeep('input[type="file"]').find((inp) => !inp.disabled);
            }
          }
          if (fileInput) {
            const dt = new DataTransfer();
            for (const f of staged) dt.items.add(f);
            try {
              const desc = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'files');
              if (desc && typeof desc.set === 'function') desc.set.call(fileInput, dt.files);
              else fileInput.files = dt.files;
            } catch (_) {
              fileInput.files = dt.files;
            }
            fileInput.dispatchEvent(new Event('input', { bubbles: true }));
            fileInput.dispatchEvent(new Event('change', { bubbles: true }));
            await sleep(900);
            const cropConfirm = findClickByRegex(/(?:crop\s*and\s*save|confirm|apply|\bsave\b|\bdone\b)/i, document, 48);
            if (cropConfirm) {
              clickEl(cropConfirm);
              await sleep(900);
            }
          } else {
            job.warnings.push('Flow image upload input not found; continuing without reference attachment.');
          }
          delete br.stagedFiles[jobId];
        }

        job.step = 'Submitting prompt to Google Flow…';
        const activeComposer = findComposer();
        if (!activeComposer) {
          job.state = 'error';
          job.error = 'Composer disappeared before prompt submission.';
          return;
        }
        setComposerText(activeComposer, cmd.prompt || '');
        await sleep(350);

        const composerCard = findComposerCard(activeComposer);
        const EXCLUDE_SUBMIT_RE = /close|clear|dismiss|cancel|delete|remove|mute|unmute|audio|sound|volume|attach|upload|settings|tune|nano\s*banana|veo|imagen|\bx[1-4]\b|^[×✕x+]$/i;
        const PREFER_SUBMIT_RE = /arrow_forward|send|generate|create|submit|forward/i;
        const findSubmitBtn = () => {
          const compRect = activeComposer.getBoundingClientRect();
          const sels = Array.isArray(adapter.sendButtonSelectors) ? adapter.sendButtonSelectors : [];
          for (const s of sels) {
            if (!s) continue;
            const b = queryAllDeep(s, composerCard).find((el) => {
              if (!isVis(el, 22, 22) || el.disabled || el.getAttribute('aria-disabled') === 'true') return false;
              const t = elText(el);
              return !EXCLUDE_SUBMIT_RE.test(t);
            });
            if (b) return b;
          }
          const btns = queryAllDeep('button, [role="button"]', composerCard).filter((b) => {
            if (!isVis(b, 22, 22) || b.disabled || b.getAttribute('aria-disabled') === 'true') return false;
            const r = b.getBoundingClientRect();
            if (r.top < compRect.top + Math.min(24, compRect.height * 0.35)) return false;
            const t = elText(b);
            if (t && EXCLUDE_SUBMIT_RE.test(t)) return false;
            return true;
          });
          const preferred = btns.find((b) => b.getAttribute('type') === 'submit' || PREFER_SUBMIT_RE.test(elText(b)));
          if (preferred) return preferred;
          btns.sort((a, b) => {
            const ra = a.getBoundingClientRect();
            const rb = b.getBoundingClientRect();
            if (Math.abs(rb.bottom - ra.bottom) > 12) return rb.bottom - ra.bottom;
            return rb.right - ra.right;
          });
          return btns[0] || null;
        };

        let submitBtn = null;
        for (let i = 0; i < 12; i++) {
          submitBtn = findSubmitBtn();
          if (submitBtn) break;
          await sleep(250);
        }
        if (!submitBtn) {
          const cardBtns = queryAllDeep('button, [role="button"]', composerCard)
            .filter((b) => isVis(b, 14, 14))
            .map((b) => elText(b).slice(0, 28) || `[${b.tagName}]`)
            .slice(0, 8);
          job.state = 'error';
          job.error = `Google Flow submit button not found inside composer card (buttons=[${cardBtns.join(' | ')}])`;
          return;
        }

        const preSubmitSeq = window.__maamFlowSubmitSeq || 0;
        const prePromptLen = ((activeComposer.value !== undefined ? activeComposer.value : activeComposer.textContent) || '').trim().length;
        const didSubmit = () => {
          if ((window.__maamFlowSubmitSeq || 0) > preSubmitSeq) return true;
          if (isGenerating()) return true;
          const curLen = ((activeComposer.value !== undefined ? activeComposer.value : activeComposer.textContent) || '').trim().length;
          if (prePromptLen > 12 && curLen < Math.max(1, Math.floor(prePromptLen / 2))) return true;
          if (submitBtn.disabled || submitBtn.getAttribute('aria-disabled') === 'true') return true;
          return false;
        };

        clickEl(submitBtn);
        await sleep(1200);
        if (!didSubmit()) {
          try {
            activeComposer.focus();
            for (const evType of ['keydown', 'keypress', 'keyup']) {
              activeComposer.dispatchEvent(new KeyboardEvent(evType, { key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true, cancelable: true }));
            }
          } catch (_) {}
          await sleep(800);
          if (!didSubmit()) {
            const retryBtn = findSubmitBtn() || submitBtn;
            clickEl(retryBtn);
            await sleep(1500);
          }
        }
        if (!didSubmit()) {
          const cardBtns = queryAllDeep('button, [role="button"]', composerCard)
            .filter((b) => isVis(b, 14, 14))
            .map((b) => elText(b).slice(0, 28) || `[${b.tagName}]`)
            .slice(0, 8);
          job.state = 'error';
          job.error = `Prompt filled in Flow composer, but submit did not trigger generation (url=${location.href}, cardButtons=[${cardBtns.join(' | ')}])`;
          return;
        }
        job.step = 'Generating media in Google Flow…';

        const targetOutputs = Math.max(1, Number(cmd.outputs || 1));
        const wantImage = cmd.mode === 'text_to_image';
        let stableTicks = 0;
        let lastCount = 0;
        const collected = new Map();

        for (let tick = 0; tick < 350; tick++) {
          await sleep(1000);
          const errToast = detectFlowErrorToast();
          if (errToast) {
            job.state = 'error';
            job.error = errToast;
            return;
          }
          if (isAuthBlocked()) {
            job.state = 'needs_auth';
            job.error = 'Google Flow session expired during generation.';
            return;
          }

          for (const v of document.querySelectorAll('video')) {
            const src = v.currentSrc || v.src || v.querySelector('source')?.src || '';
            if (src && !baselineMedia.has(src) && !collected.has(src)) {
              collected.set(src, { kind: 'video', url: src, mimeType: 'video/mp4', name: `flow_video_${collected.size + 1}.mp4` });
            }
          }
          if (wantImage || collected.size === 0) {
            for (const img of document.querySelectorAll('img')) {
              if (!isVis(img, 140, 140)) continue;
              const src = img.currentSrc || img.src || '';
              if (src && !src.startsWith('data:image/svg') && !baselineMedia.has(src) && !collected.has(src)) {
                if (wantImage || /googleusercontent|storage\.googleapis|blob:/i.test(src)) {
                  collected.set(src, { kind: 'image', url: src, mimeType: 'image/png', name: `flow_image_${collected.size + 1}.png` });
                }
              }
            }
          }
          if (Array.isArray(window.__maamFlowMediaLog)) {
            for (let li = baseLogLen; li < window.__maamFlowMediaLog.length; li++) {
              const entry = window.__maamFlowMediaLog[li];
              if (entry && entry.url && !baselineMedia.has(entry.url) && !collected.has(entry.url)) {
                const k = entry.kind === 'image' ? 'image' : 'video';
                collected.set(entry.url, {
                  kind: k,
                  url: entry.url,
                  mimeType: k === 'image' ? 'image/png' : 'video/mp4',
                  name: k === 'image' ? `flow_image_${collected.size + 1}.png` : `flow_video_${collected.size + 1}.mp4`
                });
              }
            }
          }

          const busy = isGenerating();
          if (collected.size > 0) {
            job.step = `Captured ${collected.size} media output(s)…`;
            if (collected.size === lastCount && !busy) {
              stableTicks += 1;
            } else {
              stableTicks = 0;
              lastCount = collected.size;
            }
            if ((collected.size >= targetOutputs && !busy) || stableTicks >= 3) {
              break;
            }
          } else if (tick >= 30 && !busy && (window.__maamFlowSubmitSeq || 0) === preSubmitSeq) {
            job.state = 'error';
            job.error = 'Flow render did not start after submit (no active job or POST request detected).';
            return;
          } else if (tick > 20 && !busy) {
            job.step = 'Waiting for Flow render output…';
          }
        }

        job.projectUrl = location.href;
        job.media = Array.from(collected.values()).slice(0, targetOutputs);
        if (job.media.length === 0) {
          job.state = 'error';
          job.error = 'Google Flow finished or timed out without returning a downloadable video or image.';
          return;
        }
        job.state = 'done';
        job.step = `Completed (${job.media.length} media output(s))`;
      } catch (e) {
        job.state = 'error';
        job.error = String(e);
      }
    })();

    return JSON.stringify({ ok: true, jobId });
  } catch (err) {
    return JSON.stringify({ ok: false, error: String(err) });
  }
})()"#
    .replace("__ADAPTER__", &adapter_json)
    .replace("__JOB_ID__", &job_json)
    .replace("__CMD__", &cmd_json)
}

#[cfg(desktop)]
pub fn build_flow_poll_job_js(job_id: &str) -> String {
  let job_json = serde_json::to_string(job_id).unwrap_or_else(|_| "\"\"".to_string());
  r#"(() => {
  try {
    const jobId = __JOB_ID__;
    const job = window.__maamFlowBridge?.jobs?.[jobId];
    if (!job) {
      return JSON.stringify({ ok: false, state: 'error', error: 'Flow bridge job missing' });
    }
    const out = {
      ok: true,
      state: job.state,
      step: job.step || '',
      projectUrl: job.projectUrl || location.href,
      media: Array.isArray(job.media) ? job.media : [],
      warnings: Array.isArray(job.warnings) ? job.warnings : [],
      error: job.error || ''
    };
    if (job.state === 'done' || job.state === 'error' || job.state === 'needs_auth') {
      delete window.__maamFlowBridge.jobs[jobId];
    }
    return JSON.stringify(out);
  } catch (err) {
    return JSON.stringify({ ok: false, state: 'error', error: String(err) });
  }
})()"#
    .replace("__JOB_ID__", &job_json)
}

#[cfg(desktop)]
pub fn build_flow_read_media_chunk_js(
  cache_key: &str,
  url: &str,
  offset: usize,
  max_len: usize,
) -> String {
  let key_json = serde_json::to_string(cache_key).unwrap_or_else(|_| "\"\"".to_string());
  let url_json = serde_json::to_string(url).unwrap_or_else(|_| "\"\"".to_string());
  r#"(() => {
  try {
    const key = __KEY__;
    const url = __URL__;
    const offset = __OFFSET__;
    const maxLen = __MAX_LEN__;
    const br = (window.__maamFlowBridge = window.__maamFlowBridge || { jobs: {}, stagedChunks: {}, stagedFiles: {}, mediaFetch: {} });
    let entry = br.mediaFetch[key];
    if (!entry) {
      entry = { ready: false, error: '', mimeType: 'application/octet-stream', bytes: null };
      br.mediaFetch[key] = entry;
      fetch(url, { credentials: 'include' })
        .then(async (r) => {
          if (!r.ok) throw new Error('HTTP ' + r.status);
          entry.mimeType = r.headers.get('content-type') || 'application/octet-stream';
          const ab = await r.arrayBuffer();
          entry.bytes = new Uint8Array(ab);
          entry.ready = true;
        })
        .catch((e) => {
          entry.error = String(e);
          entry.ready = true;
        });
      return JSON.stringify({ ready: false });
    }
    if (!entry.ready) return JSON.stringify({ ready: false });
    if (entry.error || !entry.bytes) {
      const err = entry.error || 'Empty media buffer';
      delete br.mediaFetch[key];
      return JSON.stringify({ ready: true, error: err });
    }
    const total = entry.bytes.length;
    const end = Math.min(total, offset + maxLen);
    const slice = entry.bytes.subarray(offset, end);
    let bin = '';
    const step = 0x8000;
    for (let i = 0; i < slice.length; i += step) {
      bin += String.fromCharCode.apply(null, slice.subarray(i, i + step));
    }
    const chunkB64 = btoa(bin);
    const done = end >= total;
    if (done) delete br.mediaFetch[key];
    return JSON.stringify({
      ready: true,
      totalBytes: total,
      mimeType: entry.mimeType,
      chunkB64,
      done
    });
  } catch (err) {
    return JSON.stringify({ ready: true, error: String(err) });
  }
})()"#
    .replace("__KEY__", &key_json)
    .replace("__URL__", &url_json)
    .replace("__OFFSET__", &offset.to_string())
    .replace("__MAX_LEN__", &max_len.to_string())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parse_flow_commands_supports_single_batch_and_plain_fallback() {
    let single = "Here is the prompt:\n@Flow\n```flow-cmd\n{\"action\":\"generate\",\"project\":\"new\",\"mode\":\"text_to_video\",\"model\":\"Veo 3 Fast\",\"aspectRatio\":\"16:9\",\"outputs\":2,\"prompt\":\"Ocean waves at dusk\",\"returnToSender\":true}\n```";
    let parsed_single = parse_flow_commands(single, true);
    assert_eq!(parsed_single.len(), 1);
    assert_eq!(parsed_single[0].action, FlowAction::Generate);
    assert_eq!(parsed_single[0].project, FlowProjectTarget::New);
    assert_eq!(parsed_single[0].mode, FlowMode::TextToVideo);
    assert_eq!(parsed_single[0].outputs, Some(2));
    assert_eq!(parsed_single[0].prompt, "Ocean waves at dusk");
    assert!(parsed_single[0].return_to_sender);

    let batch = "@Flow\n```flow-cmd\n[{\"mode\":\"text_to_image\",\"prompt\":\"Shot 1\",\"account\":\"Flow1\"},{\"mode\":\"frames_to_video\",\"prompt\":\"Shot 2\",\"referenceImages\":[\"latest\"]}]\n```";
    let parsed_batch = parse_flow_commands(batch, true);
    assert_eq!(parsed_batch.len(), 2);
    assert_eq!(parsed_batch[0].account.as_deref(), Some("Flow1"));
    assert_eq!(parsed_batch[1].mode, FlowMode::FramesToVideo);
    assert_eq!(parsed_batch[1].reference_images, vec![FlowRefSelector::Latest]);

    let plain = "Please follow up on the previous relay result from \"Muse\":\n@Flow A glowing cyberpunk alley in rain";
    let parsed_plain = parse_flow_commands(plain, false);
    assert_eq!(parsed_plain.len(), 1);
    assert_eq!(parsed_plain[0].prompt, "A glowing cyberpunk alley in rain");
    assert!(!parsed_plain[0].return_to_sender);

    let trailing = "Please follow up on the previous relay result from \"001\":\nNeon rain street in Jakarta @yinda";
    assert_eq!(
      strip_relay_headers_and_mentions(trailing),
      "Neon rain street in Jakarta"
    );
  }

  #[test]
  fn classify_flow_error_distinguishes_policy_quota_rate_and_auth() {
    assert_eq!(
      classify_flow_error("This prompt violates our safety policy guidelines.", "error"),
      FlowFailureKind::PolicyRejected
    );
    assert!(!FlowFailureKind::PolicyRejected.should_failover());

    assert_eq!(
      classify_flow_error("You are out of credits for this month", "error"),
      FlowFailureKind::QuotaExhausted
    );
    assert!(FlowFailureKind::QuotaExhausted.should_failover());

    assert_eq!(
      classify_flow_error("HTTP 429: Too many requests, rate limit reached", "error"),
      FlowFailureKind::RateLimited
    );
    assert_eq!(
      classify_flow_error("Session expired", "needs_auth"),
      FlowFailureKind::NeedsAuth
    );
  }

  #[tokio::test]
  async fn local_media_server_serves_full_range_and_rejects_traversal() {
    let base = std::env::temp_dir().join(format!("maam-flow-test-{}", Uuid::new_v4().simple()));
    let (_path, filename) = save_flow_media_bytes(&base, "msg1", 0, "video/mp4", "video", b"0123456789ABCDEF")
      .expect("save bytes");
    let srv = LocalMediaServer::start(&base).expect("start local media server");
    let url = srv.url_for_filename(&filename).expect("url");

    let client = reqwest::Client::builder()
      .no_proxy()
      .build()
      .expect("no_proxy test client");
    let full = client.get(&url).send().await.expect("full get");
    assert_eq!(full.status().as_u16(), 200);
    assert_eq!(full.bytes().await.unwrap().as_ref(), b"0123456789ABCDEF");

    let partial = client
      .get(&url)
      .header("Range", "bytes=4-9")
      .send()
      .await
      .expect("range get");
    assert_eq!(partial.status().as_u16(), 206);
    assert_eq!(partial.bytes().await.unwrap().as_ref(), b"456789");

    let bad_tok = url.replace(&srv.token, "wrongtoken");
    let res_bad = client.get(&bad_tok).send().await.expect("bad token");
    assert_eq!(res_bad.status().as_u16(), 403);

    assert!(validate_flow_media_path(&base, "../etc/passwd").is_err());
    let _ = fs::remove_dir_all(&base);
  }
}
