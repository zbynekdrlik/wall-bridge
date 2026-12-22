//! "Show numbers on the outputs" (#40), between the page and the output workers.
//! `wb_core::numbers` decides; without a request a worker only reads one atomic at its sender
//! check, and nothing at the other vblanks.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use wb_core::numbers::Request;

/// The last press of the button.
pub struct Numbers {
    epoch: Instant,
    /// Presses so far; 0 = none.
    count: AtomicU64,
    last: Mutex<Request>,
}

impl Default for Numbers {
    fn default() -> Self {
        Numbers {
            epoch: Instant::now(),
            count: AtomicU64::new(0),
            last: Mutex::default(),
        }
    }
}

impl Numbers {
    /// The clock of the requests.
    pub fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    /// The workers pick it up at their next sender check.
    pub fn ask(&self, r: Request) {
        let mut last = self.last.lock().expect("numbers lock poisoned");
        *last = r;
        self.count.fetch_add(1, Ordering::Release);
    }

    /// The number for the display `monitor` and when it was asked for, once for each request
    /// after `seen`. Never waits: a busy lock is left for the next check.
    pub fn newer(&self, seen: &mut u64, monitor: &str) -> Option<(usize, u64)> {
        if self.count.load(Ordering::Acquire) == *seen {
            return None;
        }
        let last = self.last.try_lock().ok()?;
        *seen = self.count.load(Ordering::Acquire);
        let number = last.number_for(monitor, self.now_ms())?;
        Some((number, last.asked_ms))
    }
}

#[cfg(windows)]
pub use output::{texture, OnOutput};

#[cfg(windows)]
mod output {
    use std::sync::mpsc::{channel, Receiver};
    use std::time::Instant;
    use tracing::{error, info};
    use wb_core::numbers::{picture, Step, Turn};
    use windows::core::{Error, Result};
    use windows::Win32::Foundation::E_FAIL;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::*;

    /// The numbers on one output, held by its worker only while they are wanted.
    pub struct OnOutput {
        turn: Turn,
        coming: Receiver<ID3D11Texture2D>,
        texture: Option<ID3D11Texture2D>,
    }

    impl OnOutput {
        /// Has the picture made on a helper thread; `before` is what this output shows now.
        pub fn start(
            before: Option<OnOutput>,
            device: &ID3D11Device,
            number: usize,
            (w, h): (u32, u32),
            asked_ms: u64,
        ) -> OnOutput {
            let (tx, coming) = channel();
            let device = device.clone();
            let made = crate::priority::spawn_helper("numbers", move || {
                let t = Instant::now();
                match texture(&device, number, w, h) {
                    Ok(p) => {
                        info!(
                            number,
                            w,
                            h,
                            ms = t.elapsed().as_millis() as u64,
                            "number drawn"
                        );
                        // The worker may have ended meanwhile.
                        let _ = tx.send(p);
                    }
                    Err(e) => error!(number, w, h, err = ?e, "number not drawn"),
                }
            });
            if let Err(e) = made {
                error!(err = %e, "no thread to draw the number");
            }
            match before {
                Some(mut b) => {
                    b.turn.again(asked_ms);
                    b.coming = coming;
                    b
                }
                None => OnOutput {
                    turn: Turn::new(asked_ms),
                    coming,
                    texture: None,
                },
            }
        }

        pub fn on_vblank(&mut self, now_ms: u64) -> Step {
            let new = self.coming.try_recv().ok();
            let ready = new.is_some();
            if ready {
                self.texture = new;
            }
            self.turn.on_vblank(now_ms, ready)
        }

        /// The number's picture, there from [`Step::Show`] on.
        pub fn texture(&self) -> Option<&ID3D11Texture2D> {
            self.texture.as_ref()
        }
    }

    /// `number` as a texture of the output's size. Uses only the device, which is free-threaded,
    /// never the worker's context.
    pub fn texture(
        device: &ID3D11Device,
        number: usize,
        w: u32,
        h: u32,
    ) -> Result<ID3D11Texture2D> {
        let pixels = picture(number, w as usize, h as usize);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let data = D3D11_SUBRESOURCE_DATA {
            pSysMem: pixels.as_ptr() as _,
            SysMemPitch: w * 4,
            SysMemSlicePitch: 0,
        };
        let mut t = None;
        unsafe { device.CreateTexture2D(&desc, Some(&data), Some(&mut t))? };
        t.ok_or_else(|| Error::from(E_FAIL))
    }
}
