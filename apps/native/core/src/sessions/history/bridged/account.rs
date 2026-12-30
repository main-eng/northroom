//! Signing in to an agent, and the account the person is signed in with: the ways of signing
//! in the bridge lists when the agent opens no conversation without one, which the person
//! picks among as they answer anything asked; the account as the agent tells of it; and
//! whether it signs the person out when asked.

use super::{list_at, text_at};
use crate::sessions::history::{Account, Ask, Held, Wants, Way};
use crate::strings;
use serde_json::Value;

/// The notice an agent tells of the account by (the protocol's; Claude's and Codex's adapters
/// send it as a conversation opens and when the account changes).
pub(super) const TOLD: &str = "auth/status_update";
/// How the notice says the person is signed in.
const SIGNED_IN: &str = "authenticated";
/// Where an agent says, as it begins, that it signs the person out when asked.
const SIGNS_OUT_AT: &str = "/agentCapabilities/auth/logout";

/// The bridge lists the agent's `ways` of signing in, in its `note`: the person is asked
/// which, in place of any list of them from before. The note is what is asked by, which no
/// request of an agent's is the same as.
pub(super) fn asked(note: &Value, ways: &Value, held: &mut Held) {
    let way = |way: &Value| {
        Some(Way {
            id: text_at(way, "/id")?.to_owned(),
            name: text_at(way, "/name")?.to_owned(),
            about: text_at(way, "/about").unwrap_or("").to_owned(),
            anywhere: way.get("anywhere") == Some(&Value::Bool(true)),
        })
    };
    let ways: Vec<Way> = ways
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(way)
        .collect();
    held.live.asks.retain(|ask| !asks_sign_in(ask));
    let language = crate::ffi::interface_language();
    held.live.asks.push(Ask {
        request: note.clone(),
        title: strings::text(language, strings::key::SESSIONS_AGENT_SIGN_IN).to_owned(),
        wants: Wants::SignIn(ways),
        step: None,
        by: None,
    });
    held.live.revision += 1;
}

fn asks_sign_in(ask: &Ask) -> bool {
    matches!(ask.wants, Wants::SignIn(_))
}

/// The person picked a way, and the agent is signing them in: they are asked no longer.
pub(super) fn picked(held: &mut Held) {
    if held.live.asks.iter().any(asks_sign_in) {
        held.live.asks.retain(|ask| !asks_sign_in(ask));
        held.live.revision += 1;
    }
}

/// The agent tells of the account: the one in use of those it names, while it says the
/// person is signed in, and none otherwise.
pub(super) fn told(params: &Value, held: &mut Held) {
    let in_use = |account: &&Value| account.get("active") != Some(&Value::Bool(false));
    let account = list_at(params, "/accounts")
        .find(in_use)
        .filter(|_| text_at(params, "/state") == Some(SIGNED_IN))
        .map(|account| Account {
            label: text_at(account, "/label").unwrap_or("").trim().to_owned(),
            email: text_at(account, "/email").unwrap_or("").trim().to_owned(),
        });
    account_is(account, held);
}

/// The person was signed out: the agent has no account of theirs until it tells of one.
pub(super) fn signed_out(held: &mut Held) {
    account_is(None, held);
}

fn account_is(account: Option<Account>, held: &mut Held) {
    if account != held.live.account {
        held.live.account = account;
        held.live.revision += 1;
    }
}

/// The agent said what it can do, in `result`, as it began: whether it signs the person out
/// when asked.
pub(super) fn begun(result: &Value, held: &mut Held) {
    let Some(signs_out) = result.pointer(SIGNS_OUT_AT) else {
        return;
    };
    held.live.signs_out = !matches!(signs_out, Value::Null | Value::Bool(false));
}
