//! Names for the member ID lists in the panel. Read-only: nothing here changes a member.
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use serde::Serialize;
use serenity::all::{GuildId, Member, UserId};

use crate::state::AppCore;

/// Same bound as the largest member list (`trustedUserIds`, `blockedUserIds`).
const MAX_IDS: usize = 200;
const SEARCH_LIMIT: u64 = 8;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberInfo {
    pub id: String,
    pub name: String,
    pub handle: String,
    pub avatar_url: String,
}

impl From<&Member> for MemberInfo {
    fn from(member: &Member) -> Self {
        Self {
            id: member.user.id.to_string(),
            name: member.display_name().to_owned(),
            handle: member.user.name.clone(),
            avatar_url: member.face(),
        }
    }
}

fn parse_ids(ids: &[String]) -> Result<Vec<UserId>> {
    if ids.len() > MAX_IDS {
        bail!("Too many member IDs.");
    }
    let mut parsed = Vec::with_capacity(ids.len());
    for id in ids {
        let value = id
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|v| *v != 0)
            .context("Invalid member ID.")?;
        let user = UserId::new(value);
        if !parsed.contains(&user) {
            parsed.push(user);
        }
    }
    Ok(parsed)
}

/// Search text is sent to Discord as is; keep it short and never empty.
fn search_query(query: &str) -> Option<&str> {
    let query = query.trim();
    (!query.is_empty() && query.chars().count() <= 32).then_some(query)
}

fn merge(found: &mut Vec<MemberInfo>, info: MemberInfo) {
    if !found.iter().any(|known| known.id == info.id) {
        found.push(info);
    }
}

async fn connection(
    core: &Arc<AppCore>,
) -> Result<(
    Arc<serenity::all::Cache>,
    Arc<serenity::all::Http>,
    Vec<GuildId>,
)> {
    let cache = {
        let runtime = core.bot_runtime.lock().await;
        runtime
            .as_ref()
            .context("The Discord bot is not running.")?
            .cache
            .clone()
    };
    if !core.bot_status.read().await.connected {
        bail!("The Discord bot is not connected.");
    }
    let http = core
        .discord_http()
        .await
        .context("The Discord bot is not running.")?;
    let guilds = cache.guilds();
    if guilds.is_empty() {
        bail!("Relay has not joined a Discord server.");
    }
    Ok((cache, http, guilds))
}

/// The members among `ids` that are still in one of the bot's servers. A missing ID is simply
/// absent from the result, so the panel can show it as not found.
pub(crate) async fn resolve_members(
    core: &Arc<AppCore>,
    ids: &[String],
) -> Result<Vec<MemberInfo>> {
    let users = parse_ids(ids)?;
    if users.is_empty() {
        return Ok(Vec::new());
    }
    let (cache, http, guilds) = connection(core).await?;
    let mut found = Vec::new();
    for user in users {
        if let Some(member) = lookup_member(&cache, &http, &guilds, user).await? {
            found.push(member);
        }
    }
    Ok(found)
}

async fn lookup_member(
    cache: &Arc<serenity::all::Cache>,
    http: &serenity::all::Http,
    guilds: &[GuildId],
    user: UserId,
) -> Result<Option<MemberInfo>> {
    let mut unavailable = false;
    for guild in guilds {
        match guild.member((cache, http), user).await {
            Ok(member) => return Ok(Some(MemberInfo::from(&member))),
            Err(serenity::Error::Http(serenity::http::HttpError::UnsuccessfulRequest(
                response,
            ))) if matches!(response.error.code, 10_007 | 10_013) => (),
            Err(_) => unavailable = true,
        }
    }
    if unavailable {
        bail!("Discord could not verify the member.");
    }
    Ok(None)
}

/// Members whose username or server nickname starts with `query`, plus an exact ID match.
pub(crate) async fn search_members(core: &Arc<AppCore>, query: &str) -> Result<Vec<MemberInfo>> {
    let Some(query) = search_query(query) else {
        return Ok(Vec::new());
    };
    if query.len() >= 17 && query.bytes().all(|b| b.is_ascii_digit()) {
        return resolve_members(core, &[query.to_owned()]).await;
    }
    let (_, http, guilds) = connection(core).await?;
    let mut found = Vec::new();
    let mut last_error = None;
    for guild in guilds {
        match guild
            .search_members(http.as_ref(), query, Some(SEARCH_LIMIT))
            .await
        {
            Ok(members) => members
                .iter()
                .for_each(|member| merge(&mut found, MemberInfo::from(member))),
            Err(error) => last_error = Some(error),
        }
    }
    if found.is_empty()
        && let Some(error) = last_error
    {
        return Err(error).context("Discord refused the member search.");
    }
    found.truncate(SEARCH_LIMIT as usize);
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_numeric_bounded_and_deduplicated() {
        let ids = parse_ids(&[" 853288882178883604".into(), "853288882178883604".into()]).unwrap();
        assert_eq!(ids, [UserId::new(853288882178883604)]);
        for bad in ["", "0", "abc", "-5", "<@123>"] {
            assert!(parse_ids(&[bad.into()]).is_err(), "{bad}");
        }
        assert!(parse_ids(&vec!["1".to_owned(); MAX_IDS + 1]).is_err());
        assert!(parse_ids(&[]).unwrap().is_empty());
    }

    #[test]
    fn search_text_is_trimmed_and_bounded() {
        assert_eq!(search_query("  nyx "), Some("nyx"));
        assert_eq!(search_query("   "), None);
        assert_eq!(search_query(&"a".repeat(33)), None);
    }

    #[tokio::test]
    async fn only_unknown_member_responses_confirm_absence() {
        use axum::{
            Json, Router,
            http::{StatusCode, Uri},
        };
        let service = Router::new().fallback(|uri: Uri| async move {
            let (status, code) = if uri.path().contains("/guilds/1/") {
                (StatusCode::NOT_FOUND, 10_007)
            } else if uri.path().contains("/guilds/3/") {
                (StatusCode::NOT_FOUND, 10_013)
            } else {
                (StatusCode::FORBIDDEN, 50_013)
            };
            (
                status,
                Json(serde_json::json!({"code":code,"message":"fixture"})),
            )
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
        let http = serenity::http::HttpBuilder::new("fixture")
            .proxy(format!("http://{addr}"))
            .ratelimiter_disabled(true)
            .build();
        let cache = Arc::new(serenity::all::Cache::default());
        let user = UserId::new(8);
        let absent = GuildId::new(1);
        let denied = GuildId::new(2);
        let unknown_user = GuildId::new(3);
        assert!(
            lookup_member(&cache, &http, &[absent, unknown_user], user)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            lookup_member(&cache, &http, &[absent, denied], user)
                .await
                .is_err()
        );
        server.abort();
    }

    #[test]
    fn member_info_uses_the_server_name_and_keeps_one_entry_per_id() {
        let member: Member = serde_json::from_value(serde_json::json!({
            "user": {"id": "42", "username": "nyxara", "global_name": "Nyx", "avatar": null, "discriminator": "0"},
            "nick": "Nyxara",
            "roles": [],
            "joined_at": "2024-01-01T00:00:00Z",
            "deaf": false,
            "mute": false,
            "flags": 0,
            "guild_id": "7"
        }))
        .unwrap();
        let info = MemberInfo::from(&member);
        assert_eq!(
            (info.id.as_str(), info.name.as_str(), info.handle.as_str()),
            ("42", "Nyxara", "nyxara")
        );
        assert!(info.avatar_url.starts_with("https://cdn.discordapp.com/"));
        let mut found = vec![info.clone()];
        merge(&mut found, info);
        assert_eq!(found.len(), 1);
    }
}
