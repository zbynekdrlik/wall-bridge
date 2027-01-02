//! What comes out of an output is what Arena makes of the same numbers.

use wall_core::{Layout, Step, Tone, Unfit, steps};

fn tone([brightness, contrast, red, green, blue]: [f32; 5]) -> Tone {
    Tone {
        brightness: 1.0 + brightness,
        contrast: 1.0 + contrast,
        colour: [red, green, blue],
    }
}

/// A grey in the numbers of a picture, and what comes out of these steps.
fn after(steps: &[Step], grey: u8) -> [f32; 3] {
    let mut is = [f32::from(grey) / 255.0; 3];
    for step in steps {
        is = [0, 1, 2].map(|one| (is[one] * step.times[one] + step.plus[one]).clamp(0.0, 1.0));
    }
    is.map(|is| is * 255.0)
}

fn near(found: [f32; 3], wanted: [f32; 3], what: &str) {
    let mut both = found.iter().zip(wanted);
    let is_near = both.all(|(one, other)| (one - other).abs() <= 2.2);
    assert!(is_near, "{what}: {found:?} and not {wanted:?}");
}

const GREYS: [u8; 4] = [32, 96, 160, 224];

/// The numbers, and what a slice and a screen with them make of each of `GREYS`.
type Measured = ([f32; 5], [[f32; 3]; 4], [[f32; 3]; 4]);

/// Read from Arena 7.28.1 on 2.1.2027.
const MEASURED: [Measured; 6] = [
    (
        [-0.5, 0.5, 0.5, 0.0, -0.3],
        [
            [57.0, 0.0, 0.0],
            [103.0, 8.0, 0.0],
            [152.0, 56.0, 1.0],
            [200.0, 104.0, 47.0],
        ],
        [
            [128.0, 0.0, 0.0],
            [135.0, 8.0, 0.0],
            [184.0, 56.0, 0.0],
            [230.0, 104.0, 28.0],
        ],
    ),
    (
        [0.3, -0.5, 0.3, -0.3, 0.0],
        [
            [135.0, 35.0, 85.0],
            [175.0, 76.0, 126.0],
            [217.0, 118.0, 168.0],
            [255.0, 160.0, 209.0],
        ],
        [
            [161.0, 9.0, 86.0],
            [202.0, 50.0, 126.0],
            [244.0, 92.0, 168.0],
            [255.0, 133.0, 209.0],
        ],
    ),
    (
        [-0.3, 0.5, -0.3, 0.3, 0.1],
        [
            [0.0, 50.0, 0.0],
            [0.0, 117.0, 63.0],
            [24.0, 185.0, 131.0],
            [90.0, 252.0, 198.0],
        ],
        [
            [0.0, 77.0, 26.0],
            [0.0, 113.0, 61.0],
            [28.0, 180.0, 129.0],
            [95.0, 247.0, 195.0],
        ],
    ),
    (
        [0.5, 0.5, 0.2, 0.0, -0.2],
        [
            [123.0, 7.0, 0.0],
            [255.0, 152.0, 37.0],
            [255.0, 255.0, 180.0],
            [255.0, 255.0, 255.0],
        ],
        [
            [60.0, 8.0, 0.0],
            [202.0, 152.0, 100.0],
            [255.0, 254.0, 204.0],
            [255.0, 254.0, 204.0],
        ],
    ),
    (
        [-0.5, -0.5, 0.5, -0.5, 0.25],
        [
            [103.0, 40.0, 87.0],
            [119.0, 56.0, 104.0],
            [136.0, 73.0, 120.0],
            [151.0, 88.0, 135.0],
        ],
        [
            [200.0, 0.0, 136.0],
            [215.0, 0.0, 151.0],
            [231.0, 1.0, 167.0],
            [247.0, 0.0, 183.0],
        ],
    ),
    (
        [0.0, 0.5, 0.4, -0.4, 0.0],
        [
            [137.0, 0.0, 0.0],
            [233.0, 1.0, 81.0],
            [254.0, 23.0, 177.0],
            [255.0, 119.0, 255.0],
        ],
        [
            [102.0, 0.0, 0.0],
            [182.0, 0.0, 80.0],
            [255.0, 74.0, 177.0],
            [255.0, 154.0, 255.0],
        ],
    ),
];

#[test]
fn greys_are_what_arena_makes_of_them() {
    for (numbers, slice, screen) in MEASURED {
        let (usual, tone) = (Tone::default(), tone(numbers));
        for ((grey, slice), screen) in GREYS.into_iter().zip(slice).zip(screen) {
            let what = format!("{numbers:?} of {grey}");
            near(after(&steps(tone, usual), grey), slice, &what);
            near(after(&steps(usual, tone), grey), screen, &what);
        }
    }
}

#[test]
fn what_changes_nothing_is_no_step() {
    assert!(Tone::default().is_usual());
    assert_eq!(steps(Tone::USUAL, Tone::USUAL), []);
}

/// Each one costs the card a layer, and a rounding.
#[test]
fn what_loses_nothing_between_is_one_step() {
    let darker = tone([-0.5, 0.0, 0.0, 0.0, 0.0]);
    let pale = tone([0.0, -0.5, 0.0, 0.0, 0.0]);
    let of = |times: f32, plus: f32| Step {
        times: [times; 3],
        plus: [plus; 3],
    };
    assert_eq!(steps(darker, darker), [of(0.25, 0.0)]);
    assert_eq!(steps(pale, darker), [of(0.25, 0.125)]);
    assert_eq!(steps(darker, pale), [of(0.25, 0.25)]);
    // What was made white or black before is so for good, in any of the three.
    let lighter = tone([0.5, 0.0, 0.0, 0.0, 0.0]);
    assert_eq!(steps(lighter, darker), [of(1.5, 0.0), of(0.5, 0.0)]);
    let harder = tone([-0.5, 0.5, 0.0, 0.0, 0.0]);
    assert_eq!(steps(harder, darker), [of(0.75, -0.25), of(0.5, 0.0)]);
    let bluer = tone([0.0, 0.0, 0.0, 0.0, 0.25]);
    assert_eq!(steps(bluer, darker).len(), 2);
    // An output gets its colours last.
    let cut = tone([0.0, 0.0, 0.0, 0.0, -0.25]);
    let [one] = steps(darker, cut)[..] else {
        panic!("{:?}", steps(darker, cut));
    };
    assert_eq!((one.times, one.plus), ([0.5; 3], [0.0, 0.0, -0.25]));
    assert_eq!(steps(cut, darker).len(), 2);
}

#[test]
fn a_panel_and_an_output_keep_their_colours_in_the_file_of_the_stage() {
    let mut layout = Layout::default();
    let usual = toml::to_string(&layout).unwrap();
    assert!(!usual.contains("tone"), "{usual}");
    let both = [
        tone([0.25, 0.0, 0.0, 0.0, -0.1]),
        tone([0.0, -0.3, 0.0, 0.0, 0.0]),
    ];
    [layout.panels[1].tone, layout.outputs[0].tone] = both;
    let text = toml::to_string(&layout).unwrap();
    assert_eq!(toml::from_str::<Layout>(&text).unwrap(), layout, "{text}");
    for line in [
        "brightness = 1.25\n",
        "colour = [0.0, 0.0, -0.1]\n",
        "contrast = 0.7\n",
    ] {
        assert_eq!(text.matches(line).count(), 1, "{line} {text}");
    }
    // What is as usual nobody has to read.
    for word in ["brightness", "contrast", "colour"] {
        assert_eq!(text.matches(word).count(), 1, "{word} {text}");
    }
    let wrong = toml::from_str::<Tone>("gamma = 2").unwrap_err();
    assert!(wrong.to_string().contains("gamma"), "{wrong}");

    // The window has those of both, and nobody who looks at the stage sees any of it.
    let window = |panel: usize| layout.windows()[panel].tones;
    assert_eq!(window(1), both);
    assert_eq!(window(0), [Tone::USUAL, both[1]]);
    let mut people = layout.clone();
    people.outputs[0].overview = true;
    people.panels.iter_mut().for_each(|panel| panel.to.clear());
    assert!(people.windows()[1].tones == [Tone::USUAL; 2]);
}

#[test]
fn colours_that_arena_cannot_have_are_refused() {
    let mut layout = Layout::default();
    let check = |layout: &mut Layout, numbers: [f32; 5]| {
        let tone = Tone {
            brightness: numbers[0],
            contrast: numbers[1],
            colour: [numbers[2], numbers[3], numbers[4]],
        };
        [layout.panels[0].tone, layout.outputs[0].tone] = [tone, Tone::USUAL];
        let panel = layout.check();
        [layout.panels[0].tone, layout.outputs[0].tone] = [Tone::USUAL, tone];
        [panel, layout.check()]
    };
    for right in [[0.0, 0.0, -1.0, -1.0, -1.0], [2.0, 2.0, 1.0, 1.0, 1.0]] {
        assert_eq!(check(&mut layout, right), [[], []], "{right:?}");
    }
    for wrong in [
        [2.1, 1.0, 0.0, 0.0, 0.0],
        [1.0, -0.1, 0.0, 0.0, 0.0],
        [1.0, 1.0, 1.1, 0.0, 0.0],
        [1.0, 1.0, 0.0, 0.0, -1.1],
        [f32::NAN, 1.0, 0.0, 0.0, 0.0],
    ] {
        let told = ["vľavo", "stena"].map(|name| [Unfit::Tone(name.into())]);
        assert_eq!(check(&mut layout, wrong), told, "{wrong:?}");
    }
    let told = Unfit::Tone("LED".into()).to_string();
    assert!(
        told.contains("„LED“") && told.contains("kontrast"),
        "{told}"
    );
}

/// Else the wall would be dark for a moment whenever somebody moves a slider.
#[test]
fn outputs_go_on_when_only_their_colours_are_changed() {
    let was = Layout::default();
    let changed = |how: fn(&mut Layout)| {
        let mut layout = was.clone();
        how(&mut layout);
        layout.goes_on_as(&was) && was.goes_on_as(&layout)
    };
    assert!(changed(|stage| stage.outputs[0].tone.contrast = 1.5));
    assert!(changed(|stage| stage.panels[0].tone.contrast = 1.5));
    assert!(!changed(|stage| stage.outputs[0].name = "iná".into()));
    assert!(!changed(|stage| stage.outputs[0].size[1] = 361));
    assert!(!changed(|stage| stage.outputs[0].overview = true));
    assert!(!changed(|stage| stage
        .outputs
        .push(stage.outputs[0].clone())));
}

#[test]
fn a_picture_that_became_darker_before_its_output_is_as_dark_when_the_output_does_it() {
    let screen = tone([-0.2, 0.5, 0.1, 0.0, -0.05]);
    for (times, more) in [(0.85, 0.0), (0.5, 0.25), (1.125, -0.125)] {
        let both = steps(Tone::default(), screen.after(times, more));
        for grey in GREYS {
            let before = f32::from(grey) * times + 255.0 * more;
            let wanted = after(&steps(Tone::default(), screen), before.round() as u8);
            near(
                after(&both, grey),
                wanted,
                &format!("{times} {more} {grey}"),
            );
        }
    }
    // It stays a number that an output can have.
    let usual = Tone::default();
    assert_eq!(usual.after(5.0, 0.0), tone([1.0, 0.0, 0.0, 0.0, 0.0]));
    assert_eq!(usual.after(1.0, -1.5), tone([-0.75, 1.0, 0.0, 0.0, 0.0]));
    assert_eq!(usual.after(0.5, 0.5), tone([1.0, 0.0, 0.0, 0.0, 0.0]));
}
