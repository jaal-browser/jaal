use super::*;
use crate::ai::providers::ProviderList;

fn instances() -> Vec<Instance> {
    let list = ProviderList::parse(
        r#"{"version":1,"checkedAt":1,"instances":[
          {"id":"codex","name":"ChatGPT","status":"signedIn","account":"kai@ · Plus","models":[
            {"id":"gpt-6.2-sol","name":"GPT-6.2-Sol","default":true,"efforts":["low","medium","high","xhigh"],"defaultEffort":"medium"},
            {"id":"gpt-6-luna","name":"GPT-6-Luna","small":true,"efforts":["low","medium"],"defaultEffort":"low"}]},
          {"id":"claude","name":"Claude","status":"signedIn","models":[
            {"id":"opus","name":"Opus 5.5","default":true,"efforts":["low","medium","high","xhigh","max"],"defaultEffort":"medium"},
            {"id":"haiku","name":"Haiku 5.5","small":true},
            {"id":"claude-opus-4-6","name":"Opus 4.6","legacy":true,"efforts":["low","high"],"defaultEffort":"high"}]}]}"#.as_bytes(),
    )
    .expect("a provider list");
    list.instances
}

fn sol() -> ModelPick {
    ModelPick {
        choice: Choice {
            provider: "codex".into(),
            model: "gpt-6.2-sol".into(),
        },
        effort: None,
        fast: false,
    }
}

fn keys(picker: &mut Picker, pick: &mut ModelPick, instances: &[Instance], keys: &[&str]) -> bool {
    let mut closed = false;
    for key in keys {
        closed = matches!(picker.key(key, None, instances, pick), Outcome::Close);
    }
    closed
}

#[test]
fn the_closed_chip_shows_the_model_and_its_effort() {
    let instances = instances();
    let mut pick = sol();
    assert_eq!(
        pick.label(&instances),
        ("GPT-6.2-Sol".into(), Some("Medium".into()))
    );
    pick.effort = Some("xhigh".into());
    assert_eq!(pick.label(&instances).1.as_deref(), Some("Extra high"));
    pick.choice.model.clear();
    assert_eq!(
        pick.label(&instances).0,
        "GPT-6.2-Sol",
        "no model is the account's default"
    );
}

#[test]
fn the_keyboard_picks_a_lab_a_model_and_an_effort_without_closing_between() {
    let instances = instances();
    let mut pick = sol();
    let mut picker = Picker::open(&instances, &pick);
    assert_eq!(
        (picker.column, picker.lab, picker.row),
        (Column::Models, 0, 0)
    );
    // Left to the rail, down to Claude, right into its models.
    assert!(!keys(
        &mut picker,
        &mut pick,
        &instances,
        &["left", "down", "right"]
    ));
    let names: Vec<_> = picker
        .rows(&instances)
        .iter()
        .map(|(_, model)| model.name.clone())
        .collect();
    assert_eq!(
        names,
        ["Opus 5.5", "Haiku 5.5"],
        "older models wait behind a row"
    );
    assert!(picker.offers_older(&instances));
    // Enter picks Opus and moves to Thinking at its default.
    assert!(!keys(&mut picker, &mut pick, &instances, &["enter"]));
    assert_eq!(pick.choice.model, "opus");
    assert_eq!(picker.column, Column::Thinking);
    assert_eq!(picker.effort, 1);
    // Down three to Max; Enter closes with both picks.
    assert!(keys(
        &mut picker,
        &mut pick,
        &instances,
        &["down", "down", "down", "enter"]
    ));
    assert_eq!(pick.effort.as_deref(), Some("max"));
    assert_eq!(
        pick.label(&instances),
        ("Opus 5.5".into(), Some("Max".into()))
    );
}

#[test]
fn a_model_without_efforts_closes_on_pick_and_runs_at_its_own_default() {
    let instances = instances();
    let mut pick = sol();
    let mut picker = Picker::open(&instances, &pick);
    picker.click_lab(1);
    assert!(matches!(
        picker.click_model(1, &instances, &mut pick),
        Outcome::Close
    ));
    assert_eq!(pick.choice.model, "haiku");
    assert_eq!(pick.effort(&instances), None);
    // Right has no Thinking column to go to.
    assert!(!keys(&mut picker, &mut pick, &instances, &["right"]));
    assert_eq!(picker.column, Column::Models);
}

#[test]
fn typing_searches_every_lab_and_finds_older_models() {
    let instances = instances();
    let mut pick = sol();
    let mut picker = Picker::open(&instances, &pick);
    for letter in ["o", "p", "u", "s"] {
        picker.key(letter, Some(letter), &instances, &mut pick);
    }
    let found: Vec<_> = picker
        .rows(&instances)
        .iter()
        .map(|(_, model)| model.id.clone())
        .collect();
    assert_eq!(found, ["opus", "claude-opus-4-6"]);
    // Esc clears the search first, then closes.
    assert!(!keys(&mut picker, &mut pick, &instances, &["escape"]));
    assert!(picker.query.is_empty());
    assert!(keys(&mut picker, &mut pick, &instances, &["escape"]));
}

#[test]
fn show_older_models_is_the_last_row_and_enter_on_it_lists_them() {
    let instances = instances();
    let mut pick = ModelPick {
        choice: Choice {
            provider: "claude".into(),
            model: "opus".into(),
        },
        effort: Some("high".into()),
        fast: false,
    };
    let mut picker = Picker::open(&instances, &pick);
    assert_eq!(picker.effort, 2, "the picked effort is highlighted");
    keys(
        &mut picker,
        &mut pick,
        &instances,
        &["down", "down", "down", "enter"],
    );
    assert!(picker.older);
    assert_eq!(picker.rows(&instances).len(), 3);
    assert_eq!(
        pick.choice.model, "opus",
        "showing older models picks nothing"
    );
}

#[test]
fn an_effort_the_new_model_lacks_falls_back_to_its_default() {
    let instances = instances();
    let mut pick = ModelPick {
        choice: Choice {
            provider: "claude".into(),
            model: "opus".into(),
        },
        effort: Some("max".into()),
        fast: false,
    };
    let mut picker = Picker::open(&instances, &pick);
    picker.older = true;
    picker.click_model(2, &instances, &mut pick);
    assert_eq!(pick.choice.model, "claude-opus-4-6");
    assert_eq!(pick.effort(&instances).as_deref(), Some("high"));
}
