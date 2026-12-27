//! What a keeper is told to do, as the arguments its program is started with.

use std::ffi::OsString;
use std::path::PathBuf;

/// What a keeper is started with: where it listens and what it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub socket: PathBuf,
    /// The terminal's first size.
    pub columns: u16,
    pub lines: u16,
    /// The folder the program starts in.
    pub folder: PathBuf,
    /// The program and its arguments.
    pub program: Vec<OsString>,
}

impl Order {
    /// The order `arguments` spell: the socket, the columns, the lines, the folder, then the
    /// program and its arguments.
    pub fn read(mut arguments: impl Iterator<Item = OsString>) -> Option<Self> {
        let socket = PathBuf::from(arguments.next()?);
        let columns = arguments.next()?.to_str()?.parse().ok()?;
        let lines = arguments.next()?.to_str()?.parse().ok()?;
        let folder = PathBuf::from(arguments.next()?);
        let program: Vec<OsString> = arguments.collect();
        (!program.is_empty()).then_some(Self {
            socket,
            columns,
            lines,
            folder,
            program,
        })
    }

    /// The arguments `read` takes back.
    pub fn arguments(&self) -> Vec<OsString> {
        let mut arguments = vec![
            self.socket.clone().into_os_string(),
            self.columns.to_string().into(),
            self.lines.to_string().into(),
            self.folder.clone().into_os_string(),
        ];
        arguments.extend(self.program.iter().cloned());
        arguments
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_reads_back_from_its_arguments() {
        let order = Order {
            socket: PathBuf::from("/tmp/k/a.sock"),
            columns: 80,
            lines: 24,
            folder: PathBuf::from("/tmp"),
            program: vec!["/bin/sh".into(), "-i".into()],
        };
        assert_eq!(Order::read(order.arguments().into_iter()), Some(order));
        // Without a program there is nothing to keep.
        let short = ["/tmp/a.sock", "80", "24", "/tmp"].map(OsString::from);
        assert_eq!(Order::read(short.into_iter()), None);
    }
}
