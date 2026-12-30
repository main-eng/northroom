//! The person's devices as one set (`remote::set`): computers that each listen and dial.

use super::*;
use crate::remote::devices::Key;
use crate::remote::set::{now, Gone};
use std::sync::OnceLock;

/// One of the person's computers, as the app is: its links to others, and theirs to it.
struct Machine {
    folder: tempfile::TempDir,
    link: Arc<OnceLock<Link>>,
    reach: Arc<Reach>,
    desk: OneTerminal,
}

/// What `app::Own` is to the app. Weak, so a test's threads end with it.
struct Own {
    link: Weak<OnceLock<Link>>,
    desk: OneTerminal,
    refused: Arc<Mutex<Vec<String>>>,
}

impl Own {
    fn with<T>(&self, then: impl FnOnce(&Link) -> T) -> Option<T> {
        self.link.upgrade()?.get().map(then)
    }
}

impl Family for Own {
    fn set(&self) -> Option<Set> {
        self.with(|link| link.set(&self.desk)).flatten()
    }

    fn joined(&self, _name: &str) {
        self.with(|link| link.joins(&self.desk));
    }

    fn not_joined(&self, name: &str) {
        self.refused.relock().push(name.to_owned());
    }

    fn heard(&self, said: &Set) {
        self.with(|link| link.hears_set(said, &self.desk));
    }

    fn taken_out(&self, device: &str) {
        let key = parse_key_hex(device).expect("a key");
        self.with(|link| link.is_left_by(&key, &self.desk));
    }
}

impl Machine {
    fn called(name: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let desk = OneTerminal::default();
        let link = Arc::<OnceLock<Link>>::default();
        let events = Events {
            family: Box::new(Own {
                link: Arc::downgrade(&link),
                desk: desk.clone(),
                refused: Arc::default(),
            }),
            ..quiet()
        };
        let reach = Arc::new(Reach::open(folder.path(), name.to_owned(), events));
        *desk.reach.relock() = Arc::downgrade(&reach);
        let own = Link::start(folder.path(), Relays::None, name.to_owned(), desk.clone()).unwrap();
        own.tells_where(desk.clone());
        assert!(link.set(own).is_ok());
        Self {
            folder,
            link,
            reach,
            desk,
        }
    }

    fn link(&self) -> &Link {
        self.link.get().unwrap()
    }

    /// The person pastes the link `other` shows into this one.
    fn pastes_link_of(&self, other: &Self) {
        assert!(self.reach.pair(&local(&other.link().invite().unwrap())));
    }

    /// The computers it is connected to, by their names.
    fn reaches(&self) -> Vec<String> {
        let computers = self.reach.computers().into_iter();
        let mut up: Vec<String> = computers
            .filter(|seen| seen.standing == Standing::Connected)
            .map(|seen| seen.name)
            .collect();
        up.sort();
        up
    }

    fn lets_in(&self) -> Vec<String> {
        let mut names: Vec<String> = self.link().devices().into_iter().map(|one| one.1).collect();
        names.sort();
        names
    }

    fn comes_to_reach(&self, names: &[&str]) {
        found(&format!("{names:?} are reached"), || {
            (self.reaches() == names && self.lets_in() == names).then_some(())
        });
    }

    fn device_key(&self) -> Key {
        parse_key_hex(&self.reach.key()).unwrap()
    }

    /// What the person's phone says of it, called `name`.
    fn member(&self, name: &str) -> Member {
        Member {
            key: self.reach.key(),
            name: name.to_owned(),
            joined: now(),
            at: Some(found("where it is", || {
                self.link().set(&self.desk)?.members[0].at.clone()
            })),
        }
    }
}

/// The person's phone, which reaches every computer and none reaches.
fn phone() -> Member {
    Member {
        key: "ab".repeat(32),
        name: "Phone".to_owned(),
        joined: now(),
        at: None,
    }
}

#[test]
fn computers_that_pair_once_all_know_each_other_until_one_is_taken_out() {
    let desktop = Machine::called("Desktop");
    let laptop = Machine::called("Laptop");
    let office = Machine::called("Office");

    // One code, and each of the two shows the other.
    laptop.pastes_link_of(&desktop);
    laptop.comes_to_reach(&["Desktop"]);
    desktop.comes_to_reach(&["Laptop"]);

    // A third is paired with one of them only.
    office.pastes_link_of(&laptop);
    office.comes_to_reach(&["Desktop", "Laptop"]);
    laptop.comes_to_reach(&["Desktop", "Office"]);
    desktop.comes_to_reach(&["Laptop", "Office"]);

    // Taken out on one, it is out on every one, and it lets go of them.
    let key = office.device_key();
    desktop.link().forget(&key, &desktop.desk).unwrap();
    desktop.comes_to_reach(&["Laptop"]);
    laptop.comes_to_reach(&["Desktop"]);
    office.comes_to_reach(&[]);
    found("it keeps no computer", || {
        office.reach.computers().is_empty().then_some(())
    });
    // What each has heard by now does not bring it back.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(laptop.lets_in(), ["Desktop"]);
    assert_eq!(desktop.lets_in(), ["Laptop"]);

    // Paired again, it is one of them again.
    office.pastes_link_of(&desktop);
    laptop.comes_to_reach(&["Desktop", "Office"]);
    desktop.comes_to_reach(&["Laptop", "Office"]);
    office.comes_to_reach(&["Desktop", "Laptop"]);
}

#[test]
fn a_computer_is_asked_again_until_it_has_heard_of_this_one() {
    let (desktop, laptop) = (Machine::called("Desktop"), Machine::called("Laptop"));
    let told = |other: Member| Set::of(phone(), vec![other], Vec::new());
    // The phone that is paired with both tells the desktop first.
    let (first, second) = (laptop.member("Laptop"), desktop.member("Desktop"));
    desktop.link().hears_set(&told(first), &desktop.desk);
    found("the laptop turned the desktop away", || {
        let computers = desktop.reach.computers();
        (computers.first()?.standing == Standing::OutOfReach).then_some(())
    });
    assert_eq!(desktop.lets_in(), ["Laptop", "Phone"]);
    laptop.link().hears_set(&told(second), &laptop.desk);
    found("each reaches the other", || {
        (desktop.reaches() == ["Laptop"] && laptop.reaches() == ["Desktop"]).then_some(())
    });
}

/// A phone that was closed meanwhile tells what it knew.
#[test]
fn a_computer_that_was_taken_out_is_not_reached_for_one_that_has_not_heard() {
    let (laptop, office) = (Machine::called("Laptop"), Machine::called("Office"));
    let knew = Set::of(phone(), vec![office.member("Office")], Vec::new());
    laptop.link().hears_set(&knew, &laptop.desk);
    assert_eq!(laptop.reach.computers().len(), 1);
    laptop
        .link()
        .forget(&office.device_key(), &laptop.desk)
        .unwrap();
    found("it is let go of", || {
        laptop.reach.computers().is_empty().then_some(())
    });
    laptop.link().hears_set(&knew, &laptop.desk);
    assert_eq!(laptop.lets_in(), ["Phone"]);
    assert!(laptop.reach.computers().is_empty());
}

/// The desktop was taken out by a clock that is an hour ahead, and is paired again by the code of
/// either.
fn is_paired_again(by_code_of_the_desktop: bool) {
    let (desktop, laptop) = (Machine::called("Desktop"), Machine::called("Laptop"));
    laptop.pastes_link_of(&desktop);
    laptop.comes_to_reach(&["Desktop"]);
    desktop.comes_to_reach(&["Laptop"]);
    let gone = Gone {
        key: desktop.reach.key(),
        when: now() + 3_600_000,
    };
    let without = Set::of(phone(), Vec::new(), vec![gone]);
    laptop.link().hears_set(&without, &laptop.desk);
    found("neither knows the other", || {
        let knows = |one: &Machine, other: &str| {
            !one.reach.computers().is_empty() || one.lets_in().iter().any(|name| name == other)
        };
        (!knows(&laptop, "Desktop") && !knows(&desktop, "Laptop")).then_some(())
    });
    if by_code_of_the_desktop {
        laptop.pastes_link_of(&desktop);
    } else {
        desktop.pastes_link_of(&laptop);
    }
    let both = || desktop.reaches() == ["Laptop"] && laptop.reaches() == ["Desktop"];
    found("each reaches the other again", || both().then_some(()));
    // And goes on doing so once each has heard what the other knows.
    std::thread::sleep(Duration::from_millis(500));
    assert!(both());
}

#[test]
fn a_computer_is_paired_again_by_its_code_whatever_time_it_was_taken_out() {
    is_paired_again(true);
}

#[test]
fn a_computer_pairs_again_by_the_code_of_the_one_that_took_it_out() {
    is_paired_again(false);
}

/// It was off when the person took it out, and its window may show the other's drive.
#[test]
fn a_computer_that_is_turned_away_lets_go_of_the_drive_it_had() {
    let (desktop, laptop) = (Machine::called("Desktop"), Machine::called("Laptop"));
    let gone = Gone {
        key: desktop.reach.key(),
        when: now(),
    };
    let without = Set::of(phone(), Vec::new(), vec![gone]);
    laptop.link().hears_set(&without, &laptop.desk);
    let member = laptop.member("Laptop");
    let dialled = member.at.clone().expect("where it is").key;
    let knew = Set::of(phone(), vec![member], Vec::new());
    desktop.link().hears_set(&knew, &desktop.desk);
    found("it is let go of", || {
        (*desktop.desk.let_go.relock() == [dialled.clone()]).then_some(())
    });
    found("it is no longer listed", || {
        desktop.reach.computers().is_empty().then_some(())
    });
    assert_eq!(desktop.lets_in(), ["Phone"]);
}

#[test]
fn a_computer_paired_before_devices_were_a_set_is_told_and_believed_nothing() {
    let (desktop, laptop) = (Machine::called("Desktop"), Machine::called("Laptop"));
    laptop.pastes_link_of(&desktop);
    laptop.comes_to_reach(&["Desktop"]);
    let seen = laptop.reach.computers().remove(0);
    let linked = laptop.reach.inner.linked(&seen.key).unwrap();
    linked.computer.relock().device = None;
    linked.joins.store(false, Ordering::Relaxed);
    assert!(!linked.shares_set());
    let said = desktop.link().set(&desktop.desk).unwrap();
    assert!(!linked.may_say(&said));
    // Nor one that names itself by another computer's key.
    linked.computer.relock().device = Some("cd".repeat(32));
    assert!(!linked.may_say(&said));
    linked.computer.relock().device = Some(desktop.reach.key());
    assert!(linked.may_say(&said));
}

/// It forgot its last computer: it is another device, by another key, once it is paired again.
#[test]
fn a_phone_that_leaves_is_listed_no_more() {
    let laptop = Machine::called("Laptop");
    let own = laptop.folder.path().join("own.json");
    let mut devices = crate::remote::devices::Devices::open(&own, || [7; 32]);
    devices.pair(&[9; 32], "Phone").unwrap();
    let mut service = crate::remote::service::Service::new("Laptop".to_owned(), devices, false);
    let phone = Member {
        key: key_hex(&[9; 32]),
        name: "Phone".to_owned(),
        joined: now(),
        at: None,
    };
    let left = Gone {
        key: phone.key.clone(),
        when: now(),
    };
    let said = Ask::Set(Set::of(phone, Vec::new(), vec![left.clone()]));
    let said = serde_json::to_vec(&said).unwrap();
    service.opened(1, [9; 32]);
    let out = service.message(1, &said, &laptop.desk, Instant::now());
    assert!(out
        .iter()
        .any(|out| matches!(out, crate::remote::service::Out::Close(1))));
    assert!(service.devices().list().is_empty());
    assert_eq!(service.devices().gone(), [left]);
}

#[test]
fn a_program_here_and_a_device_that_was_taken_out_say_nothing_of_the_set() {
    let laptop = Machine::called("Laptop");
    let mut service = crate::remote::service::Service::new(
        "Laptop".to_owned(),
        crate::remote::devices::Devices::open(&laptop.folder.path().join("own.json"), || [7; 32]),
        false,
    );
    let friend = Member {
        key: "ab".repeat(32),
        name: "Friend".to_owned(),
        joined: now(),
        at: None,
    };
    let said = Ask::Set(Set::of(friend, Vec::new(), Vec::new()));
    let said = serde_json::to_vec(&said).unwrap();
    service.opened_here(1);
    let out = service.message(1, &said, &laptop.desk, Instant::now());
    assert!(out.is_empty() && service.devices().list().is_empty());
    service.opened(2, [9; 32]);
    service.message(2, &said, &laptop.desk, Instant::now());
    assert!(service.devices().list().is_empty());
}
