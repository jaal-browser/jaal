use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
};

const FILE: &str = "jaal-composer.json";
const LIMIT: usize = 512;
const HALF_LIFE: f64 = 14. * 86_400.;

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
struct Choice {
    action: String,
    weight: f64,
    at: i64,
}

impl Choice {
    fn weight_at(&self, now: i64) -> f64 {
        self.weight * 2_f64.powf(-(now.saturating_sub(self.at).max(0) as f64) / HALF_LIFE)
    }
}

#[derive(Default)]
struct Store {
    path: Option<PathBuf>,
    choices: HashMap<String, Vec<Choice>>,
}

type SharedStore = Rc<RefCell<Store>>;
thread_local! {
    static OPEN: RefCell<HashMap<PathBuf, Weak<RefCell<Store>>>> = RefCell::default();
}

#[derive(Clone, Default)]
pub(crate) struct Learning(SharedStore);

impl Learning {
    pub fn open(profile: Option<&Path>) -> Self {
        let Some(path) = profile.map(|profile| profile.join(FILE)) else {
            return Self::default();
        };
        OPEN.with_borrow_mut(|open| {
            open.retain(|_, store| store.strong_count() > 0);
            if let Some(store) = open.get(&path).and_then(Weak::upgrade) {
                return Self(store);
            }
            let choices = std::fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default();
            let store = Rc::new(RefCell::new(Store {
                path: Some(path.clone()),
                choices,
            }));
            open.insert(path, Rc::downgrade(&store));
            Self(store)
        })
    }

    pub fn remember(&self, prefix: &str, action: &str, now: i64) {
        let prefix = prefix.trim().to_lowercase();
        if prefix.is_empty() || prefix.len() > 128 || action.len() > 2048 {
            return;
        }
        let mut store = self.0.borrow_mut();
        let choices = store.choices.entry(prefix).or_default();
        if let Some(choice) = choices.iter_mut().find(|choice| choice.action == action) {
            choice.weight = (choice.weight_at(now) + 1.).min(4.);
            choice.at = now;
        } else {
            choices.push(Choice {
                action: action.into(),
                weight: 1.,
                at: now,
            });
        }
        while store.choices.values().map(Vec::len).sum::<usize>() > LIMIT {
            let Some((prefix, index, _)) = store
                .choices
                .iter()
                .flat_map(|(prefix, choices)| {
                    choices
                        .iter()
                        .enumerate()
                        .map(move |(i, choice)| (prefix, i, choice.weight_at(now)))
                })
                .min_by(|a, b| a.2.total_cmp(&b.2))
            else {
                break;
            };
            let prefix = prefix.clone();
            let choices = store
                .choices
                .get_mut(&prefix)
                .expect("prefix comes from the store");
            choices.swap_remove(index);
            if choices.is_empty() {
                store.choices.remove(&prefix);
            }
        }
        store.save();
    }

    pub fn scores(&self, prefix: &str, now: i64) -> Vec<(String, i32)> {
        self.0
            .borrow()
            .choices
            .get(prefix)
            .into_iter()
            .flatten()
            .filter_map(|choice| {
                let boost = (choice.weight_at(now) * 140.) as i32;
                (boost >= 10).then(|| (choice.action.clone(), boost.min(300)))
            })
            .collect()
    }

    pub fn clear(&self) {
        let mut store = self.0.borrow_mut();
        store.choices.clear();
        store.save();
    }
}

impl Store {
    fn save(&self) {
        let Some(path) = &self.path else { return };
        let Ok(bytes) = serde_json::to_vec(&self.choices) else {
            return;
        };
        let temporary = path.with_extension("tmp");
        if let Err(error) =
            std::fs::write(&temporary, bytes).and_then(|()| std::fs::rename(&temporary, path))
        {
            crate::log(&format!("ui: could not save composer preferences: {error}"));
        }
    }
}
