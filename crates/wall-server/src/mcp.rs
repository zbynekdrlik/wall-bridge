//! The tools for an AI that prepares the scenes of a day, over the Model Context Protocol at `/mcp`. They
//! are thin: the work is where the page has it too. None of them changes what is on the wall; scenes
//! are started by people.

use crate::doors::{Doors, Opened};
use crate::store::Book;
use crate::views::{View, Views};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ServerHandler, schemars, tool, tool_handler, tool_router};
// That of the types of the wall. The tools have a newer one, from `rmcp`.
use ::schemars::schema_for;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Weak};
use wall_api::{Code, Command};
use wall_core::{Change, Day, Layer, Scene, Source, Style, Swap};
use wstack_state::{Failed, Outcome};

/// Pictures of films in one answer.
const MOST: usize = 12;
const INSTRUCTIONS: &str = "wall-bridge draws the scenes of an LED wall for the \
    services of a church: films, texts and the live words of other programs. People start the scenes; \
    these tools prepare them and change nothing that is on the wall. Start with `scenes`: it says what \
    can be chosen for a day in each scene, and what is chosen. `films` names the films and stills, \
    `show_films` shows them. Look at every scene with `draw_scene` before you save anything, with the \
    values and styles you want to have, and show the pictures to who asked for them. Then save with \
    `choose`, one value after the other. Change what is in a scene every time, or make a new one, only \
    when somebody asks for that: `forms` says how scenes and styles are written, `stage` how large the \
    wall is and where its panels hang, and `scene` what a scene is made of; draw the scene you have made \
    with `draw_scene` in `to`, then save it with `change_scene`. When several scenes are to be on the \
    wall at the same time, each of them is in a layer of its own: `change_layers`. `senders` names \
    the cameras and programs that send over NDI, for an element with `ndi`. What an element has in \
    `move` changes by itself as long as it is there; `draw_scene` shows a moment of that with `at`. A \
    style of letters is for all scenes and all days: change one with `change_style` only when somebody \
    asks for that. An event can have scenes, a stage and days of its own, which are a show: `shows` says \
    which there are and which one has the wall. Every tool works on that one, and on another one with \
    `show`.";

#[derive(Clone)]
pub struct Tools {
    doors: Weak<Doors>,
    /// The key of the show that they work on when nobody names another one.
    key: String,
}

/// Pages of somebody else are refused before, where the whole interface is.
pub fn service(tools: Tools) -> StreamableHttpService<Tools, NeverSessionManager> {
    // Every request stands for itself, so nothing is left behind by a client that goes away.
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .disable_allowed_hosts();
    StreamableHttpService::new(move || Ok(tools.clone()), Arc::default(), config)
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Of {
    /// The key of the show, as `shows` says it. Left out it is the one that has the wall.
    show: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct OfDay {
    /// As `2027-01-31`.
    day: String,
    #[serde(flatten)]
    of: Of,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Find {
    /// Words that the name has, in any order. Without them it is every film.
    #[serde(default)]
    words: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Show {
    /// The names of the files, up to 12.
    names: Vec<String>,
    #[serde(flatten)]
    of: Of,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Draw {
    /// As `2027-01-31`.
    day: String,
    /// The key of the scene.
    scene: String,
    /// Films and texts that are not saved, by the name of their element, instead of the saved ones.
    #[serde(default)]
    values: BTreeMap<String, String>,
    /// The whole scene, in the form of `scene`, when it is not saved like this.
    to: Option<Map<String, Value>>,
    /// Whole styles that are not saved, by their names, instead of the saved ones.
    #[serde(default)]
    styles: Map<String, Value>,
    /// So many seconds after the scene came, for elements with `move`. Left out, nothing of it moves.
    at: Option<f32>,
    #[serde(flatten)]
    of: Of,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct OfScene {
    /// The key of the scene.
    scene: String,
    #[serde(flatten)]
    of: Of,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ChangeScene {
    /// The key of the scene. That of a new one has small letters without accents, digits and `-`.
    scene: String,
    /// The whole scene as it is to be, in the form of `scene`. Left out to take it away.
    to: Option<Map<String, Value>>,
    /// The whole scene as `scene` said it. Left out for a new one.
    was: Option<Map<String, Value>>,
    #[serde(flatten)]
    of: Of,
}

/// A layer, in which one scene is on the wall at a time.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct LayerOf {
    /// What a scene has in `layer`: small letters without accents, digits and `-`. It stays when the
    /// layer gets another name.
    key: String,
    name: String,
    /// No panel shows it. Elements of layers before it can: with `layer` they have its picture.
    #[serde(default)]
    aside: bool,
    /// What its elements do with what is under them, as to add their light, they do only with each other.
    /// Then it lies over the other layers as one picture.
    #[serde(default)]
    apart: bool,
    /// Its first scene comes by itself when somebody turns the wall on and nothing was in the layer.
    #[serde(default)]
    begins: bool,
    /// After so many seconds its next scene comes by itself, and after the last one the first.
    every: Option<u16>,
}

impl From<LayerOf> for Layer {
    fn from(of: LayerOf) -> Layer {
        Layer {
            key: of.key,
            name: of.name,
            aside: of.aside,
            apart: of.apart,
            begins: of.begins,
            every: of.every,
        }
    }
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ChangeLayers {
    /// All the layers as they are to be, from back to front.
    to: Vec<LayerOf>,
    /// All of them as `scenes` said them. Left out when it said none.
    #[serde(default)]
    was: Vec<LayerOf>,
    #[serde(flatten)]
    of: Of,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Choose {
    /// As `2027-01-31`.
    day: String,
    /// The key of the scene.
    scene: String,
    /// The name of the element.
    element: String,
    /// The name of a film, or a text. A text may have several lines.
    value: String,
    /// What `scenes` said in `chosen` for it. Left out when there was none.
    was: Option<String>,
    #[serde(flatten)]
    of: Of,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ChangeStyle {
    /// The name of the style.
    style: String,
    /// The whole style as it is to be, in the form of `styles`. Left out to take it away.
    to: Option<Map<String, Value>>,
    /// The whole style as `styles` said it. Left out for a new one.
    was: Option<Map<String, Value>>,
    #[serde(flatten)]
    of: Of,
}

#[tool_router]
impl Tools {
    pub fn new(doors: Weak<Doors>, key: &str) -> Tools {
        Tools {
            doors,
            key: key.into(),
        }
    }

    /// The shows: each has scenes, a stage and days of its own. The films, the stills and the files of
    /// letters are for all of them. Those that are `away` nobody needs now.
    #[tool(annotations(read_only_hint = true))]
    async fn shows(&self) -> Result<String, String> {
        let show = self.show(Of { show: None }).await?;
        let state = show.link.watch().await.map_err(said)?.state;
        pretty(&json!({ "wall": state.wall, "shows": state.shows }))
    }

    /// The scenes in the order of a service, and in each of them what can be chosen for this day:
    /// `value` is what the wall will show, `chosen` what people chose for this day or the last one
    /// before it, and `from` that day. Without `chosen` it is what the scene has when nobody chooses.
    /// What is wrong now is in `troubles`. With `layers`, from back to front, there is a scene of each of
    /// them on the wall at the same time; those without a `layer` lie under all others.
    #[tool(annotations(read_only_hint = true))]
    async fn scenes(
        &self,
        Parameters(OfDay { day, of }): Parameters<OfDay>,
    ) -> Result<String, String> {
        let day = day_of(&day)?;
        let show = self.show(of).await?;
        let state = show.link.watch().await.map_err(said)?.state;
        let scenes = state.scenes.iter().map(|one| {
            let scene = state.days.resolve(day, &one.key, &one.scene);
            let choices = scene.elements.iter().filter(|element| element.prepared);
            let choices = choices.filter_map(|element| {
                let (kind, value) = match &element.source {
                    Source::File(file) => ("film", file),
                    Source::Text(text) => ("text", text),
                    _ => return None,
                };
                let mut told = json!({ "element": element.name, "kind": kind, "value": value });
                if let Some(style) = &element.style {
                    told["style"] = json!(style);
                }
                if let Some(chosen) = state.days.chosen(day, &one.key, &element.name) {
                    told["chosen"] = json!(chosen.value);
                    told["from"] = json!(chosen.from);
                }
                Some(told)
            });
            let choices: Vec<Value> = choices.collect();
            let mut told = json!({ "scene": one.key, "name": scene.name, "choices": choices });
            if !scene.layer.is_empty() {
                told["layer"] = json!(scene.layer);
            }
            told
        });
        let scenes: Vec<Value> = scenes.collect();
        let mut told = json!({ "day": day, "scenes": scenes, "troubles": state.troubles });
        let layers = state.made();
        if !layers.is_empty() {
            told["layers"] = json!(layers);
        }
        pretty(&told)
    }

    /// The stage: its size, its panels with their places on it, and the outputs that feed them. A scene is
    /// laid on the stage, and only what lies on a panel is seen.
    #[tool(annotations(read_only_hint = true))]
    async fn stage(&self, Parameters(of): Parameters<Of>) -> Result<String, String> {
        pretty(&json!(*self.show(of).await?.store.now().stage))
    }

    /// How a scene and a style of letters are written, as JSON Schema.
    #[tool(annotations(read_only_hint = true))]
    async fn forms(&self) -> Result<String, String> {
        pretty(&json!({ "scene": schema_for!(Scene), "style": schema_for!(Style) }))
    }

    /// All that a scene is made of, from back to front, without what was chosen for a day.
    #[tool(annotations(read_only_hint = true))]
    async fn scene(
        &self,
        Parameters(OfScene { scene, of }): Parameters<OfScene>,
    ) -> Result<String, String> {
        let book = self.show(of).await?.store.now();
        let is = book.scenes.get(&scene);
        pretty(is.ok_or_else(|| format!("there is no scene {scene:?}"))?)
    }

    /// The films and stills that can be chosen, by the names of their files.
    #[tool(annotations(read_only_hint = true))]
    async fn films(&self, Parameters(Find { words }): Parameters<Find>) -> Result<String, String> {
        let words = words.to_lowercase();
        let fits = |file: &&String| {
            let file = file.to_lowercase();
            words.split_whitespace().all(|word| file.contains(word))
        };
        let book = self.show(Of { show: None }).await?.store.now();
        let files: Vec<&str> = (book.media.iter().filter(fits))
            .map(String::as_str)
            .collect();
        Ok(files.join("\n"))
    }

    /// The cameras and programs that send a picture over NDI in the network now, by their whole names.
    /// One that sends only later has its name from who sets it up.
    #[tool(annotations(read_only_hint = true))]
    async fn senders(&self) -> Result<String, String> {
        Ok(self.views()?.senders.names().await?.join("\n"))
    }

    /// A picture of each of these films, as it fills the wall.
    #[tool(annotations(read_only_hint = true))]
    async fn show_films(
        &self,
        Parameters(Show { names, of }): Parameters<Show>,
    ) -> Result<CallToolResult, String> {
        if names.len() > MOST {
            return Err(format!("{} films: up to {MOST} at a time", names.len()));
        }
        let book = self.show(of).await?.store.now();
        let (views, mut all) = (self.views()?, Vec::new());
        for name in names {
            let view = views.medium(&book, name.clone(), None).await;
            all.push(ContentBlock::text(name));
            match view {
                Ok(view) => all.extend(shown(&view)),
                Err(why) => all.push(ContentBlock::text(said(why))),
            }
        }
        Ok(CallToolResult::success(all))
    }

    /// How a scene will be on the wall on this day, also with films, texts and styles that are not
    /// saved, and a scene that is not saved itself. What other programs give live is not in it.
    #[tool(annotations(read_only_hint = true))]
    async fn draw_scene(
        &self,
        Parameters(draw): Parameters<Draw>,
    ) -> Result<CallToolResult, String> {
        let day = day_of(&draw.day)?;
        let mut book = Book::clone(&self.show(draw.of).await?.store.now());
        if let Some(to) = draw.to {
            book.scenes.insert(draw.scene.clone(), scene_of(to)?);
        }
        for (name, style) in draw.styles {
            let is_used = || {
                let scene = book.scenes.get(&draw.scene);
                let mut elements = scene.into_iter().flat_map(|scene| &scene.elements);
                elements.any(|one| one.style.as_ref() == Some(&name))
            };
            if !book.look.styles.contains_key(&name) && !is_used() {
                return Err(format!("there is no style {name:?}"));
            }
            book.look.styles.insert(name, style_of(style)?);
        }
        for (element, value) in draw.values {
            let can_be = book.allows(&draw.scene, &element, &value);
            can_be.map_err(|why| why.to_string())?;
            let prepared = book.days.0.entry(day).or_default();
            let scene = prepared.0.entry(draw.scene.clone()).or_default();
            scene.insert(element, value);
        }
        let views = self.views()?;
        let view = views.scene(&book, &draw.scene, day, draw.at).await;
        Ok(CallToolResult::success(shown(&view.map_err(said)?)))
    }

    /// Saves a film or a text of a scene for a day, and for the days after it that have none of their
    /// own. The wall stays as it is: people put the scene on it.
    #[tool(annotations(destructive_hint = true))]
    async fn choose(&self, Parameters(choose): Parameters<Choose>) -> Result<String, String> {
        let day = day_of(&choose.day)?;
        let command = Command::Choose {
            day,
            scene: choose.scene,
            element: choose.element,
            value: choose.value,
            was: choose.was,
        };
        self.run(choose.of, command).await
    }

    /// What is on the wall now.
    #[tool(annotations(read_only_hint = true))]
    async fn draw_wall(&self) -> Result<CallToolResult, String> {
        let packed = self.views()?.wall().await.map_err(said)?;
        let view = View {
            packed,
            is_whole: true,
        };
        Ok(CallToolResult::success(shown(&view)))
    }

    /// The styles of letters that the texts of the scenes have, and the files of letters there are.
    #[tool(annotations(read_only_hint = true))]
    async fn styles(&self, Parameters(of): Parameters<Of>) -> Result<String, String> {
        let book = self.show(of).await?.store.now();
        pretty(&json!({ "styles": book.look.styles, "fonts": book.fonts }))
    }

    /// Saves a scene as it is to be from now on, makes a new one, or takes one away. The wall stays as
    /// it is.
    #[tool(annotations(destructive_hint = true))]
    async fn change_scene(
        &self,
        Parameters(ChangeScene { scene, to, was, of }): Parameters<ChangeScene>,
    ) -> Result<String, String> {
        let [to, was] = [to, was].map(|one| one.map(scene_of).transpose());
        let swap = Swap { to: to?, was: was? };
        let change = Change {
            scenes: [(scene, swap)].into(),
            ..Change::default()
        };
        self.run(of, Command::Change(change)).await
    }

    /// Saves the layers that scenes can be in, for a show in which several scenes are on the wall at the
    /// same time. A scene goes into one with its `layer`. The wall stays as it is.
    #[tool(annotations(destructive_hint = true))]
    async fn change_layers(
        &self,
        Parameters(ChangeLayers { to, was, of }): Parameters<ChangeLayers>,
    ) -> Result<String, String> {
        let [to, was] = [to, was].map(|layers| {
            let layers: Vec<Layer> = layers.into_iter().map(Layer::from).collect();
            Some(layers).filter(|layers| !layers.is_empty())
        });
        let change = Change {
            layers: Some(Swap { to, was }),
            ..Change::default()
        };
        self.run(of, Command::Change(change)).await
    }

    /// Saves a style of letters, for all scenes and all days, makes a new one, or takes one away.
    #[tool(annotations(destructive_hint = true))]
    async fn change_style(
        &self,
        Parameters(ChangeStyle { style, to, was, of }): Parameters<ChangeStyle>,
    ) -> Result<String, String> {
        let style_of = |one: Option<_>| one.map(|one| style_of(Value::Object(one))).transpose();
        let [to, was] = [to, was].map(style_of);
        let swap = Swap { to: to?, was: was? };
        let change = Change {
            styles: [(style, swap)].into(),
            ..Change::default()
        };
        self.run(of, Command::Change(change)).await
    }

    fn doors(&self) -> Result<Arc<Doors>, String> {
        let doors = self.doors.upgrade();
        doors.ok_or_else(|| "the program ends".into())
    }

    fn views(&self) -> Result<Views, String> {
        Ok(self.doors()?.behind.views.clone())
    }

    async fn show(&self, Of { show }: Of) -> Result<Arc<Opened>, String> {
        let key = show.unwrap_or_else(|| self.key.clone());
        let show = self.doors()?.open(&key).await;
        let show = show.map_err(|why| format!("the show {key:?} cannot be read: {why}"))?;
        show.ok_or_else(|| format!("there is no show {key:?}"))
    }

    async fn run(&self, of: Of, command: Command) -> Result<String, String> {
        let show = self.show(of).await?;
        match show.link.command_of(Some("mcp".into()), command).await {
            Outcome::Done(_) => Ok("Saved.".into()),
            Outcome::Failed(why) => Err(said(why)),
        }
    }
}

#[tool_handler]
impl ServerHandler for Tools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "wall-bridge",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(INSTRUCTIONS)
    }
}

fn day_of(day: &str) -> Result<Day, String> {
    day.parse().map_err(|why| format!("{day:?}: {why}"))
}

fn style_of(style: Value) -> Result<Style, String> {
    serde_json::from_value(style).map_err(|why| format!("this is no style: {why}"))
}

fn scene_of(scene: Map<String, Value>) -> Result<Scene, String> {
    serde_json::from_value(Value::Object(scene)).map_err(|why| format!("this is no scene: {why}"))
}

fn said(why: Failed<Code>) -> String {
    why.error.message
}

fn pretty(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string_pretty(value).map_err(|why| why.to_string())
}

fn shown(view: &View) -> Vec<ContentBlock> {
    let picture = BASE64_STANDARD.encode(&view.packed);
    let mut all = vec![ContentBlock::image(picture, "image/jpeg")];
    if !view.is_whole {
        let what =
            "Something of it is missing: a film or a font that is not there or cannot be read.";
        all.push(ContentBlock::text(what));
    }
    all
}
