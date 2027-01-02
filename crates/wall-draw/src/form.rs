//! Boxes, ellipses and hexagons, drawn on the card.

use crate::FORMAT;
use gpu_card::Card;
use layers::{Form, LayerError, Picture};
use wall_core::{Colour, LARGEST, Shape};

/// So wide is each stroke of a rough edge, counted along a row of points.
const STROKE: f32 = 3.0;

/// What the program of the card wants to know, in its order.
type Numbers = [u32; 16];

struct One {
    view: wgpu::TextureView,
    picture: Picture,
    size: [u32; 2],
    numbers: wgpu::Buffer,
    bound: wgpu::BindGroup,
    of: Option<Numbers>,
}

/// One for each element that has one, in the order in which they are drawn.
pub struct Forms {
    card: Card,
    pipeline: wgpu::RenderPipeline,
    all: Vec<One>,
    used: usize,
}

impl Forms {
    pub fn new(card: &Card) -> Forms {
        let module = (card.device).create_shader_module(wgpu::include_wgsl!("form.wgsl"));
        let pipeline = (card.device).create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shapes"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &[Some(FORMAT.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Forms {
            card: card.clone(),
            pipeline,
            all: Vec::new(),
            used: 0,
        }
    }

    /// The next picture of the wall is drawn.
    pub fn begin(&mut self) {
        self.all.truncate(self.used);
        self.used = 0;
    }

    /// As it is in a place with so many points of the panels, of which the stage has `grain` times as many. A
    /// rough one is another one for each `chance`.
    pub fn next(
        &mut self,
        of: &Shape,
        points: [f32; 2],
        grain: f32,
        chance: u32,
    ) -> Result<Picture, LayerError> {
        let less = (LARGEST as f32 / points[0].max(points[1])).min(1.0);
        let size = points.map(|side| (side * less).round().max(1.0) as u32);
        let now = numbers(of, size, grain * less, chance);
        let at = self.used;
        if self.all.get(at).is_none_or(|one| one.size != size) {
            self.all.truncate(at);
            let one = self.one(size)?;
            self.all.push(one);
        }
        let one = &mut self.all[at];
        if one.of != Some(now) {
            (self.card.queue).write_buffer(&one.numbers, 0, bytemuck::cast_slice(&now));
            let mut encoder = (self.card.device).create_command_encoder(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("a shape"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &one.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Default::default(),
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &one.bound, &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            self.card.submit(encoder);
            one.of = Some(now);
        }
        self.used += 1;
        Ok(one.picture.clone())
    }

    fn one(&self, size: [u32; 2]) -> Result<One, LayerError> {
        let usage = wgpu::TextureUsages::TEXTURE_BINDING;
        let texture = self.card.target("a shape", FORMAT, size, usage);
        let numbers = self.card.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("the numbers of a shape"),
            size: size_of::<Numbers>() as u64,
            usage: wgpu::BufferUsages::UNIFORM.union(wgpu::BufferUsages::COPY_DST),
            mapped_at_creation: false,
        });
        let bound = (self.card.device).create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("a shape"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: numbers.as_entire_binding(),
            }],
        });
        Ok(One {
            view: texture.create_view(&Default::default()),
            picture: Picture::new(&texture, size, Form::Multiplied)?,
            size,
            numbers,
            bound,
            of: None,
        })
    }
}

/// `scale`: so many points of the picture are one of the stage.
fn numbers(of: &Shape, size: [u32; 2], scale: f32, chance: u32) -> Numbers {
    let four = |colour: Option<Colour>| {
        let Colour(rgb) = colour.unwrap_or(Colour([0; 3]));
        let [red, green, blue] = rgb.map(|one| f32::from(one) / 255.0);
        [red, green, blue, if colour.is_some() { 1.0 } else { 0.0 }].map(f32::to_bits)
    };
    let half = size.map(|side| side as f32 / 2.0);
    let (width, line) = match of.outline {
        Some(outline) => (outline.width * scale, Some(outline.colour)),
        None => (0.0, None),
    };
    let round = (of.round * scale).min(half[0]).min(half[1]);
    let rough = of.rough * scale;
    let form = match of.form {
        wall_core::Form::Box => 0,
        wall_core::Form::Ellipse => 1,
        wall_core::Form::Hexagon => 2,
    };
    // One that is not rough stays as it is from one picture to the next.
    let chance = if rough > 0.0 { chance } else { 0 };
    let stroke = (STROKE * scale).max(1.0);
    let [[a, b, c, d], [e, f, g, h]] = [four(of.colour), four(line)];
    let [i, j, k, l, m, n] = [half[0], half[1], round, width, rough, stroke].map(f32::to_bits);
    [a, b, c, d, e, f, g, h, i, j, k, l, m, n, form, chance]
}

#[cfg(test)]
mod tests {
    use super::*;
    use wall_core::Outline;

    #[test]
    fn all_of_it_is_as_fine_as_the_picture() {
        let shape = Shape {
            form: wall_core::Form::Hexagon,
            colour: Some(Colour([255, 0, 51])),
            round: 30.0,
            outline: Some(Outline {
                width: 8.0,
                colour: Colour([0, 255, 0]),
            }),
            rough: 20.0,
        };
        let of = |shape: &Shape, scale| {
            let all = numbers(shape, [400, 100], scale, 7);
            let (floats, whole) = all.split_at(14);
            let floats: Vec<f32> = floats.iter().map(|one| f32::from_bits(*one)).collect();
            (floats, [whole[0], whole[1]])
        };
        let (floats, whole) = of(&shape, 0.5);
        assert_eq!(floats[..8], [1.0, 0.0, 0.2, 1.0, 0.0, 1.0, 0.0, 1.0]);
        assert_eq!(floats[8..], [200.0, 50.0, 15.0, 4.0, 10.0, 1.5]);
        assert_eq!(whole, [2, 7]);
        // No corner is rounder than half of its shorter side, and no stroke is finer than a point.
        assert_eq!(of(&shape, 2.0).0[10..], [50.0, 16.0, 40.0, 6.0]);
        assert_eq!(of(&shape, 0.1).0[13], 1.0);
        let still = Shape {
            form: wall_core::Form::Ellipse,
            rough: 0.0,
            colour: None,
            outline: None,
            ..shape
        };
        let (floats, whole) = of(&still, 1.0);
        assert_eq!([floats[3], floats[7], floats[11], floats[12]], [0.0; 4]);
        assert_eq!(whole, [1, 0]);
    }

    #[test]
    fn the_same_picture_is_drawn_anew_as_long_as_it_has_the_size() {
        let card = Card::with(wgpu::Features::empty()).expect("a card");
        let mut all = Forms::new(&card);
        let shape = Shape {
            colour: Some(Colour([255; 3])),
            ..Shape::default()
        };
        let mut next = |points| {
            all.begin();
            all.next(&shape, points, 1.0, 0).unwrap();
            (all.all[0].view.clone(), all.all[0].size, all.all.len())
        };
        let (first, size, _) = next([200.4, 99.6]);
        assert_eq!(size, [200, 100]);
        assert_eq!(next([200.0, 100.0]), (first.clone(), [200, 100], 1));
        assert_ne!(next([100.0, 200.0]).0, first);
        // No card has a larger one.
        assert_eq!(next([16_384.0, 100.0]).1, [8192, 50]);
        assert_eq!(next([0.2, 9.0]).1, [1, 9]);
    }
}
