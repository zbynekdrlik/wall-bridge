//! A film as a picture for the layers.

use film_source::{Facts, Kind, Player};
use gpu_card::Card;
use layers::{Form, Picture};
use std::path::Path;

pub struct Film {
    player: Player,
    shown: Option<(wgpu::Texture, Facts, Picture)>,
    card: Card,
}

impl Film {
    pub fn open(card: &Card, path: &Path, canvas: [u32; 2]) -> Result<Film, String> {
        Ok(Film {
            player: Player::open(path, canvas)?,
            shown: None,
            card: card.clone(),
        })
    }

    /// The picture that belongs to this time; `None` until the first one is read.
    pub fn at(&mut self, seconds: f64) -> Result<Option<Picture>, String> {
        let is_new = self.player.go(seconds);
        let (facts, words) = match (self.player.facts(), self.player.picture()) {
            (Some(facts), Some(picture)) => (facts, &picture.words),
            _ => match self.player.trouble() {
                Some(why) => return Err(why.to_string()),
                None => return Ok(None),
            },
        };
        if self.shown.is_none() {
            let (texture, picture) = room(&self.card, &facts)?;
            self.shown = Some((texture, facts, picture));
        } else if !is_new {
            return Ok(self.shown.as_ref().map(|shown| shown.2.clone()));
        }
        let Some((texture, facts, picture)) = &self.shown else {
            return Ok(None);
        };
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        let [width, _] = facts.stored();
        let across = match facts.kind {
            Kind::Plain => width,
            Kind::Bc1 | Kind::Bc3 => width / 4,
        };
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(across * facts.kind.words() as u32 * 4),
            rows_per_image: None,
        };
        let to = texture.as_image_copy();
        (self.card.queue).write_texture(to, &bytes, layout, texture.size());
        Ok(Some(picture.clone()))
    }

    /// How many of its pictures were not there in time.
    pub fn missed(&self) -> u64 {
        self.player.missed()
    }
}

fn room(card: &Card, facts: &Facts) -> Result<(wgpu::Texture, Picture), String> {
    let [width, height] = facts.stored();
    let texture = card.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("film"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: match facts.kind {
            Kind::Bc1 => wgpu::TextureFormat::Bc1RgbaUnorm,
            Kind::Bc3 => wgpu::TextureFormat::Bc3RgbaUnorm,
            Kind::Plain => wgpu::TextureFormat::Rgba8Unorm,
        },
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let form = match facts.kind {
        Kind::Bc1 => Form::Opaque,
        Kind::Bc3 | Kind::Plain => Form::Straight,
    };
    let picture = Picture::new(&texture, facts.size, form).map_err(|e| e.to_string())?;
    Ok((texture, picture))
}
