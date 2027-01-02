//! The pictures that come from outside: of other programs on this computer, over Spout on Windows, and of
//! the sources in the network ([`crate::ndi`]).

#[cfg(windows)]
use crate::spout::follow;
use std::collections::BTreeMap;
use tracing::{info, warn};
use wall_draw::{Live, Newest};

/// A picture that nobody shows is looked at so often, in seconds: so it is there when a scene needs it.
const IDLE: f64 = 1.0;

/// When a program stops, its last picture stays for so many seconds: most often it only starts again.
/// Then it goes, in so many.
const STAYS: f64 = 5.0;
const GOES: f64 = 2.0;

/// What nobody shows any more is received for so many seconds after that: the next scene may have it too.
const KEPT: f64 = 10.0;

/// What a look at a sender found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    pub is_there: bool,
    /// Without a new picture there can still be one, and it cannot be had now.
    pub is_new: bool,
}

/// Follows one sender through its ends and returns.
pub trait Sender {
    fn look(&mut self) -> Result<Seen, String>;
    /// The last one that is whole, also when the sender is gone.
    fn newest(&mut self) -> Option<wgpu::Texture>;
    fn used(&mut self, work: wgpu::SubmissionIndex);
}

pub struct Pictures<S>(Vec<One<S>>);

struct One<S> {
    /// In the scenes.
    name: String,
    /// The name of its sender.
    of: String,
    sender: S,
    looked: Option<f64>,
    /// The sender went while nobody showed it, so its last picture is of another time.
    is_old: bool,
    /// Since when there is no sender, and how much of its last picture is gone by now.
    gone: Option<f64>,
    faded: f32,
    trouble: Option<String>,
    /// When somebody showed it last.
    shown: f64,
    /// So many looks one after the other were because it is shown. What the first one finds can be of the
    /// last look long ago.
    looks: u32,
}

impl<S: Sender> Pictures<S> {
    /// Each is the name in the scenes, the name of the sender, and who follows it.
    pub fn new(all: impl IntoIterator<Item = (String, String, S)>) -> Pictures<S> {
        let all = all.into_iter();
        Pictures(
            all.map(|(name, of, sender)| One::new(name, of, sender))
                .collect(),
        )
    }

    fn one(&mut self, name: &str) -> Option<&mut One<S>> {
        self.0.iter_mut().find(|one| one.name == name)
    }
}

impl<S: Sender> One<S> {
    fn new(name: String, of: String, sender: S) -> One<S> {
        One {
            name,
            of,
            sender,
            looked: None,
            is_old: false,
            gone: None,
            faded: 0.0,
            trouble: None,
            shown: f64::NEG_INFINITY,
            looks: 0,
        }
    }

    fn newest(&mut self) -> Newest {
        Newest {
            picture: self.sender.newest().filter(|_| !self.is_old),
            faded: self.faded,
            trouble: self.trouble.clone(),
        }
    }

    fn look(&mut self, is_shown: bool, now: f64) {
        let is_soon = |looked: f64| now - looked < IDLE;
        if !is_shown && self.looked.is_some_and(is_soon) {
            return;
        }
        self.looked = Some(now);
        let found = self.sender.look();
        match found {
            Ok(Seen { is_new: true, .. }) => self.gone = None,
            Ok(Seen {
                is_there: false, ..
            }) => drop(self.gone.get_or_insert(now)),
            _ => {}
        }
        let goes = |gone: f64| (now - gone - STAYS) / GOES;
        self.faded = self.gone.map_or(0.0, goes).clamp(0.0, 1.0) as f32;
        let trouble = match found {
            Ok(Seen { is_new: true, .. }) => {
                self.is_old = false;
                None
            }
            // After a failure it may only wait for the next attempt.
            Ok(Seen { is_there: true, .. }) => return,
            Ok(_) => {
                self.is_old |= !is_shown;
                Some(format!("„{}“ neposiela obraz", self.of))
            }
            Err(why) => Some(why),
        };
        if trouble != self.trouble {
            match &trouble {
                Some(what) => warn!(picture = self.name, what, "no picture"),
                None => info!(picture = self.name, sender = self.of, "the picture comes"),
            }
            self.trouble = trouble;
        }
    }
}

impl<S: Sender> Live for Pictures<S> {
    fn look(&mut self, names: &[&str], now: f64) {
        for one in &mut self.0 {
            one.look(names.contains(&&*one.name), now);
        }
    }

    fn newest(&mut self, name: &str) -> Newest {
        match self.one(name) {
            Some(one) => one.newest(),
            None => Newest {
                trouble: Some(format!("zdroj „{name}“ v súbore sources.toml nie je")),
                ..Newest::default()
            },
        }
    }

    /// All of them are followed all the time, so what there is can be seen at once.
    fn is_ready(&mut self, _: &str) -> bool {
        true
    }

    fn used(&mut self, work: &wgpu::SubmissionIndex) {
        for one in &mut self.0 {
            one.sender.used(work.clone());
        }
    }
}

/// Follows each source from when a scene needs it until a while after that: what comes over the network
/// costs it something as long as it is followed. `F` begins to follow one by its name.
pub struct OnCall<S, F> {
    all: Pictures<S>,
    /// Scenes that are coming need these.
    wanted: Vec<String>,
    /// What everything came from goes last.
    follow: F,
}

impl<S: Sender, F: FnMut(&str) -> S> OnCall<S, F> {
    pub fn new(follow: F) -> OnCall<S, F> {
        OnCall {
            all: Pictures(Vec::new()),
            wanted: Vec::new(),
            follow,
        }
    }
}

impl<S: Sender, F: FnMut(&str) -> S> Live for OnCall<S, F> {
    fn look(&mut self, names: &[&str], now: f64) {
        let wanted = std::mem::take(&mut self.wanted);
        let wanted = wanted.iter().map(String::as_str);
        let names: Vec<&str> = names.iter().copied().chain(wanted).collect();
        for name in &names {
            if self.all.one(name).is_none() {
                let sender = (self.follow)(name);
                let one = One::new((*name).into(), (*name).into(), sender);
                self.all.0.push(one);
            }
        }
        for one in &mut self.all.0 {
            if names.contains(&&*one.name) {
                (one.shown, one.looks) = (now, one.looks.saturating_add(1));
            } else {
                one.looks = 0;
            }
        }
        self.all.0.retain(|one| now - one.shown < KEPT);
        self.all.look(&names, now);
    }

    fn newest(&mut self, name: &str) -> Newest {
        // Before the first look nothing is known.
        self.all.one(name).map(One::newest).unwrap_or_default()
    }

    fn is_ready(&mut self, name: &str) -> bool {
        self.wanted.push(name.into());
        let one = self.all.one(name);
        one.is_some_and(|one| one.looks > 1 && one.newest().picture.is_some())
    }

    fn used(&mut self, work: &wgpu::SubmissionIndex) {
        self.all.used(work);
    }
}

/// Follows the senders that `sources.toml` names.
pub fn open(
    card: &gpu_card::Card,
    senders: &BTreeMap<String, String>,
) -> anyhow::Result<Box<dyn Live>> {
    let all = senders.iter().map(|(name, of)| {
        let sender = follow(card, of)?;
        Ok((name.clone(), of.clone(), sender))
    });
    let all: Vec<_> = all.collect::<anyhow::Result<_>>()?;
    Ok(Box::new(Pictures::new(all)))
}

#[cfg(not(windows))]
use without::follow;

/// Spout is only there on Windows.
#[cfg(not(windows))]
mod without {
    use super::{Seen, Sender};

    pub struct Nobody;

    pub fn follow(_: &gpu_card::Card, _: &str) -> anyhow::Result<Nobody> {
        Ok(Nobody)
    }

    impl Sender for Nobody {
        fn look(&mut self) -> Result<Seen, String> {
            Ok(Seen {
                is_there: false,
                is_new: false,
            })
        }

        fn newest(&mut self) -> Option<wgpu::Texture> {
            None
        }

        fn used(&mut self, _: wgpu::SubmissionIndex) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    const NOBODY: Seen = Seen {
        is_there: false,
        is_new: false,
    };
    const SAME: Seen = Seen {
        is_there: true,
        is_new: false,
    };
    const NEW: Seen = Seen {
        is_there: true,
        is_new: true,
    };

    /// A sender of the test: what the looks at it find, one after the other.
    #[derive(Default)]
    struct Told {
        finds: Vec<Result<Seen, String>>,
        looks: usize,
        used: usize,
        picture: Option<wgpu::Texture>,
    }

    struct Test(Rc<RefCell<Told>>);

    impl Sender for Test {
        fn look(&mut self) -> Result<Seen, String> {
            let mut told = self.0.borrow_mut();
            told.looks += 1;
            told.finds.remove(0)
        }

        fn newest(&mut self) -> Option<wgpu::Texture> {
            self.0.borrow().picture.clone()
        }

        fn used(&mut self, _: wgpu::SubmissionIndex) {
            self.0.borrow_mut().used += 1;
        }
    }

    fn pictures() -> (Pictures<Test>, Rc<RefCell<Told>>, gpu_card::Card) {
        let card = gpu_card::Card::with(wgpu::Features::empty()).expect("a card");
        let usage = wgpu::TextureUsages::TEXTURE_BINDING;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let told = Rc::new(RefCell::new(Told {
            picture: Some(card.target("a picture", format, [4, 4], usage)),
            ..Told::default()
        }));
        let one = ("klip".into(), "SP-MAX".into(), Test(told.clone()));
        (Pictures::new([one]), told, card)
    }

    #[test]
    fn what_is_shown_is_looked_at_each_time_and_the_rest_once_a_second() {
        let (mut pictures, told, card) = pictures();
        told.borrow_mut().finds = vec![Ok(SAME); 9];
        for (names, now, looks) in [
            (&[][..], 0.0, 1),
            (&["iný"], 0.9, 1),
            (&[], 1.0, 2),
            (&[], 1.9, 2),
            (&["iný", "klip"], 1.95, 3),
            (&["klip"], 1.96, 4),
            (&[], 1.97, 4),
            (&[], 2.97, 5),
        ] {
            pictures.look(names, now);
            assert_eq!(told.borrow().looks, looks, "{now}");
            assert!(pictures.is_ready("klip") && pictures.is_ready("iný"));
        }
        let nothing = card.device.create_command_encoder(&Default::default());
        pictures.used(&card.submit(nothing).unwrap());
        assert_eq!(told.borrow().used, 1);
    }

    #[test]
    fn the_last_picture_stays_for_a_while_and_then_it_goes() {
        let (mut pictures, told, _card) = pictures();
        for (now, find, faded) in [
            (0.0, NEW, 0.0),
            (1.0, NOBODY, 0.0),
            (5.9, NOBODY, 0.0),
            (7.0, NOBODY, 0.5),
            // It is there again, but has no picture yet.
            (7.5, SAME, 0.75),
            (9.0, NOBODY, 1.0),
            (60.0, NOBODY, 1.0),
            (61.0, NEW, 0.0),
            (62.0, SAME, 0.0),
            (63.0, NOBODY, 0.0),
            (69.0, NOBODY, 0.5),
        ] {
            told.borrow_mut().finds = vec![Ok(find)];
            pictures.look(&["klip"], now);
            let newest = pictures.newest("klip");
            assert!(newest.picture.is_some());
            assert_eq!(newest.faded, faded, "{now}");
        }
    }

    #[test]
    fn the_last_picture_stays_only_where_it_is_seen() {
        let (mut pictures, told, _card) = pictures();
        let gone = Some("„SP-MAX“ neposiela obraz".to_string());
        for (names, find, has_picture, trouble) in [
            (&["klip"][..], Ok(NEW), true, None),
            // It goes while it is on the wall, and comes back.
            (&["klip"], Ok(NOBODY), true, gone.clone()),
            (&["klip"], Ok(SAME), true, gone.clone()),
            (&["klip"], Ok(NEW), true, None),
            (&["klip"], Ok(SAME), true, None),
            // Later somebody starts a scene with it, and it is not there.
            (&[], Ok(NOBODY), false, gone.clone()),
            (&["klip"], Ok(NOBODY), false, gone),
            (&["klip"], Ok(NEW), true, None),
            (&["klip"], Err("x".into()), true, Some("x".into())),
        ] {
            told.borrow_mut().finds = vec![find.clone()];
            let now = told.borrow().looks as f64 * 10.0;
            pictures.look(names, now);
            let newest = pictures.newest("klip");
            let found = (newest.picture.is_some(), newest.trouble);
            assert_eq!(found, (has_picture, trouble), "{names:?} {find:?}");
        }
        let other = pictures.newest("iný");
        assert!(other.picture.is_none());
        assert!(other.trouble.unwrap().contains("iný"));
    }

    #[test]
    fn what_comes_over_the_network_is_followed_only_while_somebody_needs_it() {
        let card = gpu_card::Card::with(wgpu::Features::empty()).expect("a card");
        let usage = wgpu::TextureUsages::TEXTURE_BINDING;
        let texture = card.target("a", wgpu::TextureFormat::Rgba8Unorm, [4, 4], usage);
        let told = Rc::new(RefCell::new(Told::default()));
        let followed = Rc::new(RefCell::new(Vec::new()));
        let mut network = OnCall::new(|name: &str| {
            followed.borrow_mut().push(name.to_owned());
            Test(told.clone())
        });
        let look = |network: &mut OnCall<_, _>, names: &[&str], now, find| {
            told.borrow_mut().finds = vec![Ok(find); 3];
            network.look(names, now);
        };
        look(&mut network, &[], 0.0, NOBODY);
        assert!(followed.borrow().is_empty());
        assert!(network.newest("CAM1 (usb)").trouble.is_none());

        // A scene that is coming waits until there is a picture of this moment.
        assert!(!network.is_ready("CAM1 (usb)"));
        look(&mut network, &[], 0.1, NOBODY);
        assert_eq!(*followed.borrow(), ["CAM1 (usb)"]);
        assert!(!network.is_ready("CAM1 (usb)"));
        look(&mut network, &[], 0.2, NEW);
        assert!(!network.is_ready("CAM1 (usb)"), "there is no picture");
        told.borrow_mut().picture = Some(texture);
        assert!(network.is_ready("CAM1 (usb)"));
        // It is on the wall, and then another scene is.
        look(&mut network, &["CAM1 (usb)"], 5.0, NEW);
        assert!(network.newest("CAM1 (usb)").picture.is_some());
        look(&mut network, &[], 5.1, NEW);
        // What the first look finds then can be a second old.
        assert!(!network.is_ready("CAM1 (usb)"));
        look(&mut network, &[], 6.0, NEW);
        assert!(!network.is_ready("CAM1 (usb)"));
        look(&mut network, &[], 6.1, NEW);
        assert!(network.is_ready("CAM1 (usb)"));
        // What nobody asks for any more is let go a while later, and followed anew when it is needed.
        look(&mut network, &["CAM1 (usb)"], 7.0, NEW);
        look(&mut network, &[], 16.9, NEW);
        assert!(network.newest("CAM1 (usb)").picture.is_some());
        look(&mut network, &["CAM2 (usb)"], 17.0, NEW);
        assert!(network.newest("CAM1 (usb)").picture.is_none());
        assert_eq!(*followed.borrow(), ["CAM1 (usb)", "CAM2 (usb)"]);
        look(&mut network, &["CAM1 (usb)"], 18.0, NEW);
        assert_eq!(followed.borrow().len(), 3);
        let nothing = card.device.create_command_encoder(&Default::default());
        network.used(&card.submit(nothing).unwrap());
        assert_eq!(told.borrow().used, 2);
    }
}
