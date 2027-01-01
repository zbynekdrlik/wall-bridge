//! What the programs of the rig tell each other in the same words: dcontroller's contract
//! (`docs/rig-service-contract.md` of zbynekdrlik/dcontroller), which its map is made of.

use crate::config::Config;
use crate::lines::Program;
use crate::pulse::Pulse;
use rig_service::{CONTRACT, Machine, PowerState};
use serde::Serialize;
use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::watch;
use wall_api::State;
use wstack_https::Https;

/// For people: no picture goes out any more.
const STOPPED: &str = "obraz sa zastavil";

#[derive(Clone)]
pub struct Rig {
    /// Another one after every start.
    run_id: String,
    machine: Option<Machine>,
    /// As others see it in the network.
    source: Option<String>,
    programs: Vec<(Program, String)>,
    silent: watch::Receiver<BTreeSet<Program>>,
    pub is_on: watch::Receiver<bool>,
    pulse: Pulse,
    https: watch::Receiver<Option<Https>>,
}

#[derive(Debug, Serialize)]
pub struct Status {
    app: &'static str,
    version: &'static str,
    contract: u32,
    run_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    machine: Option<Machine>,
    state: PowerState,
    switchable: bool,
    health: &'static str,
    problems: Vec<String>,
    links: Vec<Connection>,
    /// The key of the scene on the wall.
    scene: Option<String>,
    output: wall_api::Output,
    /// The wall does not depend on it, so it is no problem here.
    #[serde(skip_serializing_if = "Option::is_none")]
    https: Option<Https>,
}

/// From or to another program.
#[derive(Debug, Serialize)]
struct Connection {
    id: &'static str,
    to: String,
    kind: &'static str,
    direction: &'static str,
    state: PowerState,
    health: &'static str,
    problems: Vec<String>,
    detail: &'static str,
}

impl Rig {
    pub fn new(
        config: &Config,
        programs: Vec<(Program, String)>,
        silent: watch::Receiver<BTreeSet<Program>>,
        is_on: watch::Receiver<bool>,
        pulse: Pulse,
        https: watch::Receiver<Option<Https>>,
    ) -> Rig {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let computer = std::env::var("COMPUTERNAME").unwrap_or_default();
        let source = config.ndi.as_ref();
        Rig {
            run_id: format!("{:x}", now.unwrap_or_default().as_millis()),
            machine: config.machine.clone(),
            source: source.map(|ndi| format!("{} ({})", computer.to_uppercase(), ndi.name)),
            programs,
            silent,
            is_on,
            pulse,
            https,
        }
    }

    /// `state` is none when its owner does not answer.
    pub fn status(&self, state: Option<State>) -> Status {
        let is_there = state.is_some();
        let state = state.unwrap_or_default();
        let troubles = state.troubles.iter();
        let mut problems: Vec<String> = troubles
            .map(|trouble| format!("{}: {}", trouble.place, trouble.what))
            .collect();
        // The card and the sender are not open yet, or do not open.
        let is_late = !state.is_off && !*self.is_on.borrow();
        let is_still = *self.is_on.borrow() && self.pulse.is_still();
        if !is_there {
            problems.push("program neodpovedá".into());
        } else if is_late {
            problems.push("obraz sa ešte nekreslí".into());
        }
        if is_still {
            problems.push(STOPPED.into());
        }
        let power = if state.is_off {
            PowerState::Off
        } else {
            PowerState::On
        };
        let silent = self.silent.borrow();
        let programs = self.programs.iter().map(|(program, address)| {
            let is_silent = silent.contains(program);
            Connection {
                id: program.key(),
                to: host(address).into(),
                kind: "text",
                direction: "up",
                state: power,
                health: if is_silent { "bad" } else { "ok" },
                problems: (is_silent.then(|| format!("{} neodpovedá", program.name())))
                    .into_iter()
                    .collect(),
                detail: program.gives(),
            }
        });
        let source = self.source.iter().map(|source| Connection {
            id: "wall",
            to: source.clone(),
            kind: "ndi",
            direction: "down",
            state: power,
            health: if is_still { "bad" } else { "ok" },
            problems: is_still.then(|| STOPPED.into()).into_iter().collect(),
            detail: "obraz steny",
        });
        Status {
            app: "wall-bridge",
            version: env!("CARGO_PKG_VERSION"),
            contract: CONTRACT,
            run_id: self.run_id.clone(),
            machine: self.machine.clone(),
            state: power,
            switchable: true,
            health: match (is_there && !is_late && !is_still, problems.is_empty()) {
                (true, true) => "ok",
                (true, false) => "warn",
                (false, _) => "bad",
            },
            links: source.chain(programs).collect(),
            problems,
            scene: state.on.map(|on| on.scene),
            output: state.output,
            https: self.https.borrow().clone(),
        }
    }
}

/// Of an address such as `ws://companion-snv.lan/live/ws?surface=wall-bridge`.
fn host(address: &str) -> &str {
    let behind = address.split_once("://").map_or(address, |(_, rest)| rest);
    let end = behind.find(['/', '?']).unwrap_or(behind.len());
    &behind[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Ndi;
    use serde_json::json;
    use std::time::Duration;
    use wall_api::{On, Output, Trouble};

    type Https = watch::Sender<Option<super::Https>>;

    fn rig() -> (
        Rig,
        watch::Sender<BTreeSet<Program>>,
        watch::Sender<bool>,
        Https,
    ) {
        let config = Config {
            ndi: Some(Ndi {
                name: "wall".into(),
                library: "n.dll".into(),
                port: 6060,
                keep_off: None,
            }),
            machine: Some(Machine {
                name: "songs-snv".into(),
                addresses: vec!["10.77.9.26".into()],
            }),
            ..Config::default()
        };
        let silent = watch::Sender::new(BTreeSet::new());
        let programs = vec![(Program::Presenter, "ws://presenter.lan:81/live?x=1".into())];
        let is_on = watch::Sender::new(true);
        let (silences, on) = (silent.subscribe(), is_on.subscribe());
        let https = watch::Sender::new(None);
        let rig = Rig::new(
            &config,
            programs,
            silences,
            on,
            Pulse::new(),
            https.subscribe(),
        );
        (rig, silent, is_on, https)
    }

    #[test]
    fn the_rig_is_told_how_the_wall_is() {
        let (rig, silent, is_on, https) = rig();
        let mut state = State {
            on: Some(On {
                scene: "kazen".into(),
                day: "2027-01-03".parse().unwrap(),
                is_behind: false,
            }),
            output: Output {
                pictures: 600,
                ..Output::default()
            },
            ..State::default()
        };
        let told = |state: Option<&State>| {
            let status = rig.status(state.cloned());
            let mut told = serde_json::to_value(status).unwrap();
            let id = told.as_object_mut().unwrap().remove("run_id").unwrap();
            assert!(id.as_str().unwrap().len() > 8);
            told
        };
        let source = rig.source.clone().unwrap();
        assert!(source.ends_with(" (wall)"));
        let wanted = json!({
            "app": "wall-bridge",
            "version": env!("CARGO_PKG_VERSION"),
            "contract": 2,
            "machine": {"name": "songs-snv", "addresses": ["10.77.9.26"]},
            "state": "on",
            "switchable": true,
            "health": "ok",
            "problems": [],
            "links": [
                {"id": "wall", "to": source, "kind": "ndi", "direction": "down", "state": "on",
                 "health": "ok", "problems": [], "detail": "obraz steny"},
                {"id": "presenter", "to": "presenter.lan:81", "kind": "text", "direction": "up",
                 "state": "on", "health": "ok", "problems": [], "detail": "verše a odpočet"},
            ],
            "scene": "kazen",
            "output": {"pictures": 600, "missed": 0, "p99Ms": 0.0, "memoryMb": 0},
        });
        assert_eq!(told(Some(&state)), wanted);

        let name = "wall.example.org";
        https.send_replace(Some(super::Https {
            name: name.into(),
            until: None,
            error: Some("there is no token".into()),
        }));
        let now = told(Some(&state));
        assert_eq!(now["https"]["name"], name);
        assert_eq!(now["https"]["error"], "there is no token");
        assert_eq!(
            (&now["health"], &now["problems"]),
            (&json!("ok"), &json!([]))
        );

        silent.send_replace(BTreeSet::from([Program::Presenter]));
        state.troubles = vec![Trouble {
            place: "Presenter".into(),
            what: "neodpovedá".into(),
        }];
        let now = told(Some(&state));
        assert_eq!(now["health"], "warn");
        assert_eq!(now["problems"], json!(["Presenter: neodpovedá"]));
        assert_eq!(now["links"][1]["health"], "bad");
        assert_eq!(now["links"][1]["problems"], json!(["Presenter neodpovedá"]));

        // The sending hangs.
        silent.send_replace(BTreeSet::new());
        rig.pulse.back(Duration::from_secs(3));
        let now = told(Some(&State::default()));
        assert_eq!(now["health"], "bad");
        assert_eq!(now["problems"], json!(["obraz sa zastavil"]));
        assert_eq!(now["links"][0]["health"], "bad");
        assert_eq!(now["links"][0]["problems"], json!(["obraz sa zastavil"]));
        assert_eq!(now["links"][1]["health"], "ok");

        let off = State {
            is_off: true,
            ..State::default()
        };
        is_on.send_replace(false);
        let now = told(Some(&State::default()));
        assert_eq!(
            (&now["state"], &now["health"]),
            (&json!("on"), &json!("bad"))
        );
        assert_eq!(now["problems"], json!(["obraz sa ešte nekreslí"]));
        let now = told(Some(&off));
        assert_eq!(
            (&now["state"], &now["health"]),
            (&json!("off"), &json!("ok"))
        );
        assert_eq!(now["links"][0]["state"], "off");

        let now = told(None);
        assert_eq!(now["health"], "bad");
        assert_eq!(now["problems"], json!(["program neodpovedá"]));
    }

    #[test]
    fn a_host_is_taken_out_of_an_address() {
        for (address, wanted) in [
            ("ws://a.lan/live/ws?surface=x", "a.lan"),
            ("ws://127.0.0.1:8920/api", "127.0.0.1:8920"),
            ("ws://a.lan?x=/y", "a.lan"),
            ("a.lan", "a.lan"),
        ] {
            assert_eq!(host(address), wanted);
        }
    }
}
