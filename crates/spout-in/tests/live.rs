//! The whole way of a picture: shared by Direct3D 11, drawn by wgpu. Runs on Windows with its software
//! card (CI windows-latest).
#![cfg(windows)]

mod help;

use help::{TestSender, device, fill, sender, sender_of, texture};
use spout_in::{Live, LiveError, Seen};
use std::sync::mpsc;
use std::thread::sleep;
use std::time::Duration;
use wgpu::util::TextureBlitter;
use windows::Win32::Graphics::Direct3D11::{ID3D11DeviceContext, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::*;

const TARGET: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The software card, driven by wgpu.
struct Card {
    device: wgpu::Device,
    queue: wgpu::Queue,
    blitter: TextureBlitter,
}

impl Card {
    fn open() -> Card {
        let mut asked = wgpu::InstanceDescriptor::new_without_display_handle();
        asked.backends = wgpu::Backends::DX12;
        let instance = wgpu::Instance::new(asked);
        let options = wgpu::RequestAdapterOptions {
            force_fallback_adapter: true,
            ..Default::default()
        };
        let adapter = pollster::block_on(instance.request_adapter(&options)).unwrap();
        let asked = wgpu::DeviceDescriptor::default();
        let (device, queue) = pollster::block_on(adapter.request_device(&asked)).unwrap();
        let blitter = TextureBlitter::new(&device, TARGET);
        Card {
            device,
            queue,
            blitter,
        }
    }

    /// Draws the newest picture and reads back what was drawn: red, green, blue, alpha.
    fn draw(&self, live: &mut Live) -> ([u32; 2], Vec<[u8; 4]>) {
        let picture = live.newest().expect("a picture");
        let size = picture.size();
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let row = (size.width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let back = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * size.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let [from, to] = [&picture, &target].map(|t| t.create_view(&Default::default()));
        self.blitter.copy(&self.device, &mut encoder, &from, &to);
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row),
            rows_per_image: None,
        };
        let to = wgpu::TexelCopyBufferInfo {
            buffer: &back,
            layout,
        };
        encoder.copy_texture_to_buffer(target.as_image_copy(), to, size);
        let work = self.queue.submit([encoder.finish()]);
        live.used(work.expect("the card takes the work"));
        let (tell, told) = mpsc::channel();
        back.map_async(wgpu::MapMode::Read, .., move |done| {
            tell.send(done).unwrap()
        });
        let wait = wgpu::PollType::wait_indefinitely();
        self.device.poll(wait).unwrap();
        told.recv().unwrap().unwrap();
        let bytes = back.get_mapped_range(..).unwrap();
        let rows = bytes.chunks(row as usize);
        let points = rows.flat_map(|row| row[..size.width as usize * 4].as_chunks().0);
        ([size.width, size.height], points.copied().collect())
    }
}

/// Looks until the sender's next picture is there.
fn arrives(live: &mut Live) {
    let before = live.newest();
    for _ in 0..20_000 {
        live.look().unwrap();
        if live.newest() != before {
            return;
        }
        sleep(Duration::from_micros(200));
    }
    panic!("no picture came");
}

/// The left half in one colour, the right half in another one.
fn halves(
    ctx: &ID3D11DeviceContext,
    to: &ID3D11Texture2D,
    [w, h]: [u32; 2],
    colours: [[u8; 4]; 2],
) {
    let row = colours.map(|colour| colour.repeat(w as usize / 2)).concat();
    let bytes = row.repeat(h as usize);
    unsafe {
        ctx.UpdateSubresource(to, 0, None, bytes.as_ptr().cast(), w * 4, 0);
        ctx.Flush();
    }
}

#[test]
fn a_picture_arrives_with_its_colours() {
    let card = Card::open();
    let (dev, ctx) = device();
    for (format, red, blue) in [
        (
            DXGI_FORMAT_B8G8R8A8_UNORM,
            [0, 0, 255, 255],
            [255, 0, 0, 255],
        ),
        (
            DXGI_FORMAT_R8G8B8A8_UNORM,
            [255, 0, 0, 255],
            [0, 0, 255, 255],
        ),
    ] {
        let s = sender_of(&dev, "live-colours", 640, 360, format);
        halves(&ctx, &s.tex, [640, 360], [red, blue]);
        let mut live = Live::follow(&card.device, "live-colours").unwrap();
        arrives(&mut live);
        let (size, points) = card.draw(&mut live);
        assert_eq!(size, [640, 360]);
        for row in points.chunks(640) {
            assert!(
                row[..320].iter().all(|p| *p == [255, 0, 0, 255]),
                "{format:?}"
            );
            assert!(
                row[320..].iter().all(|p| *p == [0, 0, 255, 255]),
                "{format:?}"
            );
        }
    }
}

#[test]
fn the_last_picture_stays_when_the_sender_is_gone_and_another_size_is_taken_up() {
    let card = Card::open();
    let (dev, ctx) = device();
    let mut live = Live::follow(&card.device, "live-size").unwrap();
    assert_eq!(live.look().unwrap(), Seen::Nothing, "it may come later");
    assert!(live.newest().is_none());

    let s = sender(&dev, "live-size", 640, 360);
    fill(&ctx, &s.tex, 640, 360, 90);
    arrives(&mut live);
    drop(s);
    assert_eq!(live.look().unwrap(), Seen::Nothing);
    assert_eq!(card.draw(&mut live), ([640, 360], vec![[90; 4]; 640 * 360]));

    let s = sender(&dev, "live-size", 320, 180);
    fill(&ctx, &s.tex, 320, 180, 180);
    arrives(&mut live);
    assert_eq!(
        card.draw(&mut live),
        ([320, 180], vec![[180; 4]; 320 * 180])
    );
}

#[test]
fn a_picture_that_cannot_be_opened_is_told_and_tried_again_later() {
    let card = Card::open();
    let (dev, _) = device();
    // A handle that is none, as one of another graphics card is none on this one.
    let _s = TestSender::new(
        "live-closed",
        [0xDEAD, 64, 64, 87],
        texture(&dev, 64, 64, true),
    );
    let mut live = Live::follow(&card.device, "live-closed").unwrap();
    let Err(why) = live.look() else {
        panic!("it was opened");
    };
    assert!(matches!(why, LiveError::Closed { .. }), "{why}");
    assert!(why.to_string().contains("live-closed"), "{why}");
    assert_eq!(live.look().unwrap(), Seen::Waiting, "not at once again");
    sleep(Duration::from_millis(1100));
    assert!(live.look().is_err());
}

/// One writes as fast as it can while the other draws: nothing that is drawn may be half of one
/// picture and half of another.
#[test]
fn five_hundred_pictures_in_a_row_are_whole() {
    const PICTURES: u32 = 500;
    let card = Card::open();
    let (ready, is_ready) = mpsc::channel();
    let (finish, finished) = mpsc::channel::<()>();
    let sending = std::thread::spawn(move || {
        let (dev, ctx) = device();
        let s = sender(&dev, "live-many", 320, 180);
        ready.send(()).unwrap();
        for picture in 1..=PICTURES {
            let colour = [(picture % 256) as u8, (picture / 256) as u8, 7, 255];
            s.write(&dev, &ctx, || halves(&ctx, &s.tex, [320, 180], [colour; 2]));
            sleep(Duration::from_millis(1));
        }
        // Until the last one was seen.
        finished.recv().unwrap();
    });
    is_ready.recv().unwrap();
    let mut live = Live::follow(&card.device, "live-many").unwrap();
    arrives(&mut live);
    let (mut last, mut different) = (0, 0);
    for _ in 0..50_000 {
        live.look().unwrap();
        let (_, points) = card.draw(&mut live);
        let [red, green, blue, _] = points[0];
        assert!(
            points.iter().all(|p| *p == points[0]),
            "two pictures in one after {last}"
        );
        assert_eq!(red, 7);
        let picture = u32::from(green) * 256 + u32::from(blue);
        assert!(picture >= last, "{picture} after {last}");
        different += u32::from(picture > last);
        last = picture;
        if last == PICTURES {
            break;
        }
    }
    finish.send(()).unwrap();
    sending.join().unwrap();
    assert_eq!(last, PICTURES);
    assert!(different > 50, "only {different} were seen");
}
