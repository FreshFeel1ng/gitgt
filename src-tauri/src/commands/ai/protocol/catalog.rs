// Codex's configured model may not be in the signed-in account's catalog.
// Share only the visible capabilities, never the account or native configuration.
use super::{Turn, Value};
use parking_lot::Mutex;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

struct Cached {
    identity: [u8; 32],
    expires: Instant,
    models: Vec<Value>,
}

static CACHE: Mutex<(u64, Option<Cached>)> = Mutex::new((0, None));

pub(crate) fn invalidate_codex_models() {
    let mut cache = CACHE.lock();
    cache.0 = cache.0.wrapping_add(1);
    cache.1 = None;
}

fn visible_models(page: &Value) -> Option<Vec<Value>> {
    // An incomplete or ambiguous list cannot establish that a configured model is absent.
    if !page["nextCursor"].is_null() {
        return None;
    }
    let items = page["data"].as_array()?;
    if items.len() > 100 {
        return None;
    }
    let mut models = Vec::new();
    for item in items {
        if item["hidden"] == true {
            continue;
        }
        let id = item["model"].as_str().or_else(|| item["id"].as_str())?;
        if id.is_empty() || id.len() > 200 || id.chars().any(char::is_control) {
            return None;
        }
        if id == "codex-auto-review" || models.iter().any(|m: &Value| m["id"] == id) {
            continue;
        }
        let efforts: Vec<_> = item["supportedReasoningEfforts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|level| level["reasoningEffort"].as_str())
            .filter(|s| !s.is_empty() && s.len() <= 32)
            .take(16)
            .collect();
        let label = item["displayName"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 200)
            .unwrap_or(id);
        models.push(
            json!({"id":id,"label":label,"efforts":efforts,"isDefault":item["isDefault"] == true}),
        );
    }
    (!models.is_empty()).then_some(models)
}

fn select_default(models: &mut [Value], configured: Option<&str>) {
    let chosen = configured
        .and_then(|id| models.iter().position(|m| m["id"] == id))
        .or_else(|| {
            let mut defaults = models
                .iter()
                .enumerate()
                .filter(|(_, m)| m["isDefault"] == true);
            let (index, _) = defaults.next()?;
            defaults.next().is_none().then_some(index)
        });
    for (index, model) in models.iter_mut().enumerate() {
        model["isDefault"] = json!(Some(index) == chosen);
    }
}

impl Turn<'_> {
    pub(super) fn codex_config(&mut self) -> Option<Value> {
        self.request(5, "config/read", json!({"includeLayers":false}))
            .ok()?
            .get_mut("config")
            .map(Value::take)
    }

    pub(super) fn account_models(&mut self, config: &Value, client: &str) -> Option<Vec<Value>> {
        if !matches!(config["model_provider"].as_str(), None | Some("openai"))
            || !config["openai_base_url"].is_null()
            || !config["model_catalog_json"].is_null()
            || config["model_providers"]["openai"]["base_url"].is_string()
        {
            return None;
        }
        let account = self
            .request(6, "account/read", json!({"refreshToken":false}))
            .ok()?;
        if account["account"]["type"] != "chatgpt" {
            return None;
        }
        // Even for one login, different CLI versions can report disjoint model lists.
        let identity = Sha256::new()
            .chain_update(client)
            .chain_update([0])
            .chain_update(account["account"].to_string())
            .finalize()
            .into();
        let (generation, cached) = {
            let cache = CACHE.lock();
            let cached = cache
                .1
                .as_ref()
                .filter(|c| c.identity == identity && c.expires > Instant::now());
            (cache.0, cached.map(|c| c.models.clone()))
        };
        let mut models = match cached {
            Some(models) => models,
            None => {
                let page = self
                    .request(7, "model/list", json!({"limit":100,"includeHidden":false}))
                    .ok()?;
                let models = visible_models(&page)?;
                let mut cache = CACHE.lock();
                if generation == cache.0 {
                    cache.1 = Some(Cached {
                        identity,
                        expires: Instant::now() + Duration::from_secs(300),
                        models: models.clone(),
                    });
                }
                models
            }
        };
        select_default(&mut models, config["model"].as_str());
        Some(models)
    }

    pub(super) fn implicit_codex_model(&mut self, client: &str) -> Option<Value> {
        let original = self.deadline;
        self.deadline = original.min(Instant::now() + Duration::from_secs(3));
        let config = self.codex_config();
        let models = config
            .as_ref()
            .and_then(|config| self.account_models(config, client));
        self.deadline = original;
        models?.into_iter().find(|model| model["isDefault"] == true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_visibility_and_unique_default_drive_implicit_selection() {
        let page = json!({"data":[
            {"model":"local","displayName":"Local","supportedReasoningEfforts":[{"reasoningEffort":"low"}]},
            {"model":"hidden","hidden":true}, {"model":"codex-auto-review"},
            {"model":"account","isDefault":true},{"model":"local"}
        ]});
        for (configured, expected) in [
            (None, "account"),
            (Some("local"), "local"),
            (Some("hidden"), "account"),
            (Some("gone"), "account"),
        ] {
            let mut models = visible_models(&page).unwrap();
            assert_eq!(models.len(), 2);
            assert_eq!(models[0]["efforts"], json!(["low"]));
            select_default(&mut models, configured);
            let chosen: Vec<_> = models.iter().filter(|m| m["isDefault"] == true).collect();
            assert_eq!(chosen.len(), 1);
            assert_eq!(chosen[0]["id"], expected);
        }
        for data in [json!([]), json!([{}]), json!([{"model":"bad\nname"}])] {
            assert!(visible_models(&json!({"data":data})).is_none());
        }
        assert!(visible_models(&json!({"data":page["data"],"nextCursor":"next"})).is_none());
        for default in [true, false] {
            let mut models = vec![
                json!({"id":"a","isDefault":default}),
                json!({"id":"b","isDefault":default}),
            ];
            select_default(&mut models, Some("missing"));
            assert!(models.iter().all(|m| m["isDefault"] == false));
        }
    }
}
