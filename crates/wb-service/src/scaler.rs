//! Draws a picture of another size over the whole output (#40): the reader copies the sender's
//! picture or slice into `input`, one shader pass draws it into the ring slot. The
//! reader has let go of Arena's mutex by then, as without scaling.

use crate::pass::{self, Pass};
use tracing::{error, info};
use windows::core::{Error, Result};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct3D11::*;

const SHADER: &str = "
Texture2D picture : register(t0);
float4 ps(V i) : SV_Target { return float4(picture.Sample(linear_clamp, i.uv).rgb, 1); }
";

struct Input {
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    size: (u32, u32),
}

pub struct Scaler {
    pass: Pass,
    /// One for each ring slot.
    targets: Vec<ID3D11RenderTargetView>,
    /// Size of the slots.
    size: (u32, u32),
    /// The picture to scale; `None` while its size is the output's, or nothing is open.
    input: Option<Input>,
}

impl Scaler {
    pub fn new(device: &ID3D11Device, slots: &[ID3D11Texture2D]) -> Result<Scaler> {
        let targets = slots
            .iter()
            .map(|t| pass::target(device, t))
            .collect::<Result<Vec<_>>>()?;
        Ok(Scaler {
            pass: Pass::new(device, SHADER)?,
            targets,
            size: pass::size(slots.first().ok_or_else(|| Error::from(E_FAIL))?),
            input: None,
        })
    }

    /// Prepares for pictures of this size (`None` = nothing open). Returns whether they are
    /// scaled; a picture of the output's size is copied straight into the slot.
    pub fn fit(&mut self, device: &ID3D11Device, picture: Option<(u32, u32)>) -> bool {
        let Some(size) = picture.filter(|p| *p != self.size) else {
            self.input = None;
            return false;
        };
        if self.input.as_ref().is_some_and(|i| i.size == size) {
            return true;
        }
        self.input = match input(device, size) {
            Ok(i) => {
                info!(from = ?size, to = ?self.size, "picture is scaled to the output");
                Some(i)
            }
            Err(e) => {
                error!(err = ?e, ?size, "no texture to scale from, the picture is cropped");
                None
            }
        };
        self.input.is_some()
    }

    /// Where the reader copies the picture; `None` = straight into the ring slot.
    pub fn input(&self) -> Option<&ID3D11Texture2D> {
        self.input.as_ref().map(|i| &i.texture)
    }

    /// Draws `input` over ring slot `slot`; nothing to do when the picture was copied there.
    pub fn draw(&self, ctx: &ID3D11DeviceContext, slot: usize) {
        if let Some(i) = &self.input {
            self.pass
                .draw(ctx, &self.targets[slot], self.size, [&i.view]);
        }
    }
}

fn input(device: &ID3D11Device, size: (u32, u32)) -> Result<Input> {
    let texture = pass::texture(device, size, D3D11_BIND_SHADER_RESOURCE)?;
    Ok(Input {
        view: pass::view(device, &texture)?,
        texture,
        size,
    })
}
