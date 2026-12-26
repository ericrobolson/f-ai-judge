use f_judge::{Question, Request};
use serde_json::json;

#[test]
fn mixed_request_preserves_state_and_question_order() {
    let state = json!({"report":"Save crashes"});
    let request = Request::new(state.clone())
        .question(
            "team",
            Question::choose("Route", ["support", "dev"]).unwrap(),
        )
        .question(
            "impact",
            Question::score("Impact", ["low", "high"]).unwrap(),
        )
        .model("custom");
    let body = request.body();
    assert_eq!(body["state"], state);
    assert_eq!(body["model"], "custom");
    assert_eq!(
        body["questions"]["team"]["criteria"],
        json!({"support":null,"dev":null})
    );
    assert_eq!(
        body["questions"]["impact"]["criteria"],
        json!(["low", "high"])
    );
    assert_eq!(
        body["questions"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["team", "impact"]
    );
}

#[test]
fn reject_invalid_questions_and_bindings() {
    assert!(Question::choose("Route", ["dev", "dev"]).is_err());
    assert!(Question::score("Impact", ["one"]).is_err());
    assert!(Request::from_json(json!({"state":"test","questions":{}})).is_err());
    let request = Request::ask("Relevant?", "test");
    assert!(request.clone().part("request", "a.png").is_err());
    assert!(
        request
            .part("photo", "a.png")
            .unwrap()
            .part("photo", "b.png")
            .is_err()
    );
}
