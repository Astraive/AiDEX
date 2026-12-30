//! OMP asks the person by opening a dialog: its agent with `ask`, which can hold
//! several questions, and an extension or a tool with one that has a list, a
//! yes or no, or a text field. A person sees each of them as questions, and
//! their answer goes back in the words the dialog knows. The dialog that asks
//! to run a tool is not among them (`approvals.rs`).
use super::protocol::dismissed;
use crate::state::error;
use aidex_events::{Question, QuestionOption, redact::MAX_TEXT_BYTES, redact_text};
use aidex_native_sessions::{RuntimeAnswer, RuntimeError, RuntimeReply};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Most bytes of the questions of one dialog, which the harness refuses above
/// this.
const MOST: usize = 64 * 1024;
const YES: &str = "Yes";
const NO: &str = "No";

/// A dialog that waits for its answer.
#[derive(Debug)]
pub(crate) struct Dialog {
    pub id: String,
    kind: Kind,
    pub questions: Vec<Question>,
    /// The names OMP has for the questions and their options, which are shown
    /// redacted.
    names: Vec<(Value, Vec<String>)>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Ask,
    Select,
    Confirm,
    Text,
}
impl Dialog {
    /// The dialog in `frame`, which [`super::dismissal`] says waits for an
    /// answer; `None` when nobody could answer it: AiDEX does not know its
    /// kind, it asks nothing, or it does not fit an event as a whole.
    pub fn read(frame: &Value) -> Option<Self> {
        let id = frame["id"].as_str()?;
        if id.is_empty() || id.len() > 256 || redact_text(id) != id {
            return None;
        }
        let title = frame["title"].as_str().unwrap_or_default();
        let joined = |more: &Value| {
            let parts = [title, more.as_str().unwrap_or_default()];
            let parts = parts.into_iter().filter(|part| !part.trim().is_empty());
            parts.collect::<Vec<_>>().join("\n\n")
        };
        let (kind, asked) = match frame["method"].as_str()? {
            "ask" => (Kind::Ask, asks(&frame["questions"])?),
            "select" => {
                let labels = frame["options"].as_array()?.iter().enumerate();
                let options = labels.map(|(at, label)| {
                    let about = frame["optionDetails"][at]["description"].as_str();
                    Some((label.as_str()?.to_owned(), about.map(str::to_owned)))
                });
                let options = options.collect::<Option<Vec<_>>>()?;
                if options.is_empty() {
                    return None;
                }
                (Kind::Select, vec![Asked::one(title.into(), options)])
            }
            "confirm" => {
                let options = vec![(YES.into(), None), (NO.into(), None)];
                let asked = Asked::one(joined(&frame["message"]), options);
                (Kind::Confirm, vec![asked])
            }
            "input" => (
                Kind::Text,
                vec![Asked::one(joined(&frame["placeholder"]), vec![])],
            ),
            // The text to change is part of what is asked.
            "editor" => (
                Kind::Text,
                vec![Asked::one(joined(&frame["prefill"]), vec![])],
            ),
            _ => return None,
        };
        let (names, questions): (Vec<_>, Vec<_>) = asked
            .into_iter()
            .enumerate()
            .map(|(at, asked)| asked.shown(at))
            .unzip();
        shows(&questions).then(|| Self {
            id: id.into(),
            kind,
            questions,
            names,
        })
    }
    /// Whether OMP gives up the turn when this is dismissed.
    pub fn ends_turn(&self) -> bool {
        self.kind == Kind::Ask
    }
    /// What `reply` is to OMP.
    pub fn answer(&self, reply: &RuntimeReply) -> Result<Value, RuntimeError> {
        let RuntimeReply::Answers { answers } = reply else {
            return Ok(dismissed(&json!(self.id)));
        };
        if answers.len() != self.questions.len() {
            return Err(unfit("Every question needs one answer"));
        }
        let given = self.questions.iter().zip(&self.names);
        let given = given
            .map(|(question, names)| {
                let answer = answers.iter().find(|answer| answer.id == question.id);
                let answer = answer.ok_or_else(|| unfit("Every question needs one answer"))?;
                Given::read(question, names, answer)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut frame = json!({"type":"extension_ui_response","id":self.id});
        match self.kind {
            Kind::Ask => frame["answers"] = given.iter().map(Given::to_ask).collect(),
            Kind::Select => frame["value"] = json!(given[0].choice()?),
            Kind::Confirm => frame["confirmed"] = json!(given[0].choice()? == YES),
            Kind::Text => frame["value"] = json!(given[0].text.unwrap_or_default()),
        }
        Ok(frame)
    }
}
fn unfit(message: &str) -> RuntimeError {
    error("invalid_request", message)
}

/// One question in OMP's words.
struct Asked {
    name: Value,
    text: String,
    /// The labels and what OMP says about each.
    options: Vec<(String, Option<String>)>,
    multiple: bool,
}
impl Asked {
    fn one(text: String, options: Vec<(String, Option<String>)>) -> Self {
        Self {
            name: Value::Null,
            text,
            options,
            multiple: false,
        }
    }
    /// The names OMP knows, and what the person sees. The agent chose its own
    /// names, which may repeat, so the question gets its place for one.
    fn shown(self, at: usize) -> ((Value, Vec<String>), Question) {
        let options = self.options.iter().map(|(label, about)| QuestionOption {
            label: redact_text(label).into_owned(),
            description: about.as_deref().map(|text| redact_text(text).into_owned()),
        });
        let question = Question {
            id: (at + 1).to_string(),
            text: redact_text(&self.text).into_owned(),
            options: options.collect(),
            multiple: self.multiple,
        };
        let labels = self.options.into_iter().map(|(label, _)| label);
        ((self.name, labels.collect()), question)
    }
}
/// The questions of the agent, `None` when one of them has no text.
fn asks(questions: &Value) -> Option<Vec<Asked>> {
    let asked = questions.as_array()?.iter().map(|question| {
        let recommended = question["recommended"].as_u64();
        let options = question["options"].as_array().into_iter().flatten();
        let options = options.enumerate().map(|(at, option)| {
            let about = [
                (recommended == Some(at as u64)).then_some("Recommended"),
                option["description"].as_str(),
                option["preview"].as_str(),
            ];
            let about = about.into_iter().flatten().filter(|text| !text.is_empty());
            let about = about.collect::<Vec<_>>().join("\n\n");
            let label = option["label"].as_str()?.to_owned();
            Some((label, (!about.is_empty()).then_some(about)))
        });
        Some(Asked {
            name: question["id"].clone(),
            text: question["question"].as_str()?.into(),
            options: options.collect::<Option<_>>()?,
            multiple: question["multi"] == true,
        })
    });
    asked.collect()
}
/// Whether a person can read all of `questions` and tell the options apart.
fn shows(questions: &[Question]) -> bool {
    let whole = questions.iter().all(|question| {
        let mut labels = BTreeSet::new();
        !question.text.trim().is_empty()
            && question.text.len() <= MAX_TEXT_BYTES
            && question.options.iter().all(|option| {
                let about = option.description.as_ref().map_or(0, String::len);
                !option.label.is_empty()
                    && option.label.len() <= MAX_TEXT_BYTES
                    && about <= MAX_TEXT_BYTES
                    && labels.insert(&option.label)
            })
    });
    let bytes = serde_json::to_string(questions).map_or(usize::MAX, |json| json.len());
    !questions.is_empty() && whole && bytes <= MOST
}

/// The answer to one question, in OMP's words.
struct Given<'a> {
    name: &'a Value,
    selected: Vec<&'a str>,
    text: Option<&'a str>,
    multiple: bool,
    labels: &'a [String],
}
impl<'a> Given<'a> {
    fn read(
        question: &'a Question,
        (name, labels): &'a (Value, Vec<String>),
        answer: &'a RuntimeAnswer,
    ) -> Result<Self, RuntimeError> {
        let mut selected = vec![];
        for label in &answer.selected {
            let offered = question.options.iter();
            let at = offered.enumerate().find(|(_, o)| o.label == *label);
            let label = at.map(|(at, _)| labels[at].as_str());
            match label.filter(|label| !selected.contains(label)) {
                Some(label) => selected.push(label),
                None => return Err(unfit("An answer names an option that was not offered")),
            }
        }
        let text = answer
            .text
            .as_deref()
            .filter(|text| !text.trim().is_empty());
        if selected.is_empty() && text.is_none() || selected.len() > 1 && !question.multiple {
            return Err(unfit("Every question needs one answer"));
        }
        Ok(Self {
            name,
            selected,
            text,
            multiple: question.multiple,
            labels,
        })
    }
    /// The answer to a question of `ask`. Where one answer counts, OMP takes an
    /// option or a text, so both go into the text.
    fn to_ask(&self) -> Value {
        let mut answer = json!({"id":self.name,"selectedOptions":self.selected});
        match (self.selected.first(), self.text) {
            (Some(label), Some(text)) if !self.multiple => {
                answer["selectedOptions"] = json!([]);
                answer["customInput"] = json!(format!("{label}: {text}"));
            }
            (_, Some(text)) => answer["customInput"] = json!(text),
            _ => {}
        }
        answer
    }
    /// The one option of a dialog that takes nothing else. Typing it is fine.
    fn choice(&self) -> Result<&'a str, RuntimeError> {
        let typed = || {
            let typed = self.text?.trim();
            let mut labels = self.labels.iter();
            labels.find(|label| label.trim().eq_ignore_ascii_case(typed))
        };
        match (self.selected.first(), self.text) {
            (Some(label), None) => Ok(label),
            (None, _) if typed().is_some() => Ok(typed().map_or("", String::as_str)),
            _ => Err(unfit("OMP takes only one of the choices here")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog(method: &str, more: &Value) -> Option<Dialog> {
        let mut frame = json!({"type":"extension_ui_request","id":"ui-1","method":method});
        for (name, value) in more.as_object().unwrap() {
            frame[name] = value.clone();
        }
        Dialog::read(&frame)
    }
    fn reply(answers: &[(&str, &[&str], &str)]) -> RuntimeReply {
        let answers = answers.iter().map(|(id, selected, text)| RuntimeAnswer {
            id: (*id).into(),
            selected: selected.iter().map(|label| (*label).into()).collect(),
            text: (!text.is_empty()).then(|| (*text).into()),
        });
        RuntimeReply::Answers {
            answers: answers.collect(),
        }
    }
    fn ask() -> Dialog {
        let questions = json!([
            {"id":"same","question":"Which colors?","multi":true,"options":[{"label":"Red","description":"Warm"},{"label":"Blue"}]},
            {"id":"same","question":"Which size?","recommended":1,"options":[{"label":"Small"},{"label":"Large","description":"Costs more","preview":"XL"}]},
            {"id":"why","question":"Why?","options":[]},
        ]);
        dialog("ask", &json!({"questions":questions})).unwrap()
    }
    #[test]
    fn the_agents_questions_are_shown_with_all_it_says_about_them() {
        let ask = ask();
        let ids: Vec<_> = ask.questions.iter().map(|q| q.id.as_str()).collect();
        assert_eq!(ids, ["1", "2", "3"]);
        assert!(ask.questions[0].multiple && !ask.questions[1].multiple);
        let about: Vec<_> = ask.questions[..2]
            .iter()
            .flat_map(|q| q.options.iter().map(|o| o.description.as_deref()))
            .collect();
        let large = "Recommended\n\nCosts more\n\nXL";
        assert_eq!(about, [Some("Warm"), None, None, Some(large)]);
    }
    #[test]
    fn answers_go_back_in_the_order_and_the_words_omp_knows() {
        let ask = ask();
        let frame = ask
            .answer(&reply(&[
                ("3", &[], "because"),
                ("2", &["Large"], "or bigger"),
                ("1", &["Blue", "Red"], "and more"),
            ]))
            .unwrap();
        assert_eq!(
            frame,
            json!({"type":"extension_ui_response","id":"ui-1","answers":[
                {"id":"same","selectedOptions":["Blue","Red"],"customInput":"and more"},
                {"id":"same","selectedOptions":[],"customInput":"Large: or bigger"},
                {"id":"why","selectedOptions":[],"customInput":"because"},
            ]})
        );
        let dismissed = ask.answer(&RuntimeReply::Cancelled {}).unwrap();
        assert_eq!(
            dismissed,
            json!({"type":"extension_ui_response","id":"ui-1","cancelled":true})
        );
    }
    #[test]
    fn an_answer_that_does_not_fit_is_refused() {
        let ask = ask();
        let why: (&str, &[&str], &str) = ("3", &[], "x");
        for answers in [
            vec![("1", &["Red"][..], ""), why],
            vec![("1", &["Red"], ""), ("1", &["Red"], ""), why],
            vec![("1", &["Red", "Red"], ""), ("2", &["Small"], ""), why],
            vec![("1", &["Green"], ""), ("2", &["Small"], ""), why],
            vec![("1", &["Red"], ""), ("2", &["Small", "Large"], ""), why],
            vec![("1", &["Red"], ""), ("2", &[], " "), why],
        ] {
            let e = ask.answer(&reply(&answers)).unwrap_err();
            assert_eq!(e.code, "invalid_request", "{answers:?}");
        }
    }
    #[test]
    fn other_dialogs_are_one_question() {
        let value = |dialog: &Dialog, selected: &[&str], text: &str| {
            let frame = dialog.answer(&reply(&[("1", selected, text)]));
            frame.map(|frame| (frame["value"].clone(), frame["confirmed"].clone()))
        };
        let select = json!({"title":"Pick","options":["One","Two"],"optionDetails":[{"description":"First"}]});
        let select = dialog("select", &select).unwrap();
        assert_eq!(
            select.questions[0].options[0].description.as_deref(),
            Some("First")
        );
        assert_eq!(value(&select, &["Two"], "").unwrap().0, "Two");
        assert_eq!(value(&select, &[], " one ").unwrap().0, "One");
        for (selected, text) in [(&[][..], "three"), (&["Two"], "and one")] {
            assert_eq!(
                value(&select, selected, text).unwrap_err().code,
                "invalid_request"
            );
        }
        let confirm = dialog(
            "confirm",
            &json!({"title":"Go on?","message":"It takes long"}),
        );
        let confirm = confirm.unwrap();
        assert_eq!(confirm.questions[0].text, "Go on?\n\nIt takes long");
        assert_eq!(value(&confirm, &["Yes"], "").unwrap().1, true);
        assert_eq!(value(&confirm, &["No"], "").unwrap().1, false);
        let editor = dialog("editor", &json!({"title":"Edit","prefill":"draft"})).unwrap();
        assert_eq!(editor.questions[0].text, "Edit\n\ndraft");
        assert!(editor.questions[0].options.is_empty());
        assert_eq!(value(&editor, &[], "a\nb").unwrap().0, "a\nb");
        let input = dialog("input", &json!({"title":"Name"})).unwrap();
        assert!(!input.ends_turn() && ask().ends_turn());
    }
    #[test]
    fn a_dialog_nobody_could_answer_is_none() {
        let long = "x".repeat(MAX_TEXT_BYTES + 1);
        let half = "x".repeat(MAX_TEXT_BYTES - 1);
        let one = |question: &Value| json!({"questions":[question]});
        for (method, more) in [
            ("hologram", json!({"title":"x"})),
            ("ask", json!({})),
            ("ask", json!({"questions":[]})),
            ("ask", one(&json!({"id":"a","options":[]}))),
            ("ask", one(&json!({"id":"a","question":" "}))),
            (
                "ask",
                one(&json!({"id":"a","question":"?","options":[{"label":"a"},{"label":"a"}]})),
            ),
            ("ask", one(&json!({"id":"a","question":"?","options":[{}]}))),
            (
                "ask",
                json!({"questions":vec![json!({"id":"a","question":half}); 5]}),
            ),
            ("select", json!({"title":"x","options":[]})),
            ("select", json!({"title":"x","options":[1]})),
            ("confirm", json!({"title":long})),
            ("input", json!({})),
        ] {
            assert!(dialog(method, &more).is_none(), "{method}");
        }
    }
    #[test]
    fn an_option_that_looks_like_a_secret_is_shown_redacted_and_answered_whole() {
        let secret = format!("sk-ant-api03-{}", "a1B2".repeat(12));
        let options = json!({"title":"Which key?","options":[secret, "None"]});
        let dialog = dialog("select", &options).unwrap();
        let shown = &dialog.questions[0].options[0].label;
        assert!(!shown.contains(&secret));
        let frame = dialog.answer(&reply(&[("1", &[shown], "")])).unwrap();
        assert_eq!(frame["value"], json!(secret));
    }
}
