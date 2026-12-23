//! What an agent's next conversation opens with, as the app's bridge keeps it
//! (`northroom_bridge::next`). An agent says what it is set to only once it is open, a third
//! of a second or more after its conversation shows; until then this is what it will say.

use super::{bridged, Held, Setting};
use crate::terminal::agent::Agent;
use northroom_bridge::next;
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
}
