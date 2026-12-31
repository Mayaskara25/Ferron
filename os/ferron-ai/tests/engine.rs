use ferron_ai::{Action, Action::*, App, Desktop, Mode, Result, Target, dispatch};
use ferron_ipc::Action as Ipc;
const RUN: Mode = Mode::Execute {
    confirmed_close: None,
};

#[derive(Default)]
struct Fake {
    catalog: Option<Vec<App>>,
    windows: Vec<Target>,
    events: Vec<String>,
}
impl Desktop for Fake {
    fn windows(&mut self) -> Result<Vec<Target>> {
        Ok(self.windows.clone())
    }
    fn apps(&mut self) -> Result<Vec<App>> {
        if let Some(apps) = self.catalog.take() {
            return Ok(apps);
        }
        Ok(["a", "b"]
            .map(|s| App {
                id: format!("{s}.desktop"),
                name: "Editor".into(),
            })
            .into())
    }
    fn launch(&mut self, id: &str) -> Result<()> {
        self.events.push(id.into());
        Ok(())
    }
    fn send(&mut self, a: Ipc) -> Result<()> {
        self.events.push(serde_json::to_string(&a).unwrap());
        match a {
            Ipc::FocusWindow { id } => {
                for w in &mut self.windows {
                    w.focused = w.id == id
                }
            }
            Ipc::MoveColumnToIndex { index } => {
                let old = self
                    .windows
                    .iter()
                    .find(|w| w.focused)
                    .unwrap()
                    .column
                    .unwrap();
                for w in &mut self.windows {
                    let col = w.column.unwrap();
                    w.column = Some(if w.focused {
                        index
                    } else if old < col && col <= index {
                        col - 1
                    } else if index <= col && col < old {
                        col + 1
                    } else {
                        col
                    })
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn volume(&mut self, v: u8) -> Result<()> {
        self.events.push(format!("volume {v}"));
        Ok(())
    }
    fn brightness(&mut self, v: u8) -> Result<()> {
        self.events.push(format!("brightness {v}"));
        Ok(())
    }
}
fn desktop() -> Fake {
    Fake {
        catalog: None,
        windows: (1..=3)
            .map(|id| Target {
                id,
                app_id: None,
                title: None,
                focused: false,
                minimized: false,
                floating: false,
                workspace: Some(1),
                column: Some(id as usize),
            })
            .collect(),
        events: vec![],
    }
}
#[test]
fn preview_only_resolves() {
    let mut d = desktop();
    let resolved = dispatch(&mut d, Open { app: "a".into() }, Mode::Preview).unwrap();
    assert_eq!(
        resolved,
        Open {
            app: "a.desktop".into()
        }
    );
    for a in [
        Split { left: 1, right: 2 },
        Volume { percent: 65 },
        Brightness { percent: 90 },
        Close { id: 1 },
        Minimize { id: 1 },
    ] {
        dispatch(&mut d, a, Mode::default()).unwrap();
    }
    assert!(d.events.is_empty());
    dispatch(&mut d, resolved, RUN).unwrap();
    assert_eq!(d.events, ["a.desktop"]);
}
#[test]
fn rejects_invalid_requests_before_effects() {
    let mut d = desktop();
    for a in [
        Open {
            app: "Editor".into(),
        },
        Open {
            app: "; echo invalid".into(),
        },
        Close { id: 1 },
        Focus { id: 7 },
        Split { left: 1, right: 1 },
        Volume { percent: 101 },
        Brightness { percent: 0 },
        Brightness { percent: 101 },
    ] {
        assert!(dispatch(&mut d, a, RUN).is_err());
    }
    assert!(d.events.is_empty());
}
#[test]
fn close_confirmation_is_bound_to_target() {
    let mut d = desktop();
    let confirmed = Mode::Execute {
        confirmed_close: Some(2),
    };
    assert!(dispatch(&mut d, Close { id: 1 }, confirmed).is_err());
    dispatch(&mut d, Close { id: 2 }, confirmed).unwrap();
    assert_eq!(d.events, [r#"{"CloseWindow":{"id":2}}"#]);
}
#[test]
fn reject_payload_permissions_and_arbitrary_commands() {
    for input in [
        r#"{"action":"close","id":1,"confirmed":true}"#,
        r#"{"action":"spawn","command":"test"}"#,
        r#"{"action":"focus","id":-1}"#,
    ] {
        assert!(serde_json::from_str::<Action>(input).is_err());
    }
}
#[test]
fn split_handles_either_order() {
    for (left, right) in [(1, 3), (3, 1), (1, 2)] {
        let mut d = desktop();
        dispatch(&mut d, Split { left, right }, RUN).unwrap();
        assert_eq!(
            d.windows[left as usize - 1].column.unwrap() + 1,
            d.windows[right as usize - 1].column.unwrap()
        );
        assert!(d.windows[left as usize - 1].focused)
    }
}
#[test]
fn split_rejects_incompatible_layouts() {
    let mut d = desktop();
    for (workspace, column, minimized) in [(2, 2, false), (1, 1, false), (1, 2, true)] {
        d.windows[1].workspace = Some(workspace);
        d.windows[1].column = Some(column);
        d.windows[1].minimized = minimized;
        assert!(dispatch(&mut d, Split { left: 1, right: 2 }, RUN).is_err());
    }
    assert!(d.events.is_empty());
}
#[test]
fn validated_levels() {
    let mut d = desktop();
    dispatch(&mut d, Volume { percent: 0 }, RUN).unwrap();
    dispatch(&mut d, Brightness { percent: 100 }, RUN).unwrap();
    assert_eq!(d.events, ["volume 0", "brightness 100"]);
}

#[test]
fn training_commands_preview_without_side_effects() {
    #[derive(serde::Deserialize)]
    struct Example {
        instruction: String,
        context: Context,
        expected_action: Action,
    }
    #[derive(serde::Deserialize)]
    struct Context {
        #[serde(default)]
        windows: Vec<Target>,
        #[serde(default)]
        apps: Vec<App>,
    }
    let mut seen = std::collections::HashSet::new();
    for (data, count) in [
        (include_str!("../training/train.jsonl"), 40),
        (include_str!("../training/validation.jsonl"), 10),
    ] {
        assert_eq!(data.lines().count(), count);
        for line in data.lines() {
            let example: Example = serde_json::from_str(line).unwrap();
            assert!(seen.insert(example.instruction.to_lowercase()));
            let mut d = Fake {
                windows: example.context.windows,
                catalog: Some(example.context.apps),
                ..Default::default()
            };
            let expected = serde_json::to_value(&example.expected_action).unwrap();
            let result = dispatch(&mut d, example.expected_action, Mode::Preview).unwrap();
            assert_eq!(serde_json::to_value(result).unwrap(), expected);
            assert!(d.events.is_empty());
        }
    }
}
