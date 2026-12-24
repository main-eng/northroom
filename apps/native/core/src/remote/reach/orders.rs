//! What the person orders a conversation's bridge on another computer to do, until that computer
//! says it was done. A link can go at any moment, with an order or its answer on the way, so an
//! order is said again on the next link, and named, so that computer does it once however often
//! it hears it (`remote::service`). Files said with a message are on this computer: they are sent
//! there first, and the message names them as they are there. So are files dropped on a terminal.
//! One of that computer's own is only named.

use crate::remote::protocol::Ask;
use crate::terminal::input::reference_text;
use northroom_bridge::order::Order;
use std::path::{Path, PathBuf};

/// The most of a file one message carries.
const PIECE_BYTES: usize = 512 * 1024;

/// One order, not yet known to be done.
struct Given {
    token: String,
    session: String,
    what: What,
    /// The files said with it, each with where it is there if it is that computer's own; and
    /// where each that has arrived is there, in the same order.
    files: Vec<(PathBuf, Option<String>)>,
    placed: Vec<String>,
    /// It is on its way on the link there is.
    said: bool,
}

/// What is done there once its files have arrived.
enum What {
    /// The bridge that runs `conversation` is ordered this.
    Order { conversation: String, order: Order },
    /// The files are named in the terminal, as files dropped on it are. Nothing says it was
    /// done, so it is said once.
    Named,
}

impl Given {
    /// The name the file sent next goes by.
    fn file_token(&self) -> String {
        format!("{}-{}", self.token, self.placed.len())
    }

    fn says(&self) -> bool {
        match &self.what {
            What::Order { order, .. } => matches!(order, Order::Say { .. }),
            What::Named => true,
        }
    }

    /// What says it: the next of its files, or the order once they are all there. `None` for a
    /// file that can't be read any more.
    fn asks(&mut self) -> Option<Vec<Ask>> {
        while let Some((file, there)) = self.files.get(self.placed.len()) {
            let Some(there) = there else {
                return pieces(file, &self.file_token());
            };
            self.placed.push(there.clone());
        }
        let session = self.session.clone();
        Some(vec![match &self.what {
            What::Order {
                conversation,
                order,
            } => Ask::Order {
                token: self.token.clone(),
                session,
                conversation: conversation.clone(),
                line: self.names_files(order).line(),
            },
            What::Named => Ask::Type {
                session,
                text: reference_text(&self.named()),
            },
        }])
    }

    /// Its files as they are there.
    fn named(&self) -> Vec<PathBuf> {
        self.placed.iter().map(PathBuf::from).collect()
    }

    /// `order` with its files as they are there.
    fn names_files(&self, order: &Order) -> Order {
        match order {
            Order::Say { text, .. } => Order::Say {
                text: text.clone(),
                files: self.placed.clone(),
            },
            other => other.clone(),
        }
    }

    /// Whether nothing will say that it was done, once it is `said` whole.
    fn is_over(&self) -> bool {
        matches!(self.what, What::Named) && self.placed.len() == self.files.len()
    }
}

/// The messages that send `file` under the name `token`.
fn pieces(file: &PathBuf, token: &str) -> Option<Vec<Ask>> {
    let bytes = std::fs::read(file).ok()?;
    let name = file.file_name()?.to_str()?.to_owned();
    let count = bytes.len().div_ceil(PIECE_BYTES).max(1);
    let piece = |at: usize| {
        let from = at * PIECE_BYTES;
        let to = bytes.len().min(from + PIECE_BYTES);
        Ask::Upload {
            token: token.to_owned(),
            name: name.clone(),
            from,
            data: crate::remote::bytes::written(&bytes[from..to]),
            last: at + 1 == count,
            beside: true,
        }
    };
    Some((0..count).map(piece).collect())
}

/// The orders one other computer has not yet said were done, oldest first.
#[derive(Default)]
pub struct Orders(Vec<Given>);

impl Orders {
    /// Takes `order`, for the conversation session `session` is in; `next` says what to send.
    /// `there` is where a file is on that computer, if it is one of its own.
    pub fn give(
        &mut self,
        session: &str,
        conversation: &str,
        order: &Order,
        there: impl Fn(&Path) -> Option<String>,
    ) {
        let files = match order {
            Order::Say { files, .. } => files.iter().map(PathBuf::from).collect(),
            _ => Vec::new(),
        };
        let what = What::Order {
            conversation: conversation.to_owned(),
            order: order.clone(),
        };
        self.take(session, what, files, there);
    }

    /// Takes `files` to be named in the terminal of `session`, as files dropped on it are.
    pub fn name(
        &mut self,
        session: &str,
        files: &[PathBuf],
        there: impl Fn(&Path) -> Option<String>,
    ) {
        self.take(session, What::Named, files.to_vec(), there);
    }

    fn take(
        &mut self,
        session: &str,
        what: What,
        files: Vec<PathBuf>,
        there: impl Fn(&Path) -> Option<String>,
    ) {
        let known = |file: PathBuf| {
            let there = there(&file);
            (file, there)
        };
        self.0.push(Given {
            token: token(),
            session: session.to_owned(),
            what,
            files: files.into_iter().map(known).collect(),
            placed: Vec::new(),
            said: false,
        });
    }

    /// What is to be sent now. What is said in a session waits for what was said before it,
    /// whose files may still be on their way; a stop waits for nothing.
    pub fn next(&mut self) -> Vec<Ask> {
        let mut asks = Vec::new();
        let mut speaking = Vec::new();
        self.0.retain_mut(|given| {
            let waits = given.says() && speaking.contains(&given.session);
            if !waits && !given.said {
                let Some(said) = given.asks() else {
                    eprintln!("computers\ta file said with a message can't be read any more");
                    return false;
                };
                given.said = true;
                asks.extend(said);
            }
            if given.said && given.is_over() {
                return false;
            }
            if given.placed.len() < given.files.len() {
                speaking.push(given.session.clone());
            }
            true
        });
        asks
    }

    /// The other computer answered what goes by `token`: it did it, with `placed` where a file
    /// is there now, or it did not (`ok`).
    pub fn answered(&mut self, token: &str, ok: bool, placed: Option<String>) {
        let sends = |given: &Given| given.placed.len() < given.files.len();
        let file = |given: &&mut Given| sends(given) && given.file_token() == token;
        match (self.0.iter_mut().find(file), ok, placed) {
            (Some(given), true, Some(placed)) => {
                given.placed.push(placed);
                given.said = false;
            }
            (Some(given), _, _) => {
                let token = given.token.clone();
                self.0.retain(|given| given.token != token);
            }
            (None, _, _) => self.0.retain(|given| given.token != token),
        }
    }

    /// The link went: what was on its way may not have arrived, and is said again on the next.
    pub fn link_went(&mut self) {
        for given in &mut self.0 {
            given.said = false;
        }
    }
}

/// A name no other order has.
pub(super) fn token() -> String {
    let bytes = northroom_link::Secret::generate().to_bytes();
    crate::remote::devices::key_hex(&bytes)[..32].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(text: &str, files: &[String]) -> Order {
        Order::Say {
            text: text.to_owned(),
            files: files.to_vec(),
        }
    }

    /// The tokens and orders among `asks`.
    fn ordered(asks: &[Ask]) -> Vec<(String, Order)> {
        let orders = asks.iter().filter_map(|ask| match ask {
            Ask::Order { token, line, .. } => Some((token.clone(), Order::read(line)?)),
            _ => None,
        });
        orders.collect()
    }

    #[test]
    fn an_order_is_said_on_each_link_until_it_was_done_under_one_name() {
        let mut orders = Orders::default();
        orders.give("s1", "c1", &say("one", &[]), |_| None);
        orders.give("s1", "c1", &Order::Stop, |_| None);
        let first = ordered(&orders.next());
        assert_eq!(first.len(), 2);
        assert_eq!((&first[0].1, &first[1].1), (&say("one", &[]), &Order::Stop));
        assert!(orders.next().is_empty(), "it is on its way");
        orders.answered(&first[1].0, true, None);
        orders.link_went();
        assert_eq!(ordered(&orders.next()), first[..1]);
        orders.answered(&first[0].0, true, None);
        orders.link_went();
        assert!(orders.next().is_empty());
    }

    #[test]
    fn a_message_goes_after_its_files_and_what_is_said_next_after_it() {
        let folder = tempfile::tempdir().unwrap();
        let picture = folder.path().join("Screen.png");
        std::fs::write(&picture, vec![7; PIECE_BYTES + 1]).unwrap();
        let mut orders = Orders::default();
        let here = picture.to_str().unwrap().to_owned();
        orders.give(
            "s1",
            "c1",
            &say("look", std::slice::from_ref(&here)),
            |_| None,
        );
        orders.give("s1", "c1", &say("and this", &[]), |_| None);
        orders.give("s1", "c1", &Order::Stop, |_| None);
        orders.give("s2", "c2", &say("elsewhere", &[]), |_| None);

        let asks = orders.next();
        let sent: Vec<(usize, bool)> = asks
            .iter()
            .filter_map(|ask| match ask {
                Ask::Upload { from, last, .. } => Some((*from, *last)),
                _ => None,
            })
            .collect();
        assert_eq!(sent, [(0, false), (PIECE_BYTES, true)]);
        // A stop and another session's words pass the file by.
        let passed: Vec<Order> = ordered(&asks).into_iter().map(|one| one.1).collect();
        assert_eq!(passed, [Order::Stop, say("elsewhere", &[])]);

        let Some(Ask::Upload { token, .. }) = asks.first() else {
            panic!("the file goes first");
        };
        orders.answered(token, true, Some("/there/Screen.png".to_owned()));
        let said: Vec<Order> = ordered(&orders.next())
            .into_iter()
            .map(|one| one.1)
            .collect();
        assert_eq!(
            said,
            [
                say("look", &["/there/Screen.png".to_owned()]),
                say("and this", &[])
            ]
        );
    }

    #[test]
    fn a_message_whose_file_did_not_arrive_is_let_go_and_holds_up_nothing() {
        let mut orders = Orders::default();
        orders.give(
            "s1",
            "c1",
            &say("look", &["/not/here.png".to_owned()]),
            |_| None,
        );
        orders.give("s1", "c1", &say("next", &[]), |_| None);
        let said: Vec<Order> = ordered(&orders.next())
            .into_iter()
            .map(|one| one.1)
            .collect();
        assert_eq!(said, [say("next", &[])]);
    }

    #[test]
    fn a_file_of_that_computer_s_own_is_named_and_one_from_here_goes_there_first() {
        let folder = tempfile::tempdir().unwrap();
        let mine = folder.path().join("mine.md");
        std::fs::write(&mine, "mine").unwrap();
        let own = |file: &Path| {
            let theirs = file.strip_prefix("/kept").ok()?;
            Some(format!("/there/{}", theirs.display()))
        };
        let mut orders = Orders::default();
        let files = [PathBuf::from("/kept/a b.md"), mine];
        orders.name("s1", &files, own);
        let asks = orders.next();
        let Some(Ask::Upload { token, .. }) = asks.first() else {
            panic!("the file from here goes first");
        };
        orders.answered(token, true, Some("/tmp/mine.md".to_owned()));
        let asks = orders.next();
        let Some(Ask::Type { text, .. }) = asks.first() else {
            panic!("then both are named");
        };
        assert_eq!(text, "/there/a\\ b.md /tmp/mine.md ");
        // Typed again on the next link, they would be there twice.
        orders.link_went();
        assert!(orders.next().is_empty());
    }
}
