//! The assistant that answers questions about a workspace's devices and, once someone approves,
//! sends them commands. It stays off until the server has an AI provider and a workspace's owners
//! or admins turn it on, since what it looks up is sent to that provider.

pub mod agents;
pub mod replies;

use laravel::config::ai::{Ai, ProviderConfig};

use crate::models::Workspace;

/// The name of the AI provider the server is set up to use, if any.
pub fn provider() -> Option<String> {
    let config = laravel::config();
    let ai = config.section::<Ai>();

    is_configured(ai, &ai.default).then(|| ai.default.clone())
}

/// Whether a workspace's members can use the assistant.
pub fn is_available(workspace: &Workspace) -> bool {
    workspace.assistant_enabled && provider().is_some()
}

fn is_configured(ai: &Ai, name: &str) -> bool {
    match ai.providers.get(name) {
        Some(ProviderConfig::Anthropic(provider)) => provider.api_key.is_some(),
        Some(ProviderConfig::OpenAi(provider)) => provider.api_key.is_some(),
        Some(ProviderConfig::Gemini(provider)) => provider.api_key.is_some(),
        Some(ProviderConfig::LaravelCloud(provider)) => provider.api_key.is_some(),
        Some(ProviderConfig::Xai(provider)) => provider.api_key.is_some(),
        Some(ProviderConfig::Failover(failover)) => failover
            .providers
            .iter()
            .any(|target| target != name && is_configured(ai, target)),
        // Neither needs a key, such as a model that runs on the same server...
        Some(ProviderConfig::OpenAiCompatible(_) | ProviderConfig::Custom(_)) => true,
        _ => false,
    }
}
