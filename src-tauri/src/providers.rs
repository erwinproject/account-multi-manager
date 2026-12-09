use serde::{Deserialize, Serialize};
use std::sync::{OnceLock, RwLock};
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProviderId(String);

impl ProviderId {
  pub fn muse() -> Self {
    Self("muse".to_string())
  }

  pub fn hark() -> Self {
    Self("hark".to_string())
  }

  pub fn cue() -> Self {
    Self("cue".to_string())
  }

  pub fn xiaodou() -> Self {
    Self("xiaodou".to_string())
  }

  pub fn dot() -> Self {
    Self("dot".to_string())
  }

  pub fn chatgpt() -> Self {
    Self("chatgpt".to_string())
  }

  pub fn flow() -> Self {
    Self("flow".to_string())
  }

  pub fn api() -> Self {
    Self("api".to_string())
  }

  pub fn cli() -> Self {
    Self("cli".to_string())
  }

  pub fn as_str(&self) -> &str {
    &self.0
  }

  pub fn is_muse(&self) -> bool {
    self.0 == "muse"
  }

  pub fn is_hark(&self) -> bool {
    self.0 == "hark"
  }

  pub fn is_cue(&self) -> bool {
    self.0 == "cue"
  }

  pub fn is_xiaodou(&self) -> bool {
    self.0 == "xiaodou"
  }

  pub fn is_dot(&self) -> bool {
    self.0 == "dot"
  }

  pub fn is_chatgpt(&self) -> bool {
    self.0 == "chatgpt"
  }

  pub fn is_flow(&self) -> bool {
    self.0 == "flow"
  }

  pub fn is_api(&self) -> bool {
    self.0 == "api"
  }

  pub fn is_cli(&self) -> bool {
    self.0 == "cli"
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub fn is_external(&self) -> bool {
    self.is_api() || self.is_cli()
  }

  pub fn is_builtin(&self) -> bool {
    self.is_muse()
      || self.is_hark()
      || self.is_cue()
      || self.is_xiaodou()
      || self.is_dot()
      || self.is_chatgpt()
      || self.is_flow()
  }

  pub fn is_custom(&self) -> bool {
    self.0.starts_with("custom-") && self.0.len() > "custom-".len()
  }

  pub fn parse(value: &str) -> Option<Self> {
    let clean = value.trim().to_ascii_lowercase();
    if clean == "muse"
      || clean == "hark"
      || clean == "cue"
      || clean == "xiaodou"
      || clean == "dot"
      || clean == "chatgpt"
      || clean == "flow"
      || clean == "api"
      || clean == "cli"
    {
      Some(Self(clean))
    } else if let Some(suffix) = clean.strip_prefix("custom-") {
      if (2..=40).contains(&suffix.len())
        && suffix
          .bytes()
          .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
      {
        Some(Self(clean))
      } else {
        None
      }
    } else {
      None
    }
  }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
  pub id: ProviderId,
  pub name: String,
  pub short_name: String,
  pub enabled: bool,
  pub status_text: String,
  pub entry_url: String,
  pub homepage_url: String,
  pub callback_origins: Vec<String>,
  pub verified_methods: Vec<String>,
  #[serde(default)]
  pub is_custom: bool,
}

#[derive(Debug, Clone)]
pub struct ProviderSpec {
  pub info: ProviderInfo,
  pub allowed_hosts: Vec<String>,
}

pub fn builtin_provider_specs() -> Vec<ProviderSpec> {
  vec![
    ProviderSpec {
      info: ProviderInfo {
        id: ProviderId::muse(),
        name: "Muse · Meta".to_string(),
        short_name: "Muse".to_string(),
        enabled: true,
        status_text: "Enabled".to_string(),
        entry_url: "https://muse.ai/".to_string(),
        homepage_url: "https://muse.ai/".to_string(),
        callback_origins: vec![
          "https://muse.ai".to_string(),
          "https://www.muse.ai".to_string(),
        ],
        verified_methods: vec!["email".to_string(), "phone".to_string()],
        is_custom: false,
      },
      allowed_hosts: vec![
        "muse.ai".to_string(),
        "metaaivm.com".to_string(),
        "meta.com".to_string(),
        "meta.ai".to_string(),
        "metaaiusercontent.com".to_string(),
        "ecto1usercontent.com".to_string(),
        "meta-agents-apps.workers.dev".to_string(),
        "facebook.com".to_string(),
        "fbsbx.com".to_string(),
        "fbcdn.net".to_string(),
        "instagram.com".to_string(),
        "cdninstagram.com".to_string(),
        "fb.com".to_string(),
        "appleid.apple.com".to_string(),
        "idmsa.apple.com".to_string(),
      ],
    },
    ProviderSpec {
      info: ProviderInfo {
        id: ProviderId::hark(),
        name: "Hark".to_string(),
        short_name: "Hark".to_string(),
        enabled: true,
        status_text: "Enabled".to_string(),
        entry_url: "https://app.hark.com/".to_string(),
        homepage_url: "https://hark.com/".to_string(),
        callback_origins: vec![
          "https://app.hark.com".to_string(),
          "https://hark.com".to_string(),
        ],
        verified_methods: vec![
          "email".to_string(),
          "phone".to_string(),
          "apple".to_string(),
        ],
        is_custom: false,
      },
      allowed_hosts: vec![
        "app.hark.com".to_string(),
        "hark.com".to_string(),
        "appleid.apple.com".to_string(),
        "idmsa.apple.com".to_string(),
      ],
    },
    ProviderSpec {
      info: ProviderInfo {
        id: ProviderId::cue(),
        name: "Cue · Manus".to_string(),
        short_name: "Cue".to_string(),
        enabled: true,
        status_text: "Enabled".to_string(),
        entry_url: "https://cue.im/login?from=desktop&type=signIn&desktopAgents=1&redirectUrl=https%3A%2F%2Fcue.im%2Flogin-success%3FdesktopAgents%3D1%26agentsScheme%3Dcuedev".to_string(),
        homepage_url: "https://cue.im/".to_string(),
        callback_origins: vec![
          "https://cue.im".to_string(),
          "https://www.cue.im".to_string(),
          "https://manus.im".to_string(),
          "https://www.manus.im".to_string(),
        ],
        verified_methods: vec![
          "email".to_string(),
          "google".to_string(),
          "apple".to_string(),
        ],
        is_custom: false,
      },
      allowed_hosts: vec![
        "cue.im".to_string(),
        "manus.im".to_string(),
        "api.manus.im".to_string(),
        "manuscdn.com".to_string(),
        "manus.space".to_string(),
        "appleid.apple.com".to_string(),
        "idmsa.apple.com".to_string(),
      ],
    },
    ProviderSpec {
      info: ProviderInfo {
        id: ProviderId::xiaodou(),
        name: "Xiaodou · Doubao".to_string(),
        short_name: "Xiaodou".to_string(),
        enabled: true,
        status_text: "Enabled".to_string(),
        entry_url: "https://www.doubao.com/".to_string(),
        homepage_url: "https://www.doubao.com/".to_string(),
        callback_origins: vec![
          "https://www.doubao.com".to_string(),
          "https://doubao.com".to_string(),
        ],
        verified_methods: vec![
          "phone".to_string(),
          "douyin".to_string(),
          "cookie".to_string(),
        ],
        is_custom: false,
      },
      allowed_hosts: vec![
        "doubao.com".to_string(),
        "bytedance.com".to_string(),
        "snssdk.com".to_string(),
        "feishu.cn".to_string(),
        "douyin.com".to_string(),
        "byteimg.com".to_string(),
        "bytednsdoc.com".to_string(),
        "bytegecko.com".to_string(),
        "cmpassport.com".to_string(),
        "zjbyte.com".to_string(),
        "zijieapi.com".to_string(),
        "toutiao.com".to_string(),
      ],
    },
    ProviderSpec {
      info: ProviderInfo {
        id: ProviderId::dot(),
        name: "ChatGPT · Dot".to_string(),
        short_name: "Dot".to_string(),
        enabled: true,
        status_text: "Enabled".to_string(),
        entry_url: "https://chatgpt.com/dots".to_string(),
        homepage_url: "https://chatgpt.com/dots".to_string(),
        callback_origins: vec![
          "https://chatgpt.com".to_string(),
          "https://chat.openai.com".to_string(),
        ],
        verified_methods: vec![
          "email".to_string(),
          "google".to_string(),
          "apple".to_string(),
          "cookie".to_string(),
        ],
        is_custom: false,
      },
      allowed_hosts: vec![
        "chatgpt.com".to_string(),
        "chat.openai.com".to_string(),
        "openai.com".to_string(),
        "auth.openai.com".to_string(),
        "auth0.openai.com".to_string(),
        "codex-cloud-backend.chatgpt.com".to_string(),
        "oaistatic.com".to_string(),
        "oaiusercontent.com".to_string(),
        "cdn.oaistatic.com".to_string(),
        "appleid.apple.com".to_string(),
        "idmsa.apple.com".to_string(),
      ],
    },
    ProviderSpec {
      info: ProviderInfo {
        id: ProviderId::chatgpt(),
        name: "ChatGPT · Web".to_string(),
        short_name: "ChatGPT".to_string(),
        enabled: true,
        status_text: "Enabled".to_string(),
        entry_url: "https://chatgpt.com/".to_string(),
        homepage_url: "https://chatgpt.com/".to_string(),
        callback_origins: vec![
          "https://chatgpt.com".to_string(),
          "https://chat.openai.com".to_string(),
        ],
        verified_methods: vec![
          "email".to_string(),
          "google".to_string(),
          "apple".to_string(),
          "cookie".to_string(),
        ],
        is_custom: false,
      },
      allowed_hosts: vec![
        "chatgpt.com".to_string(),
        "chat.openai.com".to_string(),
        "openai.com".to_string(),
        "auth.openai.com".to_string(),
        "auth0.openai.com".to_string(),
        "oaistatic.com".to_string(),
        "oaiusercontent.com".to_string(),
        "cdn.oaistatic.com".to_string(),
        "accounts.google.com".to_string(),
        "accounts.youtube.com".to_string(),
        "google.com".to_string(),
        "gstatic.com".to_string(),
        "googleusercontent.com".to_string(),
        "appleid.apple.com".to_string(),
        "idmsa.apple.com".to_string(),
        "login.microsoftonline.com".to_string(),
        "login.live.com".to_string(),
        "account.live.com".to_string(),
        "msauth.net".to_string(),
        "msftauth.net".to_string(),
      ],
    },
    ProviderSpec {
      info: ProviderInfo {
        id: ProviderId::flow(),
        name: "Flow · Google".to_string(),
        short_name: "Flow".to_string(),
        enabled: true,
        status_text: "Enabled".to_string(),
        entry_url: "https://flow.google.com/".to_string(),
        homepage_url: "https://flow.google.com/".to_string(),
        callback_origins: vec![
          "https://flow.google.com".to_string(),
          "https://labs.google".to_string(),
          "https://labs.google.com".to_string(),
        ],
        verified_methods: vec!["google".to_string(), "cookie".to_string()],
        is_custom: false,
      },
      allowed_hosts: vec![
        "flow.google.com".to_string(),
        "labs.google".to_string(),
        "labs.google.com".to_string(),
        "google.com".to_string(),
        "googleapis.com".to_string(),
        "googleusercontent.com".to_string(),
        "gstatic.com".to_string(),
        "withgoogle.com".to_string(),
        "accounts.youtube.com".to_string(),
      ],
    },
  ]
}

static CUSTOM_PROVIDERS_REGISTRY: OnceLock<RwLock<Vec<ProviderSpec>>> = OnceLock::new();

fn custom_registry() -> &'static RwLock<Vec<ProviderSpec>> {
  CUSTOM_PROVIDERS_REGISTRY.get_or_init(|| RwLock::new(Vec::new()))
}

pub fn sync_custom_providers(records: &[crate::storage::CustomProviderRecord]) {
  let specs = records
    .iter()
    .filter_map(|rec| {
      let id = ProviderId::parse(&rec.id).filter(|p| p.is_custom())?;
      let parsed = Url::parse(rec.entry_url.trim()).ok()?;
      if parsed.scheme() != "https" {
        return None;
      }
      let host = parsed.host_str()?.trim().to_ascii_lowercase();
      if host.is_empty() {
        return None;
      }
      let origin = parsed.origin().ascii_serialization();
      let mut allowed = vec![host];
      for extra in &rec.allowed_hosts {
        let clean = extra.trim().trim_start_matches('.').to_ascii_lowercase();
        if !clean.is_empty() && !allowed.contains(&clean) {
          allowed.push(clean);
        }
      }
      if !allowed.iter().any(|h| h == "*") {
        allowed.push("*".to_string());
      }
      let short_name = if rec.short_name.trim().is_empty() {
        rec.name.trim().to_string()
      } else {
        rec.short_name.trim().to_string()
      };
      Some(ProviderSpec {
        info: ProviderInfo {
          id,
          name: rec.name.trim().to_string(),
          short_name,
          enabled: true,
          status_text: "Custom Site".to_string(),
          entry_url: parsed.to_string(),
          homepage_url: origin.clone(),
          callback_origins: vec![origin],
          verified_methods: vec!["email".to_string(), "cookie".to_string()],
          is_custom: true,
        },
        allowed_hosts: allowed,
      })
    })
    .collect::<Vec<_>>();
  if let Ok(mut guard) = custom_registry().write() {
    *guard = specs;
  }
}

pub fn resolve_provider(id: &ProviderId) -> Option<ProviderSpec> {
  if id.is_builtin() {
    return builtin_provider_specs()
      .into_iter()
      .find(|p| &p.info.id == id);
  }
  if id.is_custom() {
    if let Ok(guard) = custom_registry().read() {
      return guard.iter().find(|p| &p.info.id == id).cloned();
    }
  }
  None
}

pub fn all_provider_infos() -> Vec<ProviderInfo> {
  let mut list: Vec<ProviderInfo> = builtin_provider_specs()
    .into_iter()
    .map(|p| p.info)
    .collect();
  if let Ok(guard) = custom_registry().read() {
    list.extend(guard.iter().map(|p| p.info.clone()));
  }
  list
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavigationDecision {
  AllowBlank,
  AllowHttps,
  ExternalGoogleOAuth,
  Deny,
}

pub fn host_matches(host: &str, domain: &str) -> bool {
  if host.eq_ignore_ascii_case(domain) {
    return true;
  }
  let suffix = format!(".{}", domain.to_ascii_lowercase());
  host.to_ascii_lowercase().ends_with(&suffix)
}

const EMBEDDED_WIDGET_HOSTS: &[&str] = &[
  "challenges.cloudflare.com",
  "turnstile.cloudflare.com",
  "hcaptcha.com",
  "recaptcha.net",
  "recaptcha.google.com",
  "gstatic.com",
  "fbsbx.com",
  "arkoselabs.com",
  "funcaptcha.com",
  "friendlycaptcha.com",
  "geetest.com",
  "captcha-delivery.com",
  "firebaseapp.com",
  "stripe.com",
  "stripecdn.com",
];

fn is_embedded_widget_url(url: &Url, host: &str) -> bool {
  if EMBEDDED_WIDGET_HOSTS.iter().any(|allowed| host_matches(host, allowed)) {
    return true;
  }
  (host.eq_ignore_ascii_case("www.google.com") || host.eq_ignore_ascii_case("google.com"))
    && url.path().starts_with("/recaptcha")
}

pub fn classify_top_level_url(spec: &ProviderSpec, url: &Url, allow_blank: bool) -> NavigationDecision {
  let raw = url.as_str();
  if raw == "about:srcdoc"
    || raw.starts_with("blob:https://")
    || raw.starts_with("blob:null/")
  {
    return NavigationDecision::AllowBlank;
  }
  if allow_blank && raw == "about:blank" {
    return NavigationDecision::AllowBlank;
  }
  if url.scheme() != "https" {
    return NavigationDecision::Deny;
  }
  let Some(host) = url.host_str() else {
    return NavigationDecision::Deny;
  };
  if host_matches(host, "accounts.google.com") && !spec.info.id.is_flow() && !spec.info.id.is_chatgpt() {
    return NavigationDecision::ExternalGoogleOAuth;
  }
  if spec
    .allowed_hosts
    .iter()
    .any(|allowed| allowed == "*" || host_matches(host, allowed))
    || is_embedded_widget_url(url, host)
  {
    NavigationDecision::AllowHttps
  } else {
    NavigationDecision::Deny
  }
}

pub fn is_verified_callback_origin(spec: &ProviderSpec, url: &Url) -> bool {
  if url.scheme() != "https" {
    return false;
  }
  let origin = url.origin().ascii_serialization();
  spec
    .info
    .callback_origins
    .iter()
    .any(|allowed| allowed.eq_ignore_ascii_case(&origin))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn flow_provider_id_parses_as_builtin() {
    let parsed = ProviderId::parse("flow").expect("flow provider id should parse");
    assert_eq!(parsed, ProviderId::flow());
    assert!(parsed.is_flow());
    assert!(parsed.is_builtin());
  }

  #[test]
  fn resolve_flow_provider_uses_flow_google_entry_url() {
    let spec = resolve_provider(&ProviderId::flow()).expect("flow provider spec should resolve");
    assert_eq!(spec.info.entry_url, "https://flow.google.com/");
    assert_eq!(spec.info.short_name, "Flow");
    assert!(!spec.info.is_custom);
  }

  #[test]
  fn flow_navigation_allows_flow_and_google_accounts() {
    let spec = resolve_provider(&ProviderId::flow()).expect("flow provider spec should resolve");
    let muse = resolve_provider(&ProviderId::muse()).expect("muse provider spec should resolve");
    let flow_url = Url::parse("https://flow.google.com/").unwrap();
    let labs_url = Url::parse("https://labs.google/fx/tools/flow").unwrap();
    let accounts_url = Url::parse("https://accounts.google.com/ServiceLogin").unwrap();

    assert_eq!(classify_top_level_url(&spec, &flow_url, false), NavigationDecision::AllowHttps);
    assert_eq!(classify_top_level_url(&spec, &labs_url, false), NavigationDecision::AllowHttps);
    assert_eq!(classify_top_level_url(&spec, &accounts_url, false), NavigationDecision::AllowHttps);
    assert_eq!(
      classify_top_level_url(&muse, &accounts_url, false),
      NavigationDecision::ExternalGoogleOAuth
    );
  }

  #[test]
  fn chatgpt_provider_id_parses_as_builtin() {
    let parsed = ProviderId::parse("chatgpt").expect("chatgpt provider id should parse");
    assert_eq!(parsed, ProviderId::chatgpt());
    assert!(parsed.is_chatgpt());
    assert!(parsed.is_builtin());
  }

  #[test]
  fn resolve_chatgpt_provider_uses_chatgpt_entry_url() {
    let spec = resolve_provider(&ProviderId::chatgpt()).expect("chatgpt provider spec should resolve");
    assert_eq!(spec.info.entry_url, "https://chatgpt.com/");
    assert_eq!(spec.info.short_name, "ChatGPT");
    assert!(!spec.info.is_custom);
  }

  #[test]
  fn chatgpt_navigation_allows_chatgpt_openai_and_oauth_hosts() {
    let spec = resolve_provider(&ProviderId::chatgpt()).expect("chatgpt provider spec should resolve");
    let muse = resolve_provider(&ProviderId::muse()).expect("muse provider spec should resolve");
    let chatgpt_url = Url::parse("https://chatgpt.com/").unwrap();
    let openai_auth = Url::parse("https://auth.openai.com/log-in").unwrap();
    let google_oauth = Url::parse("https://accounts.google.com/o/oauth2/v2/auth").unwrap();
    let ms_oauth = Url::parse("https://login.microsoftonline.com/common/oauth2/v2.0/authorize").unwrap();
    let apple_oauth = Url::parse("https://appleid.apple.com/auth/authorize").unwrap();
    let denied = Url::parse("https://example.org/").unwrap();

    assert_eq!(classify_top_level_url(&spec, &chatgpt_url, false), NavigationDecision::AllowHttps);
    assert_eq!(classify_top_level_url(&spec, &openai_auth, false), NavigationDecision::AllowHttps);
    assert_eq!(classify_top_level_url(&spec, &google_oauth, false), NavigationDecision::AllowHttps);
    assert_eq!(classify_top_level_url(&spec, &ms_oauth, false), NavigationDecision::AllowHttps);
    assert_eq!(classify_top_level_url(&spec, &apple_oauth, false), NavigationDecision::AllowHttps);
    assert_eq!(classify_top_level_url(&spec, &denied, false), NavigationDecision::Deny);
    assert_eq!(
      classify_top_level_url(&muse, &google_oauth, false),
      NavigationDecision::ExternalGoogleOAuth
    );
  }
}
