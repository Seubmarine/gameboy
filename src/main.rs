use std::{env::args, fs, io::Read, time::Duration};

use crate::{cartridge::Cartridge, gameboy::GameBoy};
mod cartridge;
mod gameboy;
mod joypad;
mod mbc;
mod ppu;
mod sm83;

fn main() {
    let path = args()
        .nth(1)
        .unwrap_or("rom/Legend of Zelda, The - Link's Awakening (France).gb".to_string());
    let mut file = fs::File::open(path).unwrap();

    let mut file_bytes = Vec::new();
    file.read_to_end(&mut file_bytes).unwrap();

    let c = Cartridge::load(&file_bytes).unwrap();
    for w in &c.warnings {
        println!("Warning!: {w:?}");
    }

    println!("{c}");

    let mut gb = GameBoy::load(&c);
    let sdl = sdl2::init().unwrap();
    let video = sdl.video().unwrap();

    let window = video
        .window(
            "Emu",
            (Frame::SIZE_X * 4) as u32,
            (Frame::SIZE_Y * 4) as u32,
        )
        .position_centered()
        .build()
        .map_err(|e| e.to_string())
        .unwrap();

    let mut canvas = window
        .into_canvas()
        .present_vsync()
        .build()
        .map_err(|e| e.to_string())
        .unwrap();

    // Optional: crisp pixel scaling
    sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "nearest");
    canvas
        .set_logical_size(Frame::SIZE_X as u32, Frame::SIZE_Y as u32)
        .map_err(|e| e.to_string())
        .unwrap();

    let texture_creator = canvas.texture_creator();
    let mut texture = texture_creator
        .create_texture_streaming(
            sdl2::pixels::PixelFormatEnum::RGB555,
            Frame::SIZE_X as u32,
            Frame::SIZE_Y as u32,
        )
        .map_err(|e| e.to_string())
        .unwrap();

    // let mut frame = ppu::tests::frame_linear_color();
    let mut events = sdl.event_pump().unwrap();

    use sdl2::event::Event;
    use sdl2::keyboard::Keycode;
    'running: loop {
        for e in events.poll_iter() {
            match e {
                Event::KeyDown { keycode, .. } => {
                    if let Some(code) = keycode {
                        match code {
                            Keycode::T => gb.button_press(joypad::Button::Start),
                            Keycode::E => gb.button_press(joypad::Button::Select),
                            Keycode::UP => gb.button_press(joypad::Button::Up),
                            Keycode::Down => gb.button_press(joypad::Button::Down),
                            Keycode::Left => gb.button_press(joypad::Button::Left),
                            Keycode::Right => gb.button_press(joypad::Button::Right),
                            Keycode::A => gb.button_press(joypad::Button::A),
                            Keycode::B => gb.button_press(joypad::Button::B),
                            _ => (),
                        }
                    }
                }
                Event::Quit { .. }
                | Event::KeyDown {
                    keycode: Some(Keycode::Escape),
                    ..
                } => break 'running,
                _ => {}
            }
        }
        gb.run_until_vblank();
        gb.button_unpress_all();
        let mut frame = gb.get_frame();
        // ... run your emulator and fill frame.pixels here ...
        render(&frame, &mut texture).unwrap();
        const TARGET_FPS: u64 = 60;
        const FRAME_DURATION: Duration = Duration::from_nanos(1_000_000_000 / TARGET_FPS);
        std::thread::sleep(FRAME_DURATION);
        canvas.clear();
        canvas.copy(&texture, None, None).unwrap();
        canvas.present();
    }
}

use ppu::Frame;

fn sdl2_test(frame: &Frame) -> Result<(), String> {
    let sdl = sdl2::init()?;
    let video = sdl.video()?;

    let window = video
        .window(
            "Emu",
            (Frame::SIZE_X * 4) as u32,
            (Frame::SIZE_Y * 4) as u32,
        )
        .position_centered()
        .build()
        .map_err(|e| e.to_string())?;

    let mut canvas = window
        .into_canvas()
        .present_vsync()
        .build()
        .map_err(|e| e.to_string())?;

    // Optional: crisp pixel scaling
    sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "nearest");
    canvas
        .set_logical_size(Frame::SIZE_X as u32, Frame::SIZE_Y as u32)
        .map_err(|e| e.to_string())?;

    let texture_creator = canvas.texture_creator();
    let mut texture = texture_creator
        .create_texture_streaming(
            sdl2::pixels::PixelFormatEnum::RGB555,
            Frame::SIZE_X as u32,
            Frame::SIZE_Y as u32,
        )
        .map_err(|e| e.to_string())?;

    // let mut frame = ppu::tests::frame_linear_color();
    let mut events = sdl.event_pump()?;

    use sdl2::event::Event;
    use sdl2::keyboard::Keycode;
    'running: loop {
        for e in events.poll_iter() {
            match e {
                Event::Quit { .. }
                | Event::KeyDown {
                    keycode: Some(Keycode::Escape),
                    ..
                } => break 'running,
                _ => {}
            }
        }

        // ... run your emulator and fill frame.pixels here ...
        render(&frame, &mut texture)?;

        canvas.clear();
        canvas.copy(&texture, None, None)?;
        canvas.present();
    }
    Ok(())
}

fn render(frame: &Frame, texture: &mut sdl2::render::Texture) -> Result<(), String> {
    // View the [u16] as bytes (native endian, which is what SDL expects)
    let bytes: &[u8] = frame.get_raw();
    texture
        .update(None, bytes, Frame::SIZE_X * 2) // pitch in bytes
        .map_err(|e| e.to_string())
}
