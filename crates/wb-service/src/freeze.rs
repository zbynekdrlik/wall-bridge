//! The frozen picture after an Arena crash (#48), between the scene watch, the page and the
//! output workers. `wb_core::freeze` decides; a worker asks at its sender check and never waits
//! for a lock.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;
use wb_core::freeze::Word;
use wb_core::preset::MAX_OUTPUTS;

#[derive(Default)]
pub struct Board {
    /// A scene watch runs, so its word is worth waiting for.
    watched: AtomicBool,
    /// Its last word.
    word: Mutex<Option<Word>>,
    /// Presses of "show the live picture now" so far.
    live_asked: AtomicU64,
    /// For each output: the texture that plays on it, 0 = none.
    playing: [AtomicU32; MAX_OUTPUTS],
}

impl Board {
    pub fn watching(&self) {
        self.watched.store(true, Ordering::Release);
    }

    pub fn watched(&self) -> bool {
        self.watched.load(Ordering::Acquire)
    }

    pub fn say(&self, w: Word) {
        *self.word.lock().expect("word lock poisoned") = Some(w);
    }

    /// Never waits: a busy lock is left for the next check.
    pub fn word(&self) -> Option<Word> {
        self.word.try_lock().ok().and_then(|w| *w)
    }

    /// The outputs show the live picture from their next sender check on.
    pub fn show_live(&self) {
        self.live_asked.fetch_add(1, Ordering::Release);
    }

    pub fn live_asked(&self) -> u64 {
        self.live_asked.load(Ordering::Acquire)
    }

    /// The texture that plays on output `index` (`None` = black, or nothing is read).
    pub fn set_playing(&self, index: usize, texture: Option<u32>) {
        self.playing[index].store(texture.unwrap_or(0), Ordering::Release);
    }

    /// Whether this texture plays on any output.
    pub fn plays(&self, texture: u32) -> bool {
        let mut all = self.playing.iter();
        texture != 0 && all.any(|p| p.load(Ordering::Acquire) == texture)
    }
}

#[cfg(windows)]
pub use output::{Fade, OnOutput};

#[cfg(windows)]
mod output {
    use super::Board;
    use crate::api::Shared;
    use crate::engine::now_ms;
    use crate::pass::{self, Pass};
    use std::sync::Arc;
    use tracing::{error, info, warn};
    use wb_core::freeze::{Freeze, Keep, Shows, Step};
    use wb_core::spout_wire::Content;
    use windows::core::{Error, Result};
    use windows::Win32::Foundation::E_FAIL;
    use windows::Win32::Graphics::Direct3D11::*;

    const SHADER: &str = "
Texture2D frozen : register(t0);
Texture2D live : register(t1);
cbuffer Mix : register(b0) { float4 live_share; };
float4 ps(V i) : SV_Target {
    return float4(lerp(frozen.Sample(linear_clamp, i.uv).rgb,
                       live.Sample(linear_clamp, i.uv).rgb, live_share.x), 1);
}
";

    /// The textures of one output. All of them are made here, none on the refresh path.
    pub struct Fade {
        pass: Pass,
        size: (u32, u32),
        frozen: ID3D11Texture2D,
        frozen_view: ID3D11ShaderResourceView,
        blend: ID3D11Texture2D,
        blend_target: ID3D11RenderTargetView,
        /// One for each ring slot.
        live: Vec<ID3D11ShaderResourceView>,
        share: ID3D11Buffer,
    }

    impl Fade {
        pub fn new(device: &ID3D11Device, slots: &[ID3D11Texture2D]) -> Result<Fade> {
            let size = pass::size(slots.first().ok_or_else(|| Error::from(E_FAIL))?);
            let frozen = pass::texture(device, size, D3D11_BIND_SHADER_RESOURCE)?;
            let blend = pass::texture(device, size, D3D11_BIND_RENDER_TARGET)?;
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<[f32; 4]>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            let mut share = None;
            unsafe { device.CreateBuffer(&desc, None, Some(&mut share))? };
            Ok(Fade {
                pass: Pass::new(device, SHADER)?,
                size,
                frozen_view: pass::view(device, &frozen)?,
                frozen,
                blend_target: pass::target(device, &blend)?,
                blend,
                live: slots
                    .iter()
                    .map(|t| pass::view(device, t))
                    .collect::<Result<_>>()?,
                share: share.ok_or_else(|| Error::from(E_FAIL))?,
            })
        }

        /// `picture` becomes the frozen one.
        pub fn freeze(&self, ctx: &ID3D11DeviceContext, picture: &ID3D11Texture2D) {
            unsafe { ctx.CopyResource(&self.frozen, picture) };
        }

        /// The blend that is shown becomes the frozen picture.
        pub fn freeze_blend(&self, ctx: &ID3D11DeviceContext) {
            self.freeze(ctx, &self.blend);
        }

        /// Mixes the frozen picture with ring slot `slot`; `share` of it is the live one.
        pub fn mix(&self, ctx: &ID3D11DeviceContext, slot: usize, share: f32) {
            let value = [share, 0.0, 0.0, 0.0];
            unsafe {
                ctx.UpdateSubresource(&self.share, 0, None, value.as_ptr() as _, 0, 0);
                ctx.PSSetConstantBuffers(0, Some(&[Some(self.share.clone())]));
            }
            let pictures = [&self.frozen_view, &self.live[slot]];
            self.pass.draw(ctx, &self.blend_target, self.size, pictures);
        }

        pub fn frozen(&self) -> &ID3D11Texture2D {
            &self.frozen
        }

        pub fn blend(&self) -> &ID3D11Texture2D {
            &self.blend
        }
    }

    /// The freeze of one output, held by its worker while its display is open.
    pub struct OnOutput {
        freeze: Freeze,
        fade: Fade,
        board: Arc<Board>,
        index: usize,
        sender: String,
        /// Presses that were taken into account.
        asked: u64,
        /// What the status says.
        told: Option<u64>,
    }

    impl OnOutput {
        /// `None` when the textures cannot be made: the output then behaves as without a freeze.
        /// `open` = the texture the reader has open already.
        pub fn new(
            device: &ID3D11Device,
            slots: &[ID3D11Texture2D],
            hz: f64,
            open: Option<u32>,
            board: &Arc<Board>,
            (index, sender): (usize, &str),
        ) -> Option<OnOutput> {
            let fade = Fade::new(device, slots)
                .inspect_err(|e| error!(err = ?e, "no freeze on this output after an Arena crash"))
                .ok()?;
            Some(OnOutput {
                freeze: Freeze::new(hz, open, now_ms()),
                fade,
                board: board.clone(),
                index,
                sender: sender.into(),
                asked: board.live_asked(),
                told: None,
            })
        }

        fn keep(
            &self,
            ctx: &ID3D11DeviceContext,
            keep: Option<Keep>,
            live: Option<&ID3D11Texture2D>,
        ) {
            match (keep, live) {
                (Some(Keep::Live), Some(t)) => self.fade.freeze(ctx, t),
                (Some(Keep::Blend), _) => self.fade.freeze_blend(ctx),
                _ => return,
            }
            info!(sender = %self.sender, ?keep, "picture frozen");
        }

        /// The sender is gone. `live` = the pacer's last picture.
        pub fn lost(&mut self, ctx: &ID3D11DeviceContext, live: Option<&ID3D11Texture2D>) {
            let keep = self.freeze.lost(now_ms(), live.is_some());
            self.keep(ctx, keep, live);
        }

        /// The sender's texture was opened. Call it before the ring slots are cleared.
        pub fn opened(
            &mut self,
            ctx: &ID3D11DeviceContext,
            handle: u32,
            live: Option<&ID3D11Texture2D>,
        ) {
            let keep = self.freeze.opened(handle, now_ms(), live.is_some());
            self.keep(ctx, keep, live);
        }

        pub fn picture(&mut self, content: Content) {
            self.freeze.picture(content, now_ms());
        }

        /// The sender check: the word of the scene watch, the button on the page, the status.
        pub fn check(&mut self, status: &Shared) {
            self.board
                .set_playing(self.index, self.freeze.playing(now_ms()));
            let asked = self.board.live_asked();
            if asked != self.asked {
                self.asked = asked;
                if self.freeze.show_live() {
                    warn!(sender = %self.sender, "frozen picture ended by a person");
                }
            }
            let plays = self.freeze.open().is_some_and(|t| self.board.plays(t));
            let (word, watched) = (self.board.word(), self.board.watched());
            if let Some(end) = self.freeze.check(now_ms(), word, watched, plays) {
                info!(sender = %self.sender, ?end, ?word, fade = end.fades(), "frozen picture ends");
            }
            let since = self.freeze.since_ms();
            if since != self.told {
                // A busy status takes it at the next check.
                if let Ok(mut st) = status.try_write() {
                    st.outputs[self.index].frozen_since_ms = since;
                    self.told = since;
                }
            }
        }

        /// One refresh; draws the blend while it fades. `new` = the pacer handed out a new
        /// picture, `slot` = its last one.
        pub fn on_vblank(
            &mut self,
            ctx: &ID3D11DeviceContext,
            new: bool,
            slot: Option<usize>,
        ) -> Step {
            let fading = matches!(self.freeze.shows(), Shows::Blend);
            let step = self.freeze.on_vblank(new);
            match step {
                Step::Blend(share) => self.fade.mix(ctx, slot.unwrap_or(0), share),
                Step::Restore if fading => info!(sender = %self.sender, "live picture faded in"),
                _ => {}
            }
            step
        }

        /// What is on the output instead of the pacer's last picture.
        pub fn cover(&self) -> Option<&ID3D11Texture2D> {
            match self.freeze.shows() {
                Shows::Live => None,
                Shows::Frozen => Some(self.fade.frozen()),
                Shows::Blend => Some(self.fade.blend()),
            }
        }
    }

    impl Drop for OnOutput {
        fn drop(&mut self) {
            self.board.set_playing(self.index, None);
        }
    }
}
