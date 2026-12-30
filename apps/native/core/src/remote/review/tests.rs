use super::*;
use crate::remote::protocol::Answered;
use crate::sessions::history::{Pick, Typed, Way};
use serde_json::json;

fn choice(id: &str, name: &str, allows_once: bool) -> Choice {
    Choice {
        id: id.into(),
        name: name.into(),
        allows_once,
    }
}

/// Leave asked as the stand-in agent asks it: once, always, or not.
fn leave_asked(choices: Vec<Choice>) -> Ask {
    Ask {
        request: json!(900),
        title: "Delete old receipts".into(),
        step: None,
        by: None,
        wants: Wants::Leave(choices),
    }
}

fn three_choices() -> Vec<Choice> {
    vec![
        choice("yes", "Allow", true),
        choice("always", "Always allow", false),
        choice("no", "Deny", false),
    ]
}

/// What a step that deletes receipts holds: the command, written out whole.
const DELETES: &str = "```\nrm receipts/2019/*.pdf\n```";

fn names(asked: &Asked) -> Vec<&str> {
    let Shown::Choices(choices) = &asked.wants else {
        panic!("choices");
    };
    choices.iter().map(|choice| choice.name.as_str()).collect()
}

#[test]
fn only_the_same_offer_can_be_allowed_once_or_declined() {
    let ask = Ask {
        request: json!(2),
        title: "Edit plan.md".into(),
        step: None,
        by: None,
        wants: Wants::Leave(vec![
            choice("always", "Always", false),
            choice("once", "Once", true),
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
        by: Some(("a1".into(), "Fix the build".into())),
        ..leave_asked(three_choices())
    };
    let offer = || Pending::new("A", "log", 1, &ask, String::new()).unwrap();
    let shown = offer().shown;
    assert!(!shown.allow);
    assert_eq!(shown.detail, ON_THE_COMPUTER);
    assert!(offer().answer(&shown.token, true).is_none());
    assert_eq!(
        offer().answer(&shown.token, false),
        Some(Order::Answer {
            request: json!(900),
            option: None
        })
    );

    // A phone that lists every choice is shown the one that gives no leave, alone.
    let offer = || Offer::new("A", "log", 1, &ask, String::new()).unwrap();
    let asked = offer().shown;
    assert_eq!(names(&asked), ["Cancel"]);
    assert_eq!(asked.detail, ON_THE_COMPUTER);
    assert_eq!(
        offer().answer(&asked.token, &Given::Choice(0)),
        Some(Order::Answer {
            request: json!(900),
            option: None
        })
    );
    assert!(offer().answer(&asked.token, &Given::Choice(1)).is_none());
}

/// Every choice the agent gives is listed, in the order the list over the message box lists
/// them, and a press on the phone picks what a press there would.
#[test]
fn a_phone_is_shown_every_choice_as_the_list_here_shows_them_and_picks_the_same() {
    let ask = leave_asked(three_choices());
    let offer = || Offer::new("A", "log", 1, &ask, DELETES.into()).unwrap();
    let asked = offer().shown;
    let rows: Vec<String> = commands::choices(&three_choices())
        .into_iter()
        .map(|row| row.name)
        .collect();
    assert_eq!(names(&asked), rows);
    assert_eq!(names(&asked), ["Allow", "Always allow", "Deny"]);
    assert_eq!(asked.detail, DELETES);
    for (at, option) in [(0, "yes"), (1, "always"), (2, "no")] {
        assert_eq!(
            offer().answer(&asked.token, &Given::Choice(at)),
            Some(Order::Answer {
                request: json!(900),
                option: Some(option.into())
            })
        );
    }
    // No choice past the last, no answers to questions it did not ask, no other offer's.
    assert!(offer().answer(&asked.token, &Given::Choice(3)).is_none());
    assert!(offer()
        .answer(&asked.token, &Given::Answers(Vec::new()))
        .is_none());
    let later = Offer::new("A", "log", 2, &ask, DELETES.into()).unwrap();
    assert!(later.answer(&asked.token, &Given::Choice(0)).is_none());
    let other = Offer::new("A", "log", 1, &ask, "```\nrm -rf receipts\n```".into()).unwrap();
    assert!(other.answer(&asked.token, &Given::Choice(0)).is_none());

    // With no leave for this once, the list first offers a choice that gives none, so a
    // lasting leave is never the first; the phone lists it first too.
    let lasting = leave_asked(vec![
        choice("always", "Always allow", false),
        choice("no", "Deny", false),
    ]);
    let offer = || Offer::new("A", "log", 1, &lasting, DELETES.into()).unwrap();
    let asked = offer().shown;
    assert_eq!(names(&asked), ["Cancel", "Always allow", "Deny"]);
    assert_eq!(
        offer().answer(&asked.token, &Given::Choice(0)),
        Some(Order::Answer {
            request: json!(900),
            option: None
        })
    );
    assert_eq!(
        serde_json::to_value(&asked).unwrap(),
        json!({
            "token": asked.token,
            "title": "Delete old receipts",
            "detail": DELETES,
            "choices": [{ "name": "Cancel" }, { "name": "Always allow" }, { "name": "Deny" }],
        })
    );
}

/// The two questions the stand-in agent asks as Claude's adapter asks them.
fn two_questions() -> Ask {
    let pick = |name: &str, about: &str| Pick {
        value: json!(name),
        name: name.into(),
        about: about.into(),
    };
    let own = |field: &str| {
        Some(Typed {
            field: field.into(),
            takes: crate::sessions::history::Takes::Words,
        })
    };
    Ask {
        request: json!(901),
        title: "Please answer the following questions.".into(),
        step: None,
        by: None,
        wants: Wants::Answers(vec![
            Question {
                field: "question_0".into(),
                text: "Which colour?".into(),
                picks: vec![pick("Blue", "Calm"), pick("Ochre", "Warm")],
                many: false,
                typed: own("question_0_custom"),
            },
            Question {
                field: "question_1".into(),
                text: "Which rooms?".into(),
                picks: vec![pick("Hall", ""), pick("Kitchen", ""), pick("Study", "")],
                many: true,
                typed: own("question_1_custom"),
            },
        ]),
    }
}

#[test]
fn a_phone_answers_the_agent_s_questions_together_as_the_list_here_sends_them() {
    let ask = two_questions();
    // Questions are no leave: a device from before is shown none of them.
    assert!(Pending::new("A", "log", 3, &ask, String::new()).is_none());
    let offer = || Offer::new("A", "log", 3, &ask, String::new()).unwrap();
    let asked = offer().shown;
    assert_eq!(
        serde_json::to_value(&asked).unwrap(),
        json!({
            "token": asked.token,
            "title": "Please answer the following questions.",
            "questions": [
                { "text": "Which colour?", "words": "words",
                  "picks": [{ "name": "Blue", "about": "Calm" }, { "name": "Ochre", "about": "Warm" }] },
                { "text": "Which rooms?", "words": "words", "many": true,
                  "picks": [{ "name": "Hall" }, { "name": "Kitchen" }, { "name": "Study" }] },
            ],
        })
    );
    let answers = Given::Answers(vec![
        Answered {
            picks: vec![1],
            words: None,
        },
        Answered {
            picks: vec![2, 0],
            words: Some("Attic".into()),
        },
    ]);
    assert_eq!(
        offer().answer(&asked.token, &answers),
        Some(Order::Reply {
            request: json!(901),
            content: Some(json!({
                "question_0": "Ochre",
                "question_1": ["Hall", "Study"],
                "question_1_custom": "Attic",
            })),
        })
    );
    // An answer the list does not offer, a choice, or another offer's token is not taken.
    let two_colours = Given::Answers(vec![
        Answered {
            picks: vec![0, 1],
            words: None,
        },
        Answered::default(),
    ]);
    assert!(offer().answer(&asked.token, &two_colours).is_none());
    assert!(offer().answer(&asked.token, &Given::Choice(0)).is_none());
    let other = Offer::new("B", "log", 3, &ask, String::new()).unwrap();
    assert!(other.answer(&asked.token, &answers).is_none());

    // Questions an agent the conversation's agent started asks are answered too: an answer
    // gives no leave.
    let theirs = Ask {
        by: Some(("a1".into(), "Plan the rooms".into())),
        ..two_questions()
    };
    let offer = Offer::new("A", "log", 3, &theirs, String::new()).unwrap();
    let token = offer.shown.token.clone();
    assert!(offer.answer(&token, &answers).is_some());
}

#[test]
fn a_phone_is_offered_the_ways_of_signing_in_that_it_can_finish_and_no_other() {
    // It said "Answer this question on your computer" whatever the agent, so a person with only
    // their phone could not begin with Codex (2026-12-30).
    let way = |id: &str, anywhere: bool| Way {
        id: id.into(),
        name: id.to_uppercase(),
        about: "How".into(),
        anywhere,
    };
    let ask = |ways: Vec<Way>| Ask {
        request: json!({ "sign-in": {} }),
        title: "Sign in".into(),
        step: None,
        by: None,
        wants: Wants::SignIn(ways),
    };
    let codex = ask(vec![
        way("key", false),
        way("browser", false),
        way("code", true),
    ]);
    let offer = || Offer::new("A", "log", 1, &codex, String::new()).unwrap();
    let shown = offer().shown;
    let Shown::Questions(questions) = &shown.wants else {
        panic!("{:?}", shown.wants);
    };
    let [question] = questions.as_slice() else {
        panic!("{questions:?}");
    };
    assert_eq!((question.text.as_str(), question.words), ("Sign in", None));
    assert_eq!(question.picks.len(), 1);
    assert_eq!(question.picks[0].name, "CODE");
    let given = |picks: &[usize]| {
        Given::Answers(vec![Answered {
            picks: picks.to_vec(),
            words: None,
        }])
    };
    // The answer is the way shown there, not the first the agent lists.
    assert_eq!(
        offer().answer(&shown.token, &given(&[0])),
        Some(Order::SignIn("code".into()))
    );
    for other in [
        given(&[1]),
        given(&[]),
        Given::Choice(0),
        Given::Answers(vec![]),
    ] {
        assert_eq!(offer().answer(&shown.token, &other), None);
    }
    assert_eq!(offer().answer("another", &given(&[0])), None);
    // With none it can finish it is shown nothing to press, and says to answer on the computer.
    let claude = ask(vec![way("browser", false)]);
    assert!(Offer::new("A", "log", 1, &claude, String::new()).is_none());
}
