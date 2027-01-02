//! Scenes as they are made here, drawn by the program before anybody saves them.

use crate::Page;
use crate::shows::at;
use gloo_net::http::Request;
use gloo_timers::future::TimeoutFuture;
use js_sys::{Array, Uint8Array};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::collections::HashMap;
use wall_api::Draft;
use web_sys::{Blob, Url};

/// After the program did not answer, in milliseconds.
const LATER: u32 = 2_000;

/// In this time the browser has read a picture, in milliseconds.
const LONG: u32 = 5_000;

/// A picture to draw.
#[derive(Clone, PartialEq)]
pub struct Wanted {
    pub scene: String,
    pub draft: Draft,
    /// Changes with everything else that is seen in it.
    pub mark: String,
}

/// The last picture of each scene. They outlive what shows them.
#[derive(Clone, Copy)]
pub struct Drawn {
    /// Addresses by the keys of the scenes.
    all: RwSignal<HashMap<String, String>>,
    is_busy: StoredValue<bool>,
    last: StoredValue<Option<Wanted>>,
    /// What is to be drawn now. It may be another one than when the picture before it was begun.
    wanted: StoredValue<Option<Memo<Option<Wanted>>>>,
}

enum Answer {
    Picture(String),
    /// Such a scene cannot be drawn.
    Refused,
    Away,
}

impl Drawn {
    pub fn new() -> Drawn {
        Drawn {
            all: RwSignal::new(HashMap::new()),
            is_busy: StoredValue::new(false),
            last: StoredValue::new(None),
            wanted: StoredValue::new(None),
        }
    }

    /// Nothing when it was never drawn here.
    pub fn address(self, scene: &str) -> Option<String> {
        self.all.with(|all| all.get(scene).cloned())
    }

    /// Draws what is `wanted`, as often as that changes. One picture goes after another, so somebody who
    /// drags something sees as many as the program can draw.
    pub fn follow(self, wanted: Memo<Option<Wanted>>) {
        let remote = expect_context::<Page>().remote;
        self.wanted.set_value(Some(wanted));
        Effect::new(move || {
            // Only one that is read knows when it changes.
            wanted.with(|_| ());
            if !remote.is_away.get() {
                self.draw();
            }
        });
    }

    fn draw(self) {
        let wanted = self.wanted.get_value();
        let Some(now) = wanted.and_then(|wanted| wanted.try_get_untracked().flatten()) else {
            return;
        };
        if self.is_busy.get_value() || self.last.with_value(|last| last.as_ref() == Some(&now)) {
            return;
        }
        self.is_busy.set_value(true);
        spawn_local(async move {
            match ask(&now.draft).await {
                Answer::Picture(address) => {
                    let mut before = None;
                    let scene = now.scene.clone();
                    self.all.update(|all| before = all.insert(scene, address));
                    before.into_iter().for_each(forget);
                    self.last.set_value(Some(now));
                }
                Answer::Refused => self.last.set_value(Some(now)),
                Answer::Away => TimeoutFuture::new(LATER).await,
            }
            self.is_busy.set_value(false);
            self.draw();
        });
    }
}

/// Gives the memory of a picture back. The browser may still be reading it.
fn forget(address: String) {
    spawn_local(async move {
        TimeoutFuture::new(LONG).await;
        let _ = Url::revoke_object_url(&address);
    });
}

async fn ask(draft: &Draft) -> Answer {
    let Ok(request) = Request::post(&at("/api/v1/draft")).json(draft) else {
        return Answer::Refused;
    };
    let Ok(answer) = request.send().await else {
        return Answer::Away;
    };
    if !answer.ok() {
        // With a new card, or after a moment, it can be drawn.
        return match answer.status() {
            500.. => Answer::Away,
            _ => Answer::Refused,
        };
    }
    let Ok(bytes) = answer.binary().await else {
        return Answer::Away;
    };
    let parts = Array::of1(&Uint8Array::from(bytes.as_slice()));
    let address = Blob::new_with_u8_array_sequence(&parts)
        .and_then(|picture| Url::create_object_url_with_blob(&picture));
    address.map_or(Answer::Refused, Answer::Picture)
}
