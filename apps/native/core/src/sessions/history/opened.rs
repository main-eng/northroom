//! What an agent's next conversation opens with, as the app's bridge keeps it
//! (`northroom_bridge::next`). An agent says what it is set to only once it is open, a third
//! of a second or more after its conversation shows; until then this is what it will say.

use super::{bridged, Held, Live, Role, Setting};
use crate::terminal::agent::Agent;
use northroom_bridge::next;
use serde_json::json;
use std::path::Path;

/// The options `agent`'s next conversation opens with, from what the bridge `keeps_in` its
/// folder. Nothing for an agent that never opened one through it.
pub fn opens_with(keeps_in: &Path, agent: Agent) -> Vec<Setting> {
    let Some(agent) = agent.bridged() else {
        return Vec::new();
    };
    let mut held = Held::default();
    bridged::answered(&next::read(keeps_in, agent).opens, &mut held);
    held.live.settings
}

/// What the box `agent`'s next conversation begins in offers of it (`sessions::begin`): the
/// commands the agent last said it takes, and the options that are carried to a new
/// conversation, its model and effort, each with the values one can start with.
pub fn starts_with(keeps_in: &Path, agent: Agent) -> Live {
    let Some(name) = agent.bridged() else {
        return Live::default();
    };
    offers(&next::read(keeps_in, name))
}

/// What the box offers of an agent whose next conversation opens with `next`.
pub fn offers(next: &next::Next) -> Live {
    let mut held = Held::default();
    bridged::answered(&next.opens, &mut held);
    bridged::lists(&json!({ "availableCommands": next.commands }), &mut held);
    let mut live = held.live;
    live.settings
        .retain(|setting| matches!(setting.role, Role::Model | Role::Effort));
    for setting in &mut live.settings {
        // The hardest thinking is for one conversation alone, unless the agent's own settings
        // have it.
        let (role, current) = (setting.role, setting.current.clone());
        setting
            .values
            .retain(|value| role != Role::Effort || value.id != next::MOST || value.id == current);
    }
    live
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_bridge_kept_reads_as_the_agent_s_options() {
        let folder = tempfile::tempdir().expect("folder");
        assert!(opens_with(folder.path(), Agent::Claude).is_empty());
        let said = json!({
            "configOptions": [{ "id": "effort", "category": "thought_level", "type": "select",
                "currentValue": "high", "options": [{ "value": "high", "name": "High" }] }],
            "modes": { "currentModeId": "plan", "availableModes": [{ "id": "plan" }] },
        });
        let change = next::opened(&said, &[]).expect("a change");
        next::keep(folder.path(), "claude-acp", &change).expect("kept");
        let settings = opens_with(folder.path(), Agent::Claude);
        let current: Vec<&str> = settings.iter().map(|one| one.current.as_str()).collect();
        assert_eq!(current, ["high", "plan"]);
        assert!(opens_with(folder.path(), Agent::Codex).is_empty());
        // Cursor's session is its own terminal program.
        assert!(opens_with(folder.path(), Agent::Cursor).is_empty());
    }

    #[test]
    fn a_new_conversation_s_box_offers_what_one_can_start_with() {
        let folder = tempfile::tempdir().expect("folder");
        let none = starts_with(folder.path(), Agent::Claude);
        assert!(none.settings.is_empty() && none.commands.is_empty());
        let said = |effort: &str| {
            json!({ "configOptions": [
                { "id": "effort", "category": "thought_level", "type": "select",
                    "currentValue": effort,
                    "options": [{ "value": "high", "name": "High" },
                        { "value": "max", "name": "Max" }] },
                { "id": "mode", "category": "mode", "type": "select", "currentValue": "plan",
                    "options": [{ "value": "plan", "name": "Plan" }] },
            ] })
        };
        let efforts = |effort: &str| {
            let change = next::opened(&said(effort), &[]).expect("a change");
            next::keep(folder.path(), "claude-acp", &change).expect("kept");
            let live = starts_with(folder.path(), Agent::Claude);
            let [setting] = live.settings.as_slice() else {
                panic!("{:?}", live.settings);
            };
            let values = setting.values.iter().map(|value| value.id.clone());
            values.collect::<Vec<_>>()
        };
        assert_eq!(efforts("high"), ["high"]);
        assert_eq!(efforts("max"), ["high", "max"]);
        let commands = json!([{ "name": "review", "description": "Review" }]);
        next::keep_commands(folder.path(), "claude-acp", &commands).expect("kept");
        let live = starts_with(folder.path(), Agent::Claude);
        assert_eq!(live.commands[0].name, "review");
    }
}
