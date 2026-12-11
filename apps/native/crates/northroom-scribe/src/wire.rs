//! What the scribe and the app say to each other (`crate`): the scribe's reports, a line
//! each, and the app's one order with the samples after it.

/// Samples a second of what the scribe is given to hear, in one channel.
pub const RATE: u32 = 16_000;

/// What the scribe reports, a line each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// The model's files are being downloaded: bytes got, of how many.
    Fetching { got: u64, of: u64 },
    /// The model is loaded.
    Ready,
    /// The words of what was given to hear; empty when nothing was said in it.
    Heard(String),
    /// What went wrong, in words for a log.
    Failed(String),
}

impl Report {
    /// The report as its line, without the line's end. Words are kept to one line.
    pub fn line(&self) -> String {
        let one_line = |words: &str| words.replace(['\n', '\r'], " ");
        match self {
            Report::Fetching { got, of } => format!("fetching {got} {of}"),
            Report::Ready => "ready".to_owned(),
            Report::Heard(words) => format!("heard {}", one_line(words)),
            Report::Failed(why) => format!("failed {}", one_line(why)),
        }
    }

    /// The report `line` is. `None` for a line that is none this side knows, which is skipped.
    pub fn read(line: &str) -> Option<Report> {
        let line = line.trim_end_matches(['\n', '\r']);
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        match word {
            "fetching" => {
                let (got, of) = rest.split_once(' ')?;
                Some(Report::Fetching {
                    got: got.parse().ok()?,
                    of: of.parse().ok()?,
                })
            }
            "ready" => Some(Report::Ready),
            "heard" => Some(Report::Heard(rest.to_owned())),
            "failed" => Some(Report::Failed(rest.to_owned())),
            _ => None,
        }
    }
}

/// The app's order to hear `samples`: its line, then the samples as bytes.
pub fn hear(samples: &[f32]) -> Vec<u8> {
    let mut order = format!("hear {}\n", samples.len()).into_bytes();
    order.reserve(samples.len() * 4);
    for sample in samples {
        order.extend_from_slice(&sample.to_le_bytes());
    }
    order
}

/// How many samples follow the order `line`. `None` for a line that is no order to hear.
pub fn hears(line: &str) -> Option<usize> {
    line.trim_end_matches(['\n', '\r'])
        .strip_prefix("hear ")?
        .parse()
        .ok()
}

/// The samples `bytes` hold, four bytes each.
pub fn samples(bytes: &[u8]) -> Vec<f32> {
    let (fours, _) = bytes.as_chunks::<4>();
    fours.iter().map(|four| f32::from_le_bytes(*four)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_reads_back_as_it_was_written() {
        let reports = [
            Report::Fetching {
                got: 212,
                of: 670_619_706,
            },
            Report::Ready,
            Report::Heard("Yes, make it remember which folders were open.".to_owned()),
            Report::Heard(String::new()),
            Report::Failed("fetch curl failed: could not resolve host".to_owned()),
        ];
        for report in reports {
            assert_eq!(Report::read(&report.line()), Some(report.clone()));
            assert_eq!(
                Report::read(&format!("{}\r\n", report.line())),
                Some(report)
            );
        }
    }

    #[test]
    fn words_stay_on_one_line_and_an_unknown_line_is_skipped() {
        assert_eq!(Report::Heard("one\ntwo".to_owned()).line(), "heard one two");
        assert_eq!(Report::read("loading 3"), None);
        assert_eq!(Report::read("fetching 3"), None);
        assert_eq!(Report::read("fetching three 4"), None);
        assert_eq!(Report::read(""), None);
    }

    #[test]
    fn an_order_carries_its_samples() {
        let said = [0.0_f32, 0.25, -1.0, 1.0e-9];
        let order = hear(&said);
        let end = order
            .iter()
            .position(|byte| *byte == b'\n')
            .expect("a line");
        let line = std::str::from_utf8(&order[..=end]).expect("text");
        assert_eq!(hears(line), Some(4));
        assert_eq!(samples(&order[end + 1..]), said);
        assert_eq!(hears("hear"), None);
        assert_eq!(hears("hear -1"), None);
        assert_eq!(hears("stop"), None);
    }
}
