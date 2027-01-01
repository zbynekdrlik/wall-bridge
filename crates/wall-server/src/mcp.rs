//! The tools for an AI that prepares the scenes of a day, over the Model Context Protocol at `/mcp`. They
//! are thin: the work is where the page has it too. None of them changes what is on the wall; scenes
//! are started by people.

use crate::store::{Book, Store};
use crate::views::{View, Views};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ServerHandler, schemars, tool, tool_handler, tool_router};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use wall_api::{Code, Command, Wall};
use wall_core::{Day, Source, Style};
use wstack_state::{Failed, Link, Outcome};

/// Pictures of films in one answer.
const MOST: usize = 12;
const INSTRUCTIONS: &str = "wall-bridge draws the scenes of an LED wall, 2580 x 360 points, for the \
    services of a church: films, texts and the live words of other programs. People start the scenes; \
    these tools prepare them and change nothing that is on the wall. Start with `scenes`: it says what \
    can be chosen for a day in each scene, and what is chosen. `films` names the films and stills, \
    `show_films` shows them. Look at every scene with `draw_scene` before you save anything, with the \
    values and styles you want to have, and show the pictures to who asked for them. Then save with \
    `choose`, one value after the other. A style of letters is for all scenes and all days: change one \
    with `change_style` only when somebody asks for that.";

#[derive(Clone)]
pub struct Tools {
    link: Link<Wall>,
    store: Arc<Store>,
    views: Views,
}

/// Pages of somebody else are refused before, where the whole interface is.
pub fn service(
    link: Link<Wall>,
    store: Arc<Store>,
    views: Views,
) -> StreamableHttpService<Tools, NeverSessionManager> {
    let tools = Tools { link, store, views };
    // Every request stands for itself, so nothing is left behind by a client that goes away.
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .disable_allowed_hosts();
    StreamableHttpService::new(move || Ok(tools.clone()), Arc::default(), config)
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct OfDay {
    /// As `2027-01-31`.
    day: String,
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
    /// Whole styles that are not saved, by their names, instead of the saved ones.
    #[serde(default)]
    styles: Map<String, Value>,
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
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ChangeStyle {
    /// The name of the style.
    style: String,
    /// The whole style as it is to be, in the form of `styles`.
    to: Map<String, Value>,
    /// The whole style as `styles` said it.
    was: Map<String, Value>,
}

#[tool_router]
impl Tools {
    /// The scenes in the order of a service, and in each of them what can be chosen for this day:
    /// `value` is what the wall will show, `chosen` what people chose for this day or the last one
    /// before it, and `from` that day. Without `chosen` it is what the scene has when nobody chooses.
    /// What is wrong now is in `troubles`.
    #[tool(annotations(read_only_hint = true))]
    async fn scenes(&self, Parameters(OfDay { day }): Parameters<OfDay>) -> Result<String, String> {
        let day = day_of(&day)?;
        let state = self.link.watch().await.map_err(said)?.state;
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
            json!({ "scene": one.key, "name": scene.name, "choices": choices })
        });
        let scenes: Vec<Value> = scenes.collect();
        pretty(&json!({ "day": day, "scenes": scenes, "troubles": state.troubles }))
    }

    /// The films and stills that can be chosen, by the names of their files.
    #[tool(annotations(read_only_hint = true))]
    async fn films(&self, Parameters(Find { words }): Parameters<Find>) -> String {
        let words = words.to_lowercase();
        let fits = |file: &&String| {
            let file = file.to_lowercase();
            words.split_whitespace().all(|word| file.contains(word))
        };
        let book = self.store.now();
        let files: Vec<&str> = (book.media.iter().filter(fits))
            .map(String::as_str)
            .collect();
        files.join("\n")
    }

    /// A picture of each of these films, as it fills the wall.
    #[tool(annotations(read_only_hint = true))]
    async fn show_films(
        &self,
        Parameters(Show { names }): Parameters<Show>,
    ) -> Result<CallToolResult, String> {
        if names.len() > MOST {
            return Err(format!("{} films: up to {MOST} at a time", names.len()));
        }
        let book = self.store.now();
        let mut all = Vec::new();
        for name in names {
            let view = self.views.medium(&book, name.clone()).await;
            all.push(ContentBlock::text(name));
            match view {
                Ok(view) => all.extend(shown(&view)),
                Err(why) => all.push(ContentBlock::text(said(why))),
            }
        }
        Ok(CallToolResult::success(all))
    }

    /// How a scene will be on the wall on this day, also with films, texts and styles that are not
    /// saved. What other programs give live is not in it.
    #[tool(annotations(read_only_hint = true))]
    async fn draw_scene(
        &self,
        Parameters(draw): Parameters<Draw>,
    ) -> Result<CallToolResult, String> {
        let day = day_of(&draw.day)?;
        let mut book = Book::clone(&self.store.now());
        for (name, style) in draw.styles {
            let style = style_of(style)?;
            let is = book.look.styles.get_mut(&name);
            *is.ok_or_else(|| format!("there is no style {name:?}"))? = style;
        }
        for (element, value) in draw.values {
            can_be(&book, &draw.scene, &element, &value)?;
            let prepared = book.days.0.entry(day).or_default();
            let scene = prepared.0.entry(draw.scene.clone()).or_default();
            scene.insert(element, value);
        }
        let view = self.views.scene(&book, &draw.scene, day).await;
        Ok(CallToolResult::success(shown(&view.map_err(said)?)))
    }

    /// Saves a film or a text of a scene for a day, and for the days after it that have none of their
    /// own. The wall stays as it is: people put the scene on it.
    #[tool(annotations(destructive_hint = true))]
    async fn choose(&self, Parameters(choose): Parameters<Choose>) -> Result<String, String> {
        let day = day_of(&choose.day)?;
        can_be(
            &self.store.now(),
            &choose.scene,
            &choose.element,
            &choose.value,
        )?;
        let command = Command::Choose {
            day,
            scene: choose.scene,
            element: choose.element,
            value: choose.value,
            was: choose.was,
        };
        self.run(command).await
    }

    /// What is on the wall now.
    #[tool(annotations(read_only_hint = true))]
    async fn draw_wall(&self) -> Result<CallToolResult, String> {
        let packed = self.views.wall().await.map_err(said)?;
        let view = View {
            packed,
            is_whole: true,
        };
        Ok(CallToolResult::success(shown(&view)))
    }

    /// The styles of letters that the texts of the scenes have, and the files of letters there are.
    #[tool(annotations(read_only_hint = true))]
    async fn styles(&self) -> Result<String, String> {
        let book = self.store.now();
        pretty(&json!({ "styles": book.look.styles, "fonts": book.fonts }))
    }

    /// Saves a style of letters, for all scenes and all days.
    #[tool(annotations(destructive_hint = true))]
    async fn change_style(
        &self,
        Parameters(ChangeStyle { style, to, was }): Parameters<ChangeStyle>,
    ) -> Result<String, String> {
        let [to, was] = [to, was].map(|one| style_of(Value::Object(one)).map(Box::new));
        let command = Command::Style {
            style,
            to: to?,
            was: was?,
        };
        self.run(command).await
    }

    async fn run(&self, command: Command) -> Result<String, String> {
        match self.link.command_of(Some("mcp".into()), command).await {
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

/// The page offers only what there is; here anything can come.
fn can_be(book: &Book, scene: &str, element: &str, value: &str) -> Result<(), String> {
    let of = book.scenes.get(scene);
    let of = of.ok_or_else(|| format!("there is no scene {scene:?}"))?;
    let mut elements = of.elements.iter().filter(|one| one.prepared);
    let is = elements.find(|one| one.name == element);
    let is =
        is.ok_or_else(|| format!("nothing of {scene:?} that is called {element:?} can be chosen"))?;
    if matches!(is.source, Source::File(_)) && !book.media.iter().any(|file| file == value) {
        return Err(format!("there is no film {value:?}"));
    }
    Ok(())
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
