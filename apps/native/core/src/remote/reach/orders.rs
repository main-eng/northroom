//! What the person orders a conversation's bridge on another computer to do, until that computer
//! says it was done. A link can go at any moment, with an order or its answer on the way, so an
//! order is said again on the next link, and named, so that computer does it once however often
//! it hears it (`remote::service`). Files said with a message are on this computer: they are sent
//! there first, and the message names them as they are there. So are files dropped on a terminal.
//! One of that computer's own is only named.

use crate::remote::protocol::Ask;
use crate::remote::service::BESIDE_MOST_BYTES;
use crate::terminal::input::reference_text;
use northroom_bridge::order::Order;
use std::fs::File;
use std::io::Read;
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

    /// Whether a file of its is still to arrive.
    fn sends(&self) -> bool {
        self.placed.len() < self.files.len()
    }

    /// What says it: the next of its files, or the order once they are all there.
    fn due(&mut self) -> Due {
        while let Some((file, there)) = self.files.get(self.placed.len()) {
            let Some(there) = there else {
                return Due::File(file.clone(), self.file_token());
            };
            self.placed.push(there.clone());
        }
        let session = self.session.clone();
        Due::Ask(match &self.what {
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
        })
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
        matches!(self.what, What::Named) && !self.sends()
    }

    /// What the person is to know of it, or get back, now that it will not be done. Nothing for
    /// an order of no words, such as a stop.
    fn lost(self) -> Option<Lost> {
        let sends = self.sends();
        let mut files: Vec<PathBuf> = self.files.into_iter().map(|(file, _)| file).collect();
        let words = match self.what {
            What::Order { order, .. } => match order {
                Order::Say { text, .. } => Some(text),
                other => {
                    eprintln!("computers\tan order was refused: {}", other.line().trim());
                    return None;
                }
            },
            What::Named => None,
        };
        let refused = sends.then(|| files[self.placed.len()].clone());
        if words.is_none() {
            files.clear();
        }
        Some(Lost {
            session: self.session,
            words,
            files,
            refused,
        })
    }
}

/// What will not be done there.
#[derive(Debug, PartialEq, Eq)]
pub struct Lost {
    pub session: String,
    /// The words of a message, and the files said with it, which are the person's to get back.
    /// None for files that were only to be named in a terminal.
    pub words: Option<String>,
    pub files: Vec<PathBuf>,
    /// The file it failed for, if it was one.
    pub refused: Option<PathBuf>,
}

/// What is to be sent now.
#[derive(Debug)]
pub enum Due {
    Ask(Ask),
    /// This file, under this name. Reading it may take long (`read`, `pieces`).
    File(PathBuf, String),
}

/// `file`, open to be read, when it can be sent. Looked at before it is opened: a pipe opens only
/// once something writes to it, and a device may never end.
fn opened(file: &Path) -> Option<File> {
    let details = std::fs::metadata(file).ok()?;
    let goes = details.is_file() && details.len() <= BESIDE_MOST_BYTES as u64;
    goes.then(|| File::open(file).ok())?
}

/// Whether `file` can be sent, as far as is known without reading it: quick enough for the
/// window's thread.
pub fn can_go(file: &Path) -> bool {
    opened(file).is_some()
}

/// All of `file`, unless it can't be sent. Not for the window's thread.
pub fn read(file: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    // It may have grown since it was looked at.
    let most = BESIDE_MOST_BYTES as u64 + 1;
    opened(file)?.take(most).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= BESIDE_MOST_BYTES).then_some(bytes)
}

/// What `file` is called there: its name, with nothing in it that a name can't have on some
/// computer.
fn name_there(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    name.replace(
        |letter: char| "/\\:".contains(letter) || letter.is_control(),
        "-",
    )
}

/// The messages that send `file`, which holds `bytes`, under the name `token`.
pub fn pieces<'a>(file: &Path, bytes: &'a [u8], token: &'a str) -> impl Iterator<Item = Ask> + 'a {
    let name = name_there(file);
    let count = bytes.len().div_ceil(PIECE_BYTES).max(1);
    (0..count).map(move |at| {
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
    })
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
    pub fn next(&mut self) -> Vec<Due> {
        let mut dues = Vec::new();
        let mut speaking = Vec::new();
        self.0.retain_mut(|given| {
            let waits = given.says() && speaking.contains(&given.session);
            if !waits && !given.said {
                dues.push(given.due());
                given.said = true;
            }
            if given.said && given.is_over() {
                return false;
            }
            if given.sends() {
                speaking.push(given.session.clone());
            }
            true
        });
        dues
    }

    /// The other computer answered what goes by `token`: it did it, with `placed` where a file
    /// is there now, or it did not (`ok`), and what is lost with that is returned. So is a file
    /// that could not be read here.
    pub fn answered(&mut self, token: &str, ok: bool, placed: Option<String>) -> Option<Lost> {
        let named =
            |given: &Given| given.token == token || (given.sends() && given.file_token() == token);
        let at = self.0.iter().position(named)?;
        let given = &mut self.0[at];
        let sends = given.sends();
        if let Some(placed) = placed.filter(|_| ok && sends) {
            given.placed.push(placed);
            given.said = false;
            return None;
        }
        let given = self.0.remove(at);
        match ok && !sends {
            true => None,
            false => given.lost(),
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

    /// The tokens and orders among `dues`.
    fn ordered(dues: &[Due]) -> Vec<(String, Order)> {
        let orders = dues.iter().filter_map(|due| match due {
            Due::Ask(Ask::Order { token, line, .. }) => Some((token.clone(), Order::read(line)?)),
            _ => None,
        });
        orders.collect()
    }

    /// The name the first file among `dues` goes by.
    fn file_token(dues: &[Due]) -> String {
        let mut files = dues.iter().filter_map(|due| match due {
            Due::File(_, token) => Some(token.clone()),
            Due::Ask(_) => None,
        });
        files.next().expect("a file goes")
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
        let mut orders = Orders::default();
        let here = "/here/Screen.png".to_owned();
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
        // A stop and another session's words pass the file by.
        let passed: Vec<Order> = ordered(&asks).into_iter().map(|one| one.1).collect();
        assert_eq!(passed, [Order::Stop, say("elsewhere", &[])]);

        let token = file_token(&asks);
        orders.answered(&token, true, Some("/there/Screen.png".to_owned()));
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
    fn a_message_whose_file_did_not_arrive_or_that_was_refused_comes_back_whole() {
        let mut orders = Orders::default();
        let files = ["/here/a.png".to_owned(), "/here/b.png".to_owned()];
        orders.give("s1", "c1", &say("look", &files), |_| None);
        orders.give("s1", "c1", &say("next", &[]), |_| None);
        let first = file_token(&orders.next());
        assert_eq!(
            orders.answered(&first, true, Some("/there/a.png".to_owned())),
            None
        );
        let second = file_token(&orders.next());
        let lost = |words: &str, files: &[String], refused: Option<&str>| {
            Some(Lost {
                session: "s1".to_owned(),
                words: Some(words.to_owned()),
                files: files.iter().map(PathBuf::from).collect(),
                refused: refused.map(PathBuf::from),
            })
        };
        let given_back = orders.answered(&second, false, None);
        assert_eq!(given_back, lost("look", &files, Some("/here/b.png")));

        // It holds up nothing, and one that computer refuses comes back too.
        let said = ordered(&orders.next());
        assert_eq!(said[0].1, say("next", &[]));
        let refused = orders.answered(&said[0].0, false, None);
        assert_eq!(refused, lost("next", &[], None));
        // A stop has no words to give back.
        orders.give("s1", "c1", &Order::Stop, |_| None);
        let stop = ordered(&orders.next());
        assert_eq!(orders.answered(&stop[0].0, false, None), None);
        orders.link_went();
        assert!(orders.next().is_empty());
    }

    #[test]
    fn a_file_goes_in_pieces_under_a_name_every_computer_can_have() {
        let folder = tempfile::tempdir().unwrap();
        let picture = folder.path().join(".env");
        std::fs::write(&picture, vec![7; PIECE_BYTES + 1]).unwrap();
        assert!(can_go(&picture));
        let bytes = read(&picture).unwrap();
        let sent: Vec<(usize, bool)> = pieces(&picture, &bytes, "t")
            .filter_map(|ask| match ask {
                Ask::Upload { from, last, .. } => Some((from, last)),
                _ => None,
            })
            .collect();
        assert_eq!(sent, [(0, false), (PIECE_BYTES, true)]);
        assert_eq!(name_there(&picture), ".env");
        assert_eq!(name_there(Path::new("/here/9:41\n.png")), "9-41-.png");
    }

    #[test]
    fn what_is_no_file_or_too_large_a_one_is_not_read() {
        let folder = tempfile::tempdir().unwrap();
        let film = folder.path().join("Film.mov");
        let made = File::create(&film).unwrap();
        made.set_len(BESIDE_MOST_BYTES as u64 + 1).unwrap();
        let gone = folder.path().join("gone.png");
        for file in [film.as_path(), folder.path(), &gone] {
            assert!(!can_go(file) && read(file).is_none(), "{file:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_is_not_waited_for() {
        let folder = tempfile::tempdir().unwrap();
        let pipe = folder.path().join("picture.png");
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.unwrap().success());
        let (told, heard) = std::sync::mpsc::channel();
        std::thread::spawn(move || told.send((can_go(&pipe), read(&pipe))));
        let looked = heard.recv_timeout(std::time::Duration::from_secs(10));
        assert_eq!(looked.expect("it is not opened"), (false, None));
    }

    #[test]
    fn a_file_of_that_computer_s_own_is_named_and_one_from_here_goes_there_first() {
        let mine = PathBuf::from("/here/mine.md");
        let own = |file: &Path| {
            let theirs = file.strip_prefix("/kept").ok()?;
            Some(format!("/there/{}", theirs.display()))
        };
        let mut orders = Orders::default();
        let files = [PathBuf::from("/kept/a b.md"), mine];
        orders.name("s1", &files, own);
        let asks = orders.next();
        let token = file_token(&asks);
        orders.answered(&token, true, Some("/tmp/mine.md".to_owned()));
        let asks = orders.next();
        let Some(Due::Ask(Ask::Type { text, .. })) = asks.first() else {
            panic!("then both are named");
        };
        assert_eq!(text, "/there/a\\ b.md /tmp/mine.md ");
        // Typed again on the next link, they would be there twice.
        orders.link_went();
        assert!(orders.next().is_empty());
    }
}
