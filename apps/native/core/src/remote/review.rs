//! A phone decision belongs to exactly the permission the person saw. An
//! agent may reuse a request number after a turn, so include the log's live
//! revision and the session and conversation, as well as the details shown.
use crate::sessions::history::{Ask, Reading, Wants};
use crate::Relock;
use northroom_bridge::order::Order;
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Review {
    pub token: String,
    pub title: String,
    pub detail: String,
    pub allow: bool,
}

struct Pending {
    shown: Review,
    request: serde_json::Value,
    once: Option<String>,
}

impl Pending {
    fn new(session: &str, bridge: &str, revision: u64, ask: &Ask, detail: String) -> Option<Self> {
        if !matches!(ask.wants, Wants::Leave(_)) {
            return None;
        }
        let once = ask.allowing_once().map(|choice| choice.id.clone());
        let key = serde_json::to_vec(&(
            session,
            bridge,
            revision,
            &ask.request,
            &once,
            &ask.title,
            &detail,
        ))
        .ok()?;
        let token = format!("{:x}", Sha256::digest(key));
        // Never ask a person to approve a truncated operation, nor one asked by an agent
        // another started: its step is only counted on its row, so what it would do is unknown.
        let complete = ask.by.is_none()
            && detail.len() <= 32 * 1024
            && ask.title.len() <= 2048
            && !detail.contains("…")
            && !ask.title.ends_with("…");
        let allow = complete && once.is_some() && !ask.title.trim().is_empty();
        let shown = Review {
            token,
            allow,
            title: ask.title.chars().take(2048).collect(),
            detail: if complete {
                detail
            } else {
                "Review this request on your computer.".into()
            },
        };
        Some(Self {
            shown,
            request: ask.request.clone(),
            once,
        })
    }

    fn answer(self, token: &str, allow: bool) -> Option<Order> {
        if token != self.shown.token || (allow && !self.shown.allow) {
            return None;
        }
        Some(Order::Answer {
            request: self.request,
            option: if allow { self.once } else { None },
        })
    }
}

fn pending(session: &str, bridge: &str) -> Option<Pending> {
    let log = crate::app()
        .conversations
        .bridged(&crate::paths::get().bridge(), bridge)?;
    let mut reading = log.relock();
    reading.catch_up();
    review(session, bridge, &reading)
}

fn review(session: &str, bridge: &str, reading: &Reading) -> Option<Pending> {
    let live = reading.live();
    let ask = live.asks.first()?;
    let detail = ask
        .step
        .and_then(|(part, step)| reading.held_by(part, step))
        .unwrap_or_default();
    Pending::new(session, bridge, live.revision, ask, detail)
}

pub(super) fn describe(row: &mut super::protocol::Session) {
    let Some(bridge) = current(&row.id) else {
        return;
    };
    if row.activity == "needs-you" {
        row.review = pending(&row.id, &bridge).map(|pending| pending.shown);
    }
    row.bridge = Some(bridge);
}

fn current(session: &str) -> Option<String> {
    let sessions = crate::app().sessions.relock();
    let terminal = sessions.get(session)?;
    terminal
        .bridged()
        .then(|| terminal.logged().unwrap_or_default())
}

pub(super) fn decide(session: &str, token: &str, allow: bool) -> bool {
    let Some(bridge) = current(session) else {
        return false;
    };
    let Some(order) = pending(session, &bridge).and_then(|p| p.answer(token, allow)) else {
        return false;
    };
    submit(session, &bridge, &order)
}

pub(super) fn submit(session: &str, bridge: &str, order: &Order) -> bool {
    let sessions = crate::app().sessions.relock();
    let Some(terminal) = sessions.get(session) else {
        return false;
    };
    if !terminal.bridged() || terminal.logged().as_deref() != Some(bridge) {
        return false;
    }
    terminal.order(order);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::history::Choice;
    use serde_json::json;

    #[test]
    fn only_the_same_offer_can_be_allowed_once_or_declined() {
        let ask = Ask {
            request: json!(2),
            title: "Edit plan.md".into(),
            step: None,
            by: None,
            wants: Wants::Leave(vec![
                Choice {
                    id: "always".into(),
                    name: "Always".into(),
                    allows_once: false,
                },
                Choice {
                    id: "once".into(),
                    name: "Once".into(),
                    allows_once: true,
                },
            ]),
        };
        let offer = |session, bridge, revision| {
            Pending::new(session, bridge, revision, &ask, "Friday".into()).unwrap()
        };
        let key = offer("A", "log", 1).shown.token;
        assert!(offer("B", "log", 1).answer(&key, true).is_none());
        assert!(offer("A", "other", 1).answer(&key, true).is_none());
        assert!(offer("A", "log", 2).answer(&key, true).is_none());
        assert_eq!(
            offer("A", "log", 1).answer(&key, true),
            Some(Order::Answer {
                request: json!(2),
                option: Some("once".into())
            })
        );
        assert_eq!(
            offer("A", "log", 1).answer(&key, false),
            Some(Order::Answer {
                request: json!(2),
                option: None
            })
        );
        let mut permanent = ask;
        if let Wants::Leave(options) = &mut permanent.wants {
            options.pop();
        }
        let offer = Pending::new("A", "log", 1, &permanent, String::new()).unwrap();
        let token = offer.shown.token.clone();
        assert!(offer.answer(&token, true).is_none());
    }

    #[test]
    fn what_an_agent_another_started_asks_is_declined_from_the_phone_but_allowed_only_here() {
        // Its step is counted on its row, not kept, so what it would do cannot be shown: the
        // phone would ask the person to allow an edit they cannot see.
        let ask = Ask {
            request: json!(7),
            title: "Edit src/main.rs".into(),
            step: None,
            by: Some(("a1".into(), "Fix the build".into())),
            wants: Wants::Leave(vec![Choice {
                id: "once".into(),
                name: "Once".into(),
                allows_once: true,
            }]),
        };
        let offer = || Pending::new("A", "log", 1, &ask, String::new()).unwrap();
        let shown = offer().shown;
        assert!(!shown.allow);
        assert_eq!(shown.detail, "Review this request on your computer.");
        assert!(offer().answer(&shown.token, true).is_none());
        assert_eq!(
            offer().answer(&shown.token, false),
            Some(Order::Answer {
                request: json!(7),
                option: None
            })
        );
    }
}
