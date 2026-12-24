//! Two of a person's computers look alike (ADR-0032): each tells the other how Northroom looks
//! there once they are linked and each time the person changes it, and both show the look that was
//! changed last. What is said is the same either way (`Alike`), in the messages of this name.
//!
//! A theme that is a folder of the person's own may not be on the other computer, or not as it is
//! now. That computer then asks for it, part by part, and puts the look on once it has it all.

use crate::settings::appearance::Settings;
use crate::skin::share::carried::{made, newer, part, same, At, Coming, Made, Part};
use crate::skin::{is_shipped, shipped, Skin};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The settings file's `appearance` section.
pub type Kept = Map<String, Value>;

/// What one computer says to the other.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "about", rename_all = "kebab-case")]
pub enum Alike {
    /// How it looks there since `changed`, in milliseconds since 1970, and which theme that is
    /// when it is a folder of the person's.
    Look {
        changed: u64,
        appearance: Kept,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        theme: Option<Made>,
    },
    /// Send what the theme with `key` holds at `at`.
    Wants { key: String, at: At },
    /// That part of the file called `file`, as base64; `next` is where the theme goes on.
    Part {
        key: String,
        at: At,
        file: String,
        data: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next: Option<At>,
    },
}

/// How this computer's Northroom looks, for the ones it is linked with.
pub trait Wearer: Send + Sync {
    /// When the person last changed it (`Settings::since`).
    fn since(&self) -> u64;
    fn settings(&self) -> Settings;
    /// The person made it look like `appearance` on another computer at `changed`.
    fn follow(&self, changed: u64, appearance: Kept);
}

/// A look whose theme is on its way here.
struct Awaited {
    changed: u64,
    appearance: Kept,
    theme: Coming,
}

/// What came of something the other computer said: what to say back, and the look to put on.
#[derive(Default)]
pub struct Heard {
    pub say: Option<Alike>,
    pub follow: Option<(u64, Kept)>,
}

/// One link's side of it.
#[derive(Default)]
pub struct Exchange {
    /// The latest change both computers know of.
    known: u64,
    awaited: Option<Awaited>,
}

/// The skin `settings` has on, when it is a folder of the person's own.
fn own(settings: &Settings) -> Option<Skin> {
    let shipped = shipped::is_shipped(&settings.skin);
    settings.folder_skin().filter(|_| !shipped)
}

/// `appearance` with the theme `key` in it called `id`, as it is here, where its key is `here`.
fn named_here(mut appearance: Kept, key: &str, skin: &Skin) -> Kept {
    appearance.insert("skin".to_owned(), skin.id.clone().into());
    if let Some(Value::Object(changes)) = appearance.get_mut("changes") {
        if let Some(changed) = changes.remove(key) {
            changes.insert(skin.key().to_owned(), changed);
        }
    }
    appearance
}

impl Exchange {
    /// What to say of the look here when the other computer does not know of its last change.
    pub fn says(&mut self, wearer: &dyn Wearer) -> Option<Alike> {
        if wearer.since() <= self.known {
            return None;
        }
        let settings = wearer.settings();
        self.known = settings.since;
        let theme = own(&settings).zip(settings.skins_folder());
        Some(Alike::Look {
            changed: settings.since,
            appearance: settings.kept(),
            theme: theme.and_then(|(skin, skins)| made(&skins, &skin)),
        })
    }

    /// The other computer said `said`.
    pub fn hears(&mut self, said: Alike, wearer: &dyn Wearer) -> Heard {
        match said {
            Alike::Look {
                changed,
                appearance,
                theme,
            } => {
                self.known = self.known.max(changed);
                if changed <= wearer.since() {
                    return Heard::default();
                }
                self.awaited = None;
                self.looks(changed, appearance, theme, &wearer.settings())
            }
            Alike::Wants { key, at } => {
                let skins = wearer.settings().skins_folder();
                let part = skins.and_then(|skins| part(&skins, &key, at));
                Heard {
                    say: part.map(|part| Alike::Part {
                        key,
                        at,
                        file: part.file,
                        data: super::bytes::written(&part.bytes),
                        next: part.next,
                    }),
                    follow: None,
                }
            }
            Alike::Part {
                key,
                at,
                file,
                data,
                next,
            } => {
                let bytes = super::bytes::read(&data).unwrap_or_default();
                let part = Part {
                    at,
                    file,
                    bytes,
                    next,
                };
                self.takes(&key, &part, wearer)
            }
        }
    }

    /// The other computer looks like `appearance`, which was changed later than `mine`.
    fn looks(
        &mut self,
        changed: u64,
        appearance: Kept,
        theme: Option<Made>,
        mine: &Settings,
    ) -> Heard {
        let follow = |appearance: Kept| Heard {
            say: None,
            follow: Some((changed, appearance)),
        };
        let Some((theme, skins)) = theme.zip(mine.skins_folder()) else {
            // One of a later version's is not here: this computer stays as it is.
            let skin = appearance.get("skin").and_then(Value::as_str);
            let known = skin.is_none_or(|skin| is_shipped(skin) || shipped::is_shipped(skin));
            return if known {
                follow(appearance)
            } else {
                Heard::default()
            };
        };
        if let Some(skin) = same(&skins, &theme) {
            return follow(named_here(appearance, &theme.key, &skin));
        }
        // Its files were changed here since, by an agent at work on it, say. They stay, and as this
        // is then the later look, the other computer hears of it and asks for them.
        if let Some(skin) = newer(&skins, &theme) {
            return Heard {
                say: None,
                follow: Some((changed + 1, named_here(appearance, &theme.key, &skin))),
            };
        }
        match Coming::begin(&skins, theme) {
            Ok(theme) => {
                self.awaited = Some(Awaited {
                    changed,
                    appearance,
                    theme,
                });
                Heard {
                    say: self.asks(),
                    follow: None,
                }
            }
            Err(why) => {
                eprintln!("computers\tno theme can be brought here: {why}");
                Heard::default()
            }
        }
    }

    /// What asks for the next part of the theme on its way here.
    fn asks(&self) -> Option<Alike> {
        let (theme, at) = self.awaited.as_ref()?.theme.wants();
        Some(Alike::Wants {
            key: theme.key.clone(),
            at,
        })
    }

    fn takes(&mut self, key: &str, part: &Part, wearer: &dyn Wearer) -> Heard {
        // The person changed the look again meanwhile: a theme on its way is no longer wanted.
        let since = wearer.since();
        drop(self.awaited.take_if(|awaited| awaited.changed <= since));
        let wanted = |awaited: &&mut Awaited| {
            let (theme, at) = awaited.theme.wants();
            theme.key == key && at == part.at
        };
        let Some(awaited) = self.awaited.as_mut().filter(wanted) else {
            return Heard::default();
        };
        match awaited.theme.take(part) {
            Ok(None) => {
                return Heard {
                    say: self.asks(),
                    follow: None,
                }
            }
            Ok(Some(_)) => {}
            Err(why) => {
                eprintln!("computers\ta theme was not brought here: {why}");
                self.awaited = None;
                return Heard::default();
            }
        }
        let whole = self.awaited.take().zip(wearer.settings().skins_folder());
        let follow = whole.and_then(|(awaited, skins)| {
            let (theme, _) = awaited.theme.wants();
            let skin = same(&skins, theme)?;
            let appearance = named_here(awaited.appearance, &theme.key, &skin);
            Some((awaited.changed, appearance))
        });
        Heard { say: None, follow }
    }
}

#[cfg(test)]
pub(crate) mod tests;
