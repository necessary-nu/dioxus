use dioxus_history::{History, is_safe_external_url};
use dioxus_js::bridge::JsBridge;
use dioxus_vdom::spawn;
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, RwLock};
use std::{collections::BTreeMap, sync::Arc};

/// A [`History`] that drives the browser's history through page operations.
pub(crate) struct LiveviewHistory {
    action_tx: tokio::sync::mpsc::UnboundedSender<Action>,
    timeline: Arc<Mutex<Timeline>>,
    updater_callback: Arc<RwLock<Arc<dyn Fn() + Send + Sync>>>,
}

struct Timeline {
    current_index: usize,
    routes: BTreeMap<usize, String>,
}

#[derive(Serialize, Deserialize, Debug)]
pub(crate) struct State {
    index: usize,
}

#[derive(Serialize, Deserialize, Debug)]
struct Session {
    #[serde(with = "routes")]
    routes: BTreeMap<usize, String>,
    last_visited: usize,
}

/// A `popstate` the page reported: where the browser is now, and the state it restored.
#[derive(Deserialize, Debug)]
pub(crate) struct PopState {
    route: String,
    state: Option<State>,
}

enum Action {
    GoBack,
    GoForward,
    Push(String),
    Replace(String),
    External(String),
}

/// History operations for the LiveView client. `route`, `url` and `session` stay data the whole
/// way: `route` is read from the client's URL on startup, so anyone who can get a user to open a
/// link controls it.
#[derive(Serialize)]
#[serde(tag = "op")]
enum HistoryOp<'a> {
    /// Answer `[route, history.state, stored session, history.length]` and start reporting
    /// `popstate` events.
    #[serde(rename = "historyInit")]
    Init { request: u64 },
    #[serde(rename = "historyPush")]
    Push {
        state: &'a State,
        route: &'a str,
        session: &'a Session,
    },
    #[serde(rename = "historyReplace")]
    Replace {
        state: &'a State,
        route: &'a str,
        session: &'a Session,
    },
    #[serde(rename = "historyBack")]
    Back,
    #[serde(rename = "historyForward")]
    Forward,
    #[serde(rename = "historyExternal")]
    External { url: &'a str },
}

impl Timeline {
    fn new(initial_path: String) -> Self {
        Self {
            current_index: 0,
            routes: BTreeMap::from([(0, initial_path)]),
        }
    }

    fn init(
        &mut self,
        route: String,
        state: Option<State>,
        session: Option<Session>,
        depth: usize,
    ) -> State {
        if let Some(session) = session {
            self.routes = session.routes;
            if state.is_none() {
                // top of stack
                let last_visited = session.last_visited;
                self.routes.retain(|&lhs, _| lhs <= last_visited);
            }
        };
        let state = match state {
            Some(state) => {
                self.current_index = state.index;
                state
            }
            None => {
                let index = depth - 1;
                self.current_index = index;
                State { index }
            }
        };
        self.routes.insert(state.index, route);
        state
    }

    fn update(&mut self, route: String, state: Option<State>) -> State {
        if let Some(state) = state {
            self.current_index = state.index;
            self.routes.insert(self.current_index, route);
            state
        } else {
            self.push(route)
        }
    }

    fn push(&mut self, route: String) -> State {
        // top of stack
        let index = self.current_index + 1;
        self.current_index = index;
        self.routes.insert(index, route);
        self.routes.retain(|&rhs, _| index >= rhs);
        State {
            index: self.current_index,
        }
    }

    fn replace(&mut self, route: String) -> State {
        self.routes.insert(self.current_index, route);
        State {
            index: self.current_index,
        }
    }

    fn current_route(&self) -> &str {
        &self.routes[&self.current_index]
    }

    fn session(&self) -> Session {
        Session {
            routes: self.routes.clone(),
            last_visited: self.current_index,
        }
    }

    /// Record the current entry in the browser, replacing or pushing it.
    fn sync(&self, bridge: &JsBridge, state: &State, push: bool) {
        let route = self.current_route();
        let session = &self.session();
        bridge.post(&match push {
            true => HistoryOp::Push {
                state,
                route,
                session,
            },
            false => HistoryOp::Replace {
                state,
                route,
                session,
            },
        });
    }
}

impl LiveviewHistory {
    /// Create a [`LiveviewHistory`] that starts at `/` until the page reports its URL, and follows
    /// the `popstate` events the page reports on `popstate`.
    pub(crate) fn new(
        bridge: JsBridge,
        mut popstate: tokio::sync::mpsc::UnboundedReceiver<PopState>,
    ) -> Self {
        let (action_tx, mut action_rx) = tokio::sync::mpsc::unbounded_channel::<Action>();

        let timeline = Arc::new(Mutex::new(Timeline::new("/".to_string())));
        let updater_callback: Arc<RwLock<Arc<dyn Fn() + Send + Sync>>> =
            Arc::new(RwLock::new(Arc::new(|| {})));

        // Listen to server actions
        spawn({
            let timeline = timeline.clone();
            let bridge = bridge.clone();
            async move {
                while let Some(action) = action_rx.recv().await {
                    match action {
                        Action::GoBack => bridge.post(&HistoryOp::Back),
                        Action::GoForward => bridge.post(&HistoryOp::Forward),
                        Action::Push(route) => {
                            let mut timeline = timeline.lock().expect("unpoisoned mutex");
                            let state = timeline.push(route);
                            timeline.sync(&bridge, &state, true);
                        }
                        Action::Replace(route) => {
                            let mut timeline = timeline.lock().expect("unpoisoned mutex");
                            let state = timeline.replace(route);
                            timeline.sync(&bridge, &state, false);
                        }
                        Action::External(url) => {
                            bridge.post(&HistoryOp::External { url: &url })
                        }
                    }
                }
            }
        });

        // Listen to browser actions
        spawn({
            let updater = updater_callback.clone();
            let timeline = timeline.clone();
            async move {
                let reply = bridge.request(|request| HistoryOp::Init { request });
                let Ok(initial) = reply.await else {
                    return;
                };
                let (route, state, session, depth) = match serde_json::from_value::<(
                    String,
                    Option<State>,
                    Option<Session>,
                    usize,
                )>(initial)
                {
                    Ok(initial) => initial,
                    Err(err) => {
                        tracing::error!("The page reported an invalid history state: {err}");
                        return;
                    }
                };
                {
                    let mut timeline = timeline.lock().expect("unpoisoned mutex");
                    let state = timeline.init(route, state, session, depth);
                    timeline.sync(&bridge, &state, false);
                }
                (updater.read().unwrap())();

                while let Some(PopState { route, state }) = popstate.recv().await {
                    {
                        let mut timeline = timeline.lock().expect("unpoisoned mutex");
                        let state = timeline.update(route, state);
                        timeline.sync(&bridge, &state, false);
                    }
                    (updater.read().unwrap())();
                }
            }
        });

        Self {
            action_tx,
            timeline,
            updater_callback,
        }
    }
}

impl History for LiveviewHistory {
    fn go_back(&self) {
        let _ = self.action_tx.send(Action::GoBack);
    }

    fn go_forward(&self) {
        let _ = self.action_tx.send(Action::GoForward);
    }

    fn push(&self, route: String) {
        let _ = self.action_tx.send(Action::Push(route));
    }

    fn replace(&self, route: String) {
        let _ = self.action_tx.send(Action::Replace(route));
    }

    fn external(&self, url: String) -> bool {
        if !is_safe_external_url(&url) {
            return false;
        }
        let _ = self.action_tx.send(Action::External(url));
        true
    }

    fn current_route(&self) -> String {
        let timeline = self.timeline.lock().expect("unpoisoned mutex");
        timeline.current_route().to_string()
    }

    fn can_go_back(&self) -> bool {
        let timeline = self.timeline.lock().expect("unpoisoned mutex");
        // Check if the one before is contiguous (i.e., not an external page)
        let visited_indices: Vec<usize> = timeline.routes.keys().cloned().collect();
        visited_indices
            .iter()
            .position(|&rhs| timeline.current_index == rhs)
            .is_some_and(|index| {
                index > 0 && visited_indices[index - 1] == timeline.current_index - 1
            })
    }

    fn can_go_forward(&self) -> bool {
        let timeline = self.timeline.lock().expect("unpoisoned mutex");
        // Check if the one after is contiguous (i.e., not an external page)
        let visited_indices: Vec<usize> = timeline.routes.keys().cloned().collect();
        visited_indices
            .iter()
            .rposition(|&rhs| timeline.current_index == rhs)
            .is_some_and(|index| {
                index < visited_indices.len() - 1
                    && visited_indices[index + 1] == timeline.current_index + 1
            })
    }

    fn updater(&self, callback: Arc<dyn Fn() + Send + Sync>) {
        let mut updater_callback = self.updater_callback.write().unwrap();
        *updater_callback = callback;
    }

    fn include_prevent_default(&self) -> bool {
        true
    }
}

mod routes {
    use serde::de::{MapAccess, Visitor};
    use serde::{Deserializer, Serializer, ser::SerializeMap};
    use std::collections::BTreeMap;

    pub fn serialize<S>(routes: &BTreeMap<usize, String>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(routes.len()))?;
        for (index, route) in routes.iter() {
            map.serialize_entry(&index.to_string(), &route.to_string())?;
        }
        map.end()
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<BTreeMap<usize, String>, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct BTreeMapVisitor {}

        impl<'de> Visitor<'de> for BTreeMapVisitor {
            type Value = BTreeMap<usize, String>;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a map with indices and routable values")
            }

            fn visit_map<M>(self, mut map: M) -> Result<Self::Value, M::Error>
            where
                M: MapAccess<'de>,
            {
                let mut routes = BTreeMap::new();
                while let Some((index, route)) = map.next_entry::<String, String>()? {
                    let index = index.parse::<usize>().map_err(serde::de::Error::custom)?;
                    routes.insert(index, route);
                }
                Ok(routes)
            }
        }

        deserializer.deserialize_map(BTreeMapVisitor {})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOSTILE_ROUTE: &str = r#"/#');window.x="1";//\</script>"#;

    #[test]
    fn history_ops_carry_routes_as_data() {
        let timeline = Timeline::new(HOSTILE_ROUTE.to_string());
        let op = serde_json::to_value(HistoryOp::Push {
            state: &State { index: 0 },
            route: HOSTILE_ROUTE,
            session: &timeline.session(),
        })
        .unwrap();

        assert_eq!(
            op,
            serde_json::json!({
                "op": "historyPush",
                "state": { "index": 0 },
                "route": HOSTILE_ROUTE,
                "session": { "routes": { "0": HOSTILE_ROUTE }, "last_visited": 0 },
            })
        );
    }

    #[test]
    fn stored_sessions_round_trip() {
        let timeline = Timeline::new(HOSTILE_ROUTE.to_string());
        let stored = serde_json::to_string(&timeline.session()).unwrap();
        let session: Session = serde_json::from_str(&stored).unwrap();
        assert_eq!(
            session.routes,
            BTreeMap::from([(0, HOSTILE_ROUTE.to_string())])
        );
        assert_eq!(session.last_visited, 0);
    }
}
