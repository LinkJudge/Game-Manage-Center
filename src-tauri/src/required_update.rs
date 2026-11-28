//! Mandatory-update policy, trusted only from this repository's stable Release.
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::PathBuf;
use std::sync::{atomic::{AtomicBool, Ordering}, Mutex};
use std::time::{Duration, Instant};

const REPOSITORY: &str = "https://github.com/LinkJudge/Game-Manage-Center";
const RELEASE_API: &str = "https://api.github.com/repos/LinkJudge/Game-Manage-Center/releases/latest";
const POLICY_FILE: &str = "gm-update-policy.json";
const LIMIT: u64 = 65_536;
static BACKGROUND_ALLOWED: AtomicBool = AtomicBool::new(false);

pub fn background_allowed() -> bool { BACKGROUND_ALLOWED.load(Ordering::SeqCst) }
pub fn set_background_allowed(allowed: bool) { BACKGROUND_ALLOWED.store(allowed, Ordering::SeqCst); }

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Policy {
    schema: String,
    revision: u64,
    minimum_version: String,
    #[serde(default)]
    message: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CachedRelease { policy: Policy, tag_name: String }

fn version(value: &str) -> Result<semver::Version, String> {
    semver::Version::parse(value.strip_prefix('v').unwrap_or(value)).map_err(|_| "无效的更新版本号".into())
}

impl CachedRelease {
    fn validate(&self) -> Result<(), String> {
        let latest = version(&self.tag_name)?;
        let minimum = version(&self.policy.minimum_version)?;
        if self.policy.schema != "gm.update-policy/1" || self.policy.revision == 0
            || !latest.pre.is_empty() || !minimum.pre.is_empty() || minimum > latest
            || self.policy.message.len() > 4096 {
            return Err("无效的强制更新规则".into());
        }
        Ok(())
    }
    fn release_url(&self) -> String { format!("{REPOSITORY}/releases/tag/{}", self.tag_name) }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub revision: u64,
    pub checked: bool,
    pub required: bool,
    pub latest_version: Option<String>,
    pub minimum_version: Option<String>,
    pub message: String,
    pub release_url: Option<String>,
}

#[derive(Default)]
struct Inner { cached: Option<CachedRelease>, checked: bool, last_check: Option<Instant> }

pub struct RequiredUpdateState { inner: Mutex<Inner>, refresh: Mutex<()>, cache: PathBuf }

impl RequiredUpdateState {
    pub fn load(cache: PathBuf) -> Self {
        let cached = std::fs::read(&cache).ok().filter(|b| b.len() <= LIMIT as usize)
            .and_then(|b| serde_json::from_slice::<CachedRelease>(&b).ok())
            .filter(|c| c.validate().is_ok());
        Self { inner: Mutex::new(Inner { cached, ..Inner::default() }), refresh: Mutex::new(()), cache }
    }
    pub fn status(&self, current: &str) -> UpdateStatus {
        let inner = super::lock_or_recover(&self.inner);
        let cached = inner.cached.as_ref();
        let required = cached.map(|c| version(current).unwrap() < version(&c.policy.minimum_version).unwrap()).unwrap_or(false);
        UpdateStatus {
            revision: cached.map(|c| c.policy.revision).unwrap_or(0),
            checked: inner.checked, required,
            latest_version: cached.map(|c| version(&c.tag_name).unwrap().to_string()),
            minimum_version: cached.map(|c| c.policy.minimum_version.clone()),
            message: cached.map(|c| c.policy.message.clone()).unwrap_or_default(),
            release_url: cached.map(CachedRelease::release_url),
        }
    }
    pub fn can_use(&self) -> bool { let s = self.status(env!("CARGO_PKG_VERSION")); s.checked && !s.required }
    pub fn command_allowed(&self, command: &str) -> bool {
        allowed_command(command, self.can_use())
    }
    fn apply(&self, incoming: Result<Option<CachedRelease>, String>, current: &str) -> UpdateStatus {
        let mut inner = super::lock_or_recover(&self.inner);
        match incoming {
            Ok(Some(candidate)) if candidate.validate().is_ok() => {
                let accept = inner.cached.as_ref().map(|old| {
                    candidate.policy.revision > old.policy.revision ||
                        (candidate.policy == old.policy && version(&candidate.tag_name).unwrap() >= version(&old.tag_name).unwrap())
                }).unwrap_or(true);
                if accept {
                    // Enforce immediately, even when persisting to disk fails.
                    let result = (|| -> Result<(), String> {
                        std::fs::create_dir_all(self.cache.parent().ok_or("缺少缓存目录")?).map_err(|e| e.to_string())?;
                        let tmp = self.cache.with_extension("json.tmp");
                        std::fs::write(&tmp, serde_json::to_vec(&candidate).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                        std::fs::rename(tmp, &self.cache).map_err(|e| e.to_string())
                    })();
                    if let Err(e) = result { eprintln!("[update-policy] 无法保存规则: {e}"); }
                    inner.cached = Some(candidate);
                }
            }
            Err(e) => eprintln!("[update-policy] 使用已知规则: {e}"),
            _ => {} // Missing/invalid policies never erase a previously received requirement.
        }
        inner.checked = true;
        inner.last_check = Some(Instant::now());
        drop(inner);
        self.status(current)
    }
    pub fn refresh(&self) -> UpdateStatus {
        let _serial = super::lock_or_recover(&self.refresh);
        let recent = super::lock_or_recover(&self.inner).last_check
            .is_some_and(|t| t.elapsed() < Duration::from_secs(30));
        if recent { return self.status(env!("CARGO_PKG_VERSION")); }
        self.apply(fetch_policy(), env!("CARGO_PKG_VERSION"))
    }
}

fn allowed_command(command: &str, can_use: bool) -> bool {
    can_use || matches!(command, "app_info" | "get_settings" | "required_update_status" |
        "check_required_update" | "open_required_update" | "exit_app" | "cancel_trainer_download")
}

fn policy_asset(release: &serde_json::Value) -> Result<Option<(String, String)>, String> {
    let tag = release["tag_name"].as_str().ok_or("发布信息缺少版本号")?;
    let latest = version(tag)?;
    if release["draft"] != false || release["prerelease"] != false || !latest.pre.is_empty() {
        return Err("强制更新规则必须来自正式发布".into());
    }
    let assets = release["assets"].as_array().ok_or("发布信息缺少附件列表")?;
    let Some(asset) = assets.iter().find(|a| a["name"] == POLICY_FILE) else { return Ok(None); };
    let expected = format!("{REPOSITORY}/releases/download/{tag}/{POLICY_FILE}");
    if asset["browser_download_url"].as_str() != Some(expected.as_str())
        || asset["size"].as_u64().is_none_or(|size| size > LIMIT)
        || asset["state"] != "uploaded" {
        return Err("更新规则附件来源或大小无效".into());
    }
    let installer_prefix = format!("{REPOSITORY}/releases/download/{tag}/");
    if !assets.iter().any(|a| a["name"].as_str().is_some_and(|name| name.ends_with("_x64-setup.exe"))
        && a["state"] == "uploaded" && a["size"].as_u64().is_some_and(|size| size > 0)
        && a["browser_download_url"].as_str().is_some_and(|url| url.starts_with(&installer_prefix))) {
        return Err("强制更新发布缺少可下载的Windows安装包".into());
    }
    Ok(Some((tag.to_string(), expected)))
}

fn limited_body(response: reqwest::blocking::Response) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    response.error_for_status().map_err(|e| e.to_string())?.take(LIMIT + 1)
        .read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > LIMIT as usize { return Err("更新规则响应过大".into()); }
    Ok(bytes)
}

fn fetch_policy() -> Result<Option<CachedRelease>, String> {
    let mut builder = reqwest::blocking::Client::builder().no_proxy().https_only(true)
        .user_agent("Game-Manage-Center/0.6 update-policy")
        .connect_timeout(Duration::from_secs(3)).timeout(Duration::from_secs(8));
    if let Some(proxy) = super::effective_proxy() {
        builder = builder.proxy(reqwest::Proxy::all(proxy).map_err(|e| e.to_string())?);
    }
    let client = builder.build().map_err(|e| e.to_string())?;
    let body = limited_body(client.get(RELEASE_API).header("Accept", "application/vnd.github+json")
        .send().map_err(|e| e.to_string())?)?;
    let release: serde_json::Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let Some((tag_name, url)) = policy_asset(&release)? else { return Ok(None); };
    let bytes = limited_body(client.get(url).send().map_err(|e| e.to_string())?)?;
    let cached = CachedRelease { tag_name, policy: serde_json::from_slice(&bytes).map_err(|e| e.to_string())? };
    cached.validate()?;
    Ok(Some(cached))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn policy(minimum: &str, revision: u64) -> CachedRelease {
        CachedRelease { tag_name: "v0.7.0".into(), policy: Policy { schema: "gm.update-policy/1".into(), revision, minimum_version: minimum.into(), message: "重要更新".into() } }
    }
    fn state() -> RequiredUpdateState {
        RequiredUpdateState::load(std::env::temp_dir().join(format!("gmc-policy-{}", uuid::Uuid::new_v4())).join("policy.json"))
    }
    fn cleanup(s: &RequiredUpdateState) {
        let parent = s.cache.parent().unwrap().canonicalize().unwrap();
        assert!(parent.starts_with(std::env::temp_dir().canonicalize().unwrap()));
        assert!(parent.file_name().unwrap().to_string_lossy().starts_with("gmc-policy-"));
        std::fs::remove_dir_all(parent).unwrap();
    }
    #[test] fn version_boundaries_and_upgraded_client() {
        let s = state();
        assert!(s.apply(Ok(Some(policy("0.6.1", 1))), "0.6.0").required);
        assert!(!s.status("0.6.1").required);
        assert!(!s.status("0.7.0").required);
        assert!(s.status("0.6.1-rc.1").required);
        cleanup(&s);
    }
    #[test] fn cached_requirement_survives_restart_offline_and_missing_asset() {
        let s = state(); s.apply(Ok(Some(policy("0.7.0", 1))), "0.6.0");
        let restarted = RequiredUpdateState::load(s.cache.clone());
        assert!(restarted.status("0.6.0").required);
        assert!(restarted.apply(Err("offline".into()), "0.6.0").required);
        assert!(restarted.apply(Ok(None), "0.6.0").required);
        cleanup(&s);
    }
    #[test] fn revision_prevents_rollback_and_allows_explicit_revocation() {
        let s = state();s.apply(Ok(Some(policy("0.7.0", 3))), "0.6.0");
        assert!(s.apply(Ok(Some(policy("0.0.0", 2))), "0.6.0").required);
        assert!(s.apply(Ok(Some(policy("0.0.0", 3))), "0.6.0").required);
        assert!(!s.apply(Ok(Some(policy("0.0.0", 4))), "0.6.0").required);
        assert!(!RequiredUpdateState::load(s.cache.clone()).status("0.6.0").required);
        cleanup(&s);
    }
    #[test] fn invalid_policies_cannot_lock_or_unlock() {
        let s=state(); assert!(!s.apply(Err("bad JSON".into()), "0.6.0").required);
        for min in ["banana", "0.6", "0.8.0", "0.7.0-rc.1"] { assert!(policy(min,1).validate().is_err()); }
        assert!(policy("0.6.0",0).validate().is_err());
        s.apply(Ok(Some(policy("0.7.0",1))), "0.6.0");
        assert!(s.apply(Ok(Some(policy("bad",2))), "0.6.0").required);
        cleanup(&s);
    }
    #[test] fn wrong_origin_draft_prerelease_and_oversized_assets_rejected() {
        let mut r=serde_json::json!({"tag_name":"v0.7.0","draft":false,"prerelease":false,"assets":[{"name":POLICY_FILE,"state":"uploaded","size":200,"browser_download_url":format!("{REPOSITORY}/releases/download/v0.7.0/{POLICY_FILE}")},{"name":"Game.Manage.Center_0.7.0_x64-setup.exe","state":"uploaded","size":1000,"browser_download_url":format!("{REPOSITORY}/releases/download/v0.7.0/Game.Manage.Center_0.7.0_x64-setup.exe")}]});
        assert!(policy_asset(&r).unwrap().is_some());
        r["assets"][0]["size"]=(LIMIT+1).into();assert!(policy_asset(&r).is_err());
        r["assets"][0]["size"]=200.into();
        r["prerelease"]=true.into();assert!(policy_asset(&r).is_err());r["prerelease"]=false.into();
        r["assets"][1]["state"]="new".into();assert!(policy_asset(&r).is_err());r["assets"][1]["state"]="uploaded".into();
        r["assets"][0]["browser_download_url"]="https://example.com/force.json".into();assert!(policy_asset(&r).is_err());
        r["assets"]=serde_json::json!([]);assert!(policy_asset(&r).unwrap().is_none());
        r["draft"]=true.into();assert!(policy_asset(&r).is_err());
    }
    #[test] fn bootstrap_blocks_business_and_corrupt_cache_does_not_create_a_requirement() {
        let s=state(); assert!(!s.can_use());assert!(!s.command_allowed("backup_game"));
        assert!(s.command_allowed("check_required_update"));
        std::fs::create_dir_all(s.cache.parent().unwrap()).unwrap();
        std::fs::write(&s.cache,b"{not json").unwrap();
        let loaded=RequiredUpdateState::load(s.cache.clone());
        assert!(!loaded.status("0.6.0").required);
        assert!(!loaded.apply(Err("offline".into()),"0.6.0").required);
        assert!(loaded.can_use());
        cleanup(&s);
    }
    #[test] fn native_command_gate_only_allows_update_exit_and_bootstrap() {
        for c in ["backup_game","restore_backup","download_trainer","save_settings","open_save_folder","check_app_update","anything_new"] { assert!(!allowed_command(c,false));assert!(allowed_command(c,true)); }
        for c in ["required_update_status","check_required_update","open_required_update","exit_app","app_info","get_settings","cancel_trainer_download"] { assert!(allowed_command(c,false)); }
    }
}
