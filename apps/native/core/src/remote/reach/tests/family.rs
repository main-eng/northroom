//! The person's devices as one set (`remote::set`): computers that each listen and dial.

use super::*;
use crate::remote::devices::Key;
use crate::remote::set::now;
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
    let member = |machine: &Machine, name: &str| Member {
        key: machine.reach.key(),
        name: name.to_owned(),
        joined: now(),
        at: Some(found("where it is", || {
            machine.link().set(&machine.desk)?.members[0].at.clone()
        })),
    };
    let phone = Member {
        key: "ab".repeat(32),
        name: "Phone".to_owned(),
        joined: now(),
        at: None,
    };
    let told = |other: Member| Set::of(phone.clone(), vec![other], Vec::new());
    // The phone that is paired with both tells the desktop first.
    let (first, second) = (member(&laptop, "Laptop"), member(&desktop, "Desktop"));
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
