use crate::gameboy::Interrupt;
use std::{collections::VecDeque, fmt::Write};

#[derive(Debug)]
struct Pixel {
    color: u8, //index into the palette
    palette: u8,
    sprite_priority: u8, //oam index
    background_priority: bool,
}

impl Pixel {
    fn rgb16(r: f32, g: f32, b: f32) -> u16 {
        assert!(r >= 0.0 && r <= 1.0);
        assert!(g >= 0.0 && g <= 1.0);
        assert!(b >= 0.0 && b <= 1.0);
        const HIGH: f32 = 0b11111 as f32;
        let r = (HIGH * r) as u16;
        let g = (HIGH * g) as u16;
        let b = (HIGH * b) as u16;
        r << 10 | g << 5 | b
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    First,
    Second,
}

#[derive(Debug, PartialEq, Eq)]
enum FetcherState {
    GetTile,
    GetTileDataLow,
    GetTileDataHigh,
    Sleep,
    Push,
}

impl FetcherState {
    fn next_state(&self) -> FetcherState {
        match self {
            GetTile => GetTileDataLow,
            GetTileDataLow => GetTileDataHigh,
            GetTileDataHigh => Sleep,
            Sleep => Push,
            Push => GetTile,
        }
    }
}

#[derive(Debug)]
struct Fetcher {
    background_fifo: VecDeque<Pixel>,
    step: Step,
    state: FetcherState,
    // current_tile: Tile,
    current_tile: u8,
    data_low: u8,
    data_high: u8,
    x: u8,
    y: u8,
}

use self::{FetcherState::*, Step::*};
impl Fetcher {
    fn new() -> Fetcher {
        Fetcher {
            background_fifo: VecDeque::new(),
            state: GetTile,
            // current_tile: Tile::new(&[0; Tile::BYTE_SIZE]),
            current_tile: 0xFF,
            step: First,
            x: 0,
            y: 0,
            data_low: 0,
            data_high: 0,
        }
    }

    fn push_step(&mut self) {
        let pixels = Tile::decode_row(self.data_low, self.data_high);
        for pixel in pixels {
            self.background_fifo.push_back(Pixel {
                color: pixel,
                palette: 0,
                sprite_priority: 0,
                background_priority: false,
            });
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum PpuMode {
    OamScan = 2,
    DrawPixels = 3,
    HorizontalBlank = 0,
    VerticalBlank = 1,
}

impl Into<u8> for PpuMode {
    fn into(self) -> u8 {
        match self {
            PpuMode::OamScan => 2,
            PpuMode::DrawPixels => 3,
            PpuMode::HorizontalBlank => 0,
            PpuMode::VerticalBlank => 1,
        }
    }
}

pub struct Ppu {
    lx: u16,  //line x
    ly: u8,   //line y
    lyc: u8,  //line y compare
    scx: u8,  //Background viewport x (scrolling)
    scy: u8,  //Background viewport y (scrolling)
    lcdc: u8, //LCD Control
    stat: u8, //Status
    //GameBoy (non-color) palette
    bgp: u8,  //backgroud palette
    obp0: u8, //object palette 0
    obp1: u8, //object palette 1
    //GameBoy color palette
    bgpi: u8, //backgroud palette index
    bgpd: u8, //backgroud palette data
    obpi: u8, //object palette index
    obpd: u8, //object palette data
    //Window
    wy: u8, //window y
    wx: u8, //window x

    //ppu internal
    vblank: bool,
    stat_line: bool, //used for interrupt trigger, act like the stat of the previous cycle, (it's high if any stat is true, and becomes low when all stat are false)
    interrupts: u8,
    mode: PpuMode,
    pub frame: Frame,
    fetcher: Fetcher,
    pub vram: [u8; 0x2000],
    pub oam: [u8; Ppu::OAM_SIZE],
    pub dma: Dma,
}

impl Ppu {
    const OAM_SIZE: usize = 160;
    pub fn new() -> Ppu {
        Ppu {
            lx: 0,      //line x
            ly: 0,      //line y
            lyc: 0,     //line y compare
            scx: 0,     //Background viewport x (scrolling)
            scy: 0,     //Background viewport y (scrolling)
            lcdc: 0x91, //LCD Control
            stat: 0,    //Status
            //GameBoy (non-color) palette
            bgp: 0,  //backgroud palette
            obp0: 0, //object palette 0
            obp1: 0, //object palette 1
            //GameBoy color palette
            bgpi: 0, //backgroud palette index
            bgpd: 0, //backgroud palette data
            obpi: 0, //object palette index
            obpd: 0, //object palette data
            //Window
            wy: 0, //window y
            wx: 0, //window x
            //Internal
            vblank: false,
            stat_line: false,
            interrupts: 0,
            mode: PpuMode::OamScan,
            fetcher: Fetcher::new(),
            frame: Frame::new(),
            vram: [0; 0x2000],
            oam: [0; Ppu::OAM_SIZE],
            dma: Dma::new(),
        }
    }

    const LCDC_FLAG_ENABLED: u8 = 1 << 7;
    const LCDC_FLAG_WINDOW_TILEMAP_AREA: u8 = 1 << 6;
    const LCDC_FLAG_WINDOW_ENABLED: u8 = 1 << 5;
    const LCDC_FLAG_BACKGROUND_WINDOW_TILE_DATA_AREA: u8 = 1 << 4;
    const LCDC_FLAG_BACKGROUND_TILEMAP_AREA: u8 = 1 << 3;
    const LCDC_FLAG_OBJECT_SIZE: u8 = 1 << 2;
    const LCDC_FLAG_OBJECT_ENABLED: u8 = 1 << 1;
    const LCDC_FLAG_BACKGROUND_WINDOW_PRIORITY: u8 = 1 << 0;

    // fn get_background_tilemap_index(&self) -> Tilemap<'_> {
    //     let (t1, t2) = self.get_tilemaps();
    //     if self.lcdc & Ppu::LCDC_FLAG_BACKGROUND_TILEMAP_AREA == 0 {
    //         t1
    //     } else {
    //         t2
    //     }
    // }

    pub fn read_reg(&self, addr: u16) -> u8 {
        0x9F;
        match addr {
            0xFF40 => self.lcdc,
            0xFF41 => self.stat_read(),
            0xFF42 => self.scy,
            0xFF43 => self.scx,
            0xFF44 => self.ly,
            0xFF45 => self.lyc,
            0xFF46 => self.dma.read_dma(),
            0xFF47 => self.bgp,
            0xFF48 => self.obp0,
            0xFF49 => self.obp1,
            0xFF4A => self.wy,
            0xFF4B => self.wx,
            // ...
            _ => 0xFF,
        }
    }

    //register 0xFF40..=0xFF70
    pub fn write_reg(&mut self, addr: u16, v: u8) {
        match addr {
            0xFF40 => self.lcdc = v,
            0xFF41 => self.stat_write(v),
            0xFF42 => self.scy = v,
            0xFF43 => self.scx = v,
            0xFF44 => {}
            0xFF45 => self.set_lyc(v),
            0xFF46 => self.dma.start_dma(v),
            0xFF47 => self.bgp = v,
            0xFF48 => self.obp0 = v,
            0xFF49 => self.obp1 = v,
            0xFF4A => self.wy = v,
            0xFF4B => self.wx = v,
            0xFF6C => todo!("object priority mode"),
            0xFF70 => todo!("wram bank"),
            _ => unreachable!(),
        }
    }

    fn set_lyc(&mut self, value: u8) {
        self.lyc = value;
        self.update_stat();
    }

    fn set_ly(&mut self, value: u8) {
        self.ly = value;
        self.update_stat();
    }

    //All interrupt selector flags
    const STAT_FLAG_LYC: u8 = 1 << 6; //activate check if lyc == ly in interrupt
    const STAT_FLAG_MODE_2: u8 = 1 << 5; //activate check if mode 2
    const STAT_FLAG_MODE_1: u8 = 1 << 4; //activate check if mode 1
    const STAT_FLAG_MODE_0: u8 = 1 << 3; //activate check if mode 0
    //mask of all interrupt selector
    const STAT_FLAG_MASK: u8 =
        Ppu::STAT_FLAG_MODE_2 | Ppu::STAT_FLAG_MODE_1 | Ppu::STAT_FLAG_MODE_0 | Ppu::STAT_FLAG_LYC;
    //status is edge triggered, so we only fire stat interrupt if the value actually update
    fn update_stat(&mut self) {
        let mode: u8 = self.mode as u8;
        let line = (self.stat & Ppu::STAT_FLAG_LYC != 0 && self.ly == self.lyc)
            || (self.stat & Ppu::STAT_FLAG_MODE_2 != 0 && mode == 2)
            || (self.stat & Ppu::STAT_FLAG_MODE_1 != 0 && mode == 1)
            || (self.stat & Ppu::STAT_FLAG_MODE_0 != 0 && mode == 0);

        //Only trigger an interrupt if the previous stat line was false (all condition need to be false once)
        //stat_line is the previous status, it only trigger when going from low to high
        //high to high will no trigger anything, if we check lyc == ly, and the condition is true, it will trigger an interrupt once
        //This is the correct implementation of STAT blocking
        if line && !self.stat_line {
            self.interrupts |= Interrupt::Stat.flag();
        }
        self.stat_line = line;
    }

    fn stat_read(&self) -> u8 {
        let lyc_match = if self.lyc == self.ly { 0b100 } else { 0 };
        let mode: u8 = self.mode.into();
        0b10000000 | (self.stat & Ppu::STAT_FLAG_MASK) | lyc_match | mode
    }

    fn stat_write(&mut self, value: u8) {
        self.stat = value & Ppu::STAT_FLAG_MASK;
    }

    const SCAN_LINE_H: u16 = 456;
    const SCAN_LINE_V: u8 = 153;
    const VERTICAL_BLANK_BEGIN: u8 = 144;
    const OAM_SCAN_DURATION: u16 = 80;

    pub fn cycle_m(&mut self) {
        self.cycle_t();
        self.cycle_t();
        self.cycle_t();
        self.cycle_t();
    }

    fn set_mode(&mut self, mode: PpuMode) {
        self.mode = mode;
        self.update_stat();
    }

    fn bgp_index(&self, index: u8) -> u16 {
        let color_value = self.bgp >> (index * 2) & 0b11;
        match color_value {
            0 => Pixel::rgb16(1.0, 1.0, 1.0),
            1 => Pixel::rgb16(0.3, 0.3, 0.3),
            2 => Pixel::rgb16(0.2, 0.2, 0.2),
            3 => Pixel::rgb16(0.0, 0.0, 0.0),
            _ => unreachable!(),
        }
    }

    const DRAW_DELAY: u8 = 30 * 2;

    fn draw_screen(&mut self) {
        if !self.fetcher.background_fifo.is_empty() {
            let pixel = self.fetcher.background_fifo.pop_front().unwrap();
            // let col = match pixel.color {
            //     0 => 0,
            //     1 => 84,
            //     2 => 168,
            //     3 => 255,
            //     _ => unreachable!(),
            // } as f32 / 255.0;
            let rgb_color = self.bgp_index(pixel.color);
            self.frame
                .set_pixels(self.fetcher.x as usize, self.fetcher.y as usize, rgb_color);
            self.fetcher.x += 1;
        }
    }

    pub fn cycle_t(&mut self) {
        if self.ly == Ppu::VERTICAL_BLANK_BEGIN && self.lx == 0 {
            self.interrupts |= Interrupt::Vblank.flag();
        }

        if self.mode == PpuMode::OamScan && self.lx >= Ppu::OAM_SCAN_DURATION {
            //Begin Drawing pixels, so we reset fetcher states
            self.mode = PpuMode::DrawPixels;
            self.fetcher.x = 0;
            self.fetcher.data_low = 0;
            self.fetcher.data_high = 0;
            self.fetcher.state = FetcherState::GetTileDataLow;
            self.fetcher.step = Step::First;
        }

        if self.mode == PpuMode::DrawPixels {
            self.fetcher.y = self.ly;
            if self.fetcher.step == Step::First {
                self.fetcher.step = Step::Second
            } else if self.fetcher.step == Step::Second {
                match &self.fetcher.state {
                    GetTile => {
                        let tile_x = ((self.scx / 8) + (self.fetcher.x / 8)) & 0x1F; //between 0 and 31
                        let tile_y = self.ly.wrapping_add(self.scy) & 255; //between 0 and 255

                        // println!("{tile_x:?} {tile_y:?}");
                        let area = TileMapArea::from_lcdc(self.lcdc);
                        self.fetcher.current_tile = self.tilemap_get_tile_index(
                            area,
                            tile_x as usize,
                            (tile_y as usize) / 8,
                        );
                        self.fetcher.state = GetTileDataLow;
                        self.fetcher.step = First;
                    }
                    GetTileDataLow => {
                        let tile_row = self.ly.wrapping_add(self.scy) % 8;
                        let mode = TileDataMode::from_lcdc(self.lcdc);
                        let (low, _) =
                            self.get_tile_data(mode, self.fetcher.current_tile, tile_row);
                        self.fetcher.data_low = low;
                        self.fetcher.state = GetTileDataHigh;
                        self.fetcher.step = First;
                    }
                    GetTileDataHigh => {
                        let tile_row = self.ly.wrapping_add(self.scy) % 8;
                        let mode = TileDataMode::from_lcdc(self.lcdc);
                        let (_, high) =
                            self.get_tile_data(mode, self.fetcher.current_tile, tile_row);
                        self.fetcher.data_high = high;
                        // self.fetcher.push_step();
                        self.fetcher.state = Sleep;
                        self.fetcher.step = First;
                    }
                    Sleep => {
                        self.fetcher.state = Push;
                        self.fetcher.step = First;
                        //Do nothing, this will change in 2 dot
                    }
                    Push => {
                        if self.fetcher.background_fifo.is_empty() {
                            self.fetcher.push_step();
                            self.fetcher.state = GetTile;
                            self.fetcher.step = First;
                            self.fetcher.data_high = 0;
                            self.fetcher.data_low = 0;
                        }
                    }
                }
                // self.fetcher.state = self.fetcher.state.next_state();
                if self.fetcher.state != Push {
                    self.fetcher.step = Step::First;
                }
            }
            self.draw_screen();
            if self.fetcher.x == 160 {
                self.fetcher.x = 0;
                self.fetcher.y = (self.fetcher.y + 1) % 144;
                self.set_mode(PpuMode::HorizontalBlank);
            }
        }

        if self.lx < (Ppu::SCAN_LINE_H) {
            self.lx += 1;
        } else {
            self.lx = 0;
        }

        if self.lx == 0 {
            self.set_ly(self.ly + 1);
            self.mode = PpuMode::OamScan;
        }

        if !(self.ly < 144) {
            self.mode = PpuMode::VerticalBlank;
        }

        if self.ly == 153 && self.lx == 4 {
            //line 153 is only read for 4 dot, and is then set to 0
            //self.lx == 4 is a delay of 4 dot
            self.set_ly(0);
        }
    }

    pub fn take_interrupts(&mut self) -> u8 {
        std::mem::take(&mut self.interrupts)
    }

    //Convert a tile index into the location in ram, with the mode applied
    //The “$8000 method” uses $8000 as its base pointer and uses an unsigned addressing, meaning that tiles 0-127 are in block 0, and tiles 128-255 are in block 1.
    fn index_mode_8000(index: usize) -> usize {
        0x8000 + (index * Tile::BYTE_SIZE)
    }

    //The “$8800 method” uses $9000 as its base pointer and uses a signed addressing, meaning that tiles 0-127 are in block 2, and tiles -128 to -1 are in block 1;
    //or, to put it differently, “$8800 addressing” takes tiles 0-127 from block 2 and tiles 128-255 from block 1.
    fn index_mode_8800(index: usize) -> usize {
        let index = index as u8 as i8 as isize;
        const OFFSET: isize = 0x9000;
        (OFFSET + (index * Tile::BYTE_SIZE as isize)) as usize
    }

    pub fn get_tile(vram: &[u8], index: usize) -> Tile {
        let index = Ppu::index_mode_8800(index) - Ppu::VRAM_INDEX;
        let data = &vram[index..index + Tile::BYTE_SIZE];
        let raw_byte = data
            .try_into()
            .expect("couldn't convert vram to a tile data");
        Tile::new(raw_byte)
    }

    const VRAM_INDEX: usize = 0x8000;

    const TILEDATA_LEN: usize = 0x1800;
    const TILEDATA_RANGE: std::ops::RangeInclusive<usize> =
        (0x8000 - Ppu::VRAM_INDEX)..=(0x97FF - Ppu::VRAM_INDEX);

    pub fn get_tiledata(&self) -> &[u8; Ppu::TILEDATA_LEN] {
        (&self.vram[Ppu::TILEDATA_RANGE])
            .try_into()
            .expect("VRAM should contain tiledata bytes size")
    }

    const TILEMAP_LEN: usize = 0x400;
    const TILEMAP1_RANGE: std::ops::RangeInclusive<usize> =
        (0x9800 - Ppu::VRAM_INDEX)..=(0x9BFF - Ppu::VRAM_INDEX);
    const TILEMAP2_RANGE: std::ops::RangeInclusive<usize> =
        (0x9C00 - Ppu::VRAM_INDEX)..=(0x9FFF - Ppu::VRAM_INDEX);

    pub fn get_tilemaps(&self) -> (Tilemap<'_>, Tilemap<'_>) {
        let t1_data = (&self.vram[Ppu::TILEMAP1_RANGE]).try_into().unwrap();
        let t1 = Tilemap::new(self.get_tiledata(), t1_data);

        let t2_data = (&self.vram[Ppu::TILEMAP2_RANGE]).try_into().unwrap();
        let t2 = Tilemap::new(self.get_tiledata(), t2_data);

        (t1, t2)
    }

    fn tilemap_get_tile_index(&self, area: TileMapArea, x: usize, y: usize) -> u8 {
        const TILEMAP_X: usize = 32;
        const TILEMAP_Y: usize = 32;
        assert!(x < TILEMAP_X && y < TILEMAP_Y, "Tilemap is only 32x32");
        let area = match area {
            TileMapArea::Address9800_9BFF => 0x9800,
            TileMapArea::Address9C00_9FFF => 0x9C00,
        } - Ppu::VRAM_INDEX;
        self.vram[area + (y * TILEMAP_X + x)]
    }

    fn get_tile_data(&self, mode: TileDataMode, tile_index: u8, row: u8) -> (u8, u8) {
        assert!(row < 8, "a tile is only 8 row");
        const TILE_BYTE: usize = 16;
        let tile_address: usize = match mode {
            TileDataMode::Unsigned8000 => 0x8000 + (tile_index as usize) * TILE_BYTE,
            TileDataMode::Signed8800 => {
                (0x9000isize + (tile_index as i8 as isize) * (TILE_BYTE as isize)) as usize
            }
        } - Ppu::VRAM_INDEX;
        let tile_row_address = tile_address + (row as usize) * 2;
        let bytes = &self.vram[tile_row_address..];
        (bytes[0], bytes[1])
    }

    pub fn get_object(&self, index: usize) -> Object {
        assert!(index < 40, "Only 40 object in the Object Attribute Memory");
        let index = index * 4; //an Object is 4 bytes
        Object {
            y_position: self.oam[index],
            x_position: self.oam[index + 1],
            tile_index: self.oam[index + 2],
            attributes: self.oam[index + 3],
        }
    }
}

enum TileMapArea {
    Address9800_9BFF,
    Address9C00_9FFF,
}

impl TileMapArea {
    pub fn from_lcdc(lcdc: u8) -> TileMapArea {
        if lcdc & Ppu::LCDC_FLAG_BACKGROUND_TILEMAP_AREA == 0 {
            TileMapArea::Address9800_9BFF
        } else {
            TileMapArea::Address9C00_9FFF
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TileDataMode {
    Unsigned8000, // LCDC.4 = 1
    Signed8800,   // LCDC.4 = 0
}

impl TileDataMode {
    pub fn from_lcdc(lcdc: u8) -> TileDataMode {
        if lcdc & Ppu::LCDC_FLAG_BACKGROUND_WINDOW_TILE_DATA_AREA == 0 {
            TileDataMode::Signed8800
        } else {
            TileDataMode::Unsigned8000
        }
    }
}

pub struct Dma {
    start_delay: bool,
    is_working: bool,
    start_address: u16,
    new_start_address: u16,
    index: u8,
}

impl Dma {
    fn new() -> Dma {
        Dma {
            start_delay: false,
            is_working: false,
            start_address: 0xFFFF,
            index: 0,
            new_start_address: 0xFFFF,
        }
    }

    //If the dma is currently in work, this return Some(address to copy, oam index)
    //if it's not in work it returns None
    //a complete dma copy should take 160 m_cycles for the 160 bytes in OAM
    pub fn cycle_m(&mut self) -> Option<(u16, usize)> {
        //copy bytes each cycle
        if self.is_working {
            if (self.index as usize) < Ppu::OAM_SIZE {
                let info = Some((self.start_address + self.index as u16, self.index as usize));
                self.index += 1;
                return info;
            } else {
                self.is_working = false;
                return None;
            }
        }

        //condition is after dma is_working only start the work in the next cycle
        if self.start_delay {
            self.start_delay = false;
            self.is_working = true;
            self.start_address = self.new_start_address;
            self.index = 0;
        }
        None
    }

    //This start the dma in the next cycle when writing to bus 0xFF46
    //writing the value 0x42 will start the dma at the adress 0x4200
    fn start_dma(&mut self, value: u8) {
        self.start_delay = true;
        self.new_start_address = (value as u16) << 8;
    }

    //get the last value written start_dma, it's called when reading bus 0xFF46
    fn read_dma(&self) -> u8 {
        (self.new_start_address >> 8) as u8
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Object {
    pub y_position: u8,
    pub x_position: u8,
    pub tile_index: u8,
    pub attributes: u8,
}

impl Object {
    //Flags
    pub const PRIOTITY: u8 = 1 << 7;
    pub const FLIP_Y: u8 = 1 << 6;
    pub const FLIP_X: u8 = 1 << 5;
    pub const DMG_PALETTE: u8 = 1 << 4;
    pub const BANK: u8 = 1 << 3;

    pub fn get_cgb_pallette(&self) -> u8 {
        const CGB_PALETTE_MASK: u8 = 0b111;
        self.attributes & CGB_PALETTE_MASK
    }
}

#[derive(Debug)]
pub struct Frame {
    pixels: [u16; Frame::SIZE_X * Frame::SIZE_Y],
}

impl Frame {
    pub const SIZE_X: usize = 160;
    pub const SIZE_Y: usize = 144;
    pub const SIZE: usize = Frame::SIZE_X * Frame::SIZE_Y;

    pub fn new() -> Frame {
        Frame {
            pixels: [0; Frame::SIZE],
        }
    }

    pub fn set_pixels(&mut self, x: usize, y: usize, value: u16) {
        assert!(
            x < Frame::SIZE_X,
            "setting pixel with x out of bound(frame x limit: {}).",
            Frame::SIZE_X
        );
        assert!(
            y < Frame::SIZE_Y,
            "setting pixel with y out of bound(frame y limit: {}).",
            Frame::SIZE_Y
        );
        self.pixels[y * Frame::SIZE_X + x] = value;
    }

    pub fn get_raw(&self) -> &[u8] {
        unsafe {
            let (prefix, real, suffix) = self.pixels.align_to::<u8>();
            assert!(prefix.len() == 0);
            assert!(suffix.len() == 0);
            real
        }
    }
}

#[derive(Debug)]
pub struct Tile {
    pixels: [u8; 64],
}

impl Tile {
    const BYTE_SIZE: usize = 16;

    const PIXEL_SIZE_X: usize = 8;
    const PIXEL_SIZE_Y: usize = 8;
    const PIXEL_COUNT: usize = Tile::PIXEL_SIZE_X * Tile::PIXEL_SIZE_Y;

    fn decode_row(low: u8, high: u8) -> [u8; 8] {
        let mut pixels = [0u8; 8];
        let mut byte_0 = low;
        let mut byte_1 = high;
        byte_0 = byte_0.reverse_bits();
        byte_1 = byte_1.reverse_bits();
        for shift in 0..8 {
            let palette_index = ((byte_1 & 1) << 1) | (byte_0 & 1);
            pixels[shift] = palette_index;
            byte_0 >>= 1;
            byte_1 >>= 1;
        }
        pixels
    }

    fn decode(raw: &[u8; Tile::BYTE_SIZE]) -> [u8; 64] {
        let mut pixels = [0u8; 64];
        for i in 0..Tile::BYTE_SIZE / 2 {
            let mut byte_0 = raw[i * 2];
            let mut byte_1 = raw[i * 2 + 1];
            byte_0 = byte_0.reverse_bits();
            byte_1 = byte_1.reverse_bits();
            for shift in 0..8 {
                let palette_index = (byte_0 & 0b1) + (byte_1 & 0b1);
                pixels[i * 8 + shift] = palette_index;
                byte_0 >>= 1;
                byte_1 >>= 1;
            }
        }
        pixels
    }

    pub fn new(raw: &[u8; Tile::BYTE_SIZE]) -> Tile {
        Tile {
            pixels: Tile::decode(raw),
        }
    }
}

impl std::fmt::Display for Tile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for y in 0..Tile::PIXEL_SIZE_Y {
            for x in 0..Tile::PIXEL_SIZE_X {
                let b = self.pixels[y * Tile::PIXEL_SIZE_X + x];
                //.:-=+*#%@
                match b & 0b11 {
                    0 => f.write_char(' ')?,
                    1 => f.write_char('.')?,
                    2 => f.write_char('*')?,
                    3 => f.write_char('@')?,
                    _ => unreachable!(),
                };
                f.write_char(' ')?;
            }
            f.write_char('\n')?;
        }
        f.write_char('\n')
    }
}

// struct TileData<'a> {
//     tile_data: &'a [u8; Ppu::TILEDATA_LEN],
// }

// impl TileData<'_> {
//     const BYTE_LENGTH: usize = 0x1800;

//     fn get_tile_raw_index(&self, index: usize) -> Tile {
//         assert!(
//             index < 384,
//             "Only 384 addressable Tile in this vram tile data"
//         );
//         let index = index * Tile::BYTE_SIZE;
//         let tile = &self.tile_data[index..index + Tile::BYTE_SIZE]
//             .try_into()
//             .expect("Tile should be 16 bytes");
//         Tile::new(tile)
//     }

//     fn get_tile(&self, index: u8) -> (Tile, Tile) {
//         let addressing_8000 = index as usize;
//         const TILE_OFFSET_8800: isize = (0x800 / Tile::BYTE_SIZE) as isize;
//         let addressing_8800 = (TILE_OFFSET_8800 + index as i8 as isize) as usize;
//         (
//             self.get_tile_raw_index(addressing_8000),
//             self.get_tile_raw_index(addressing_8800),
//         )
//     }

//     fn get_tile(&self, index: u8) -> (Tile, Tile) {
//         let addressing_8000 = index as usize;
//         const TILE_OFFSET_8800: isize = (0x800 / Tile::BYTE_SIZE) as isize;
//         let addressing_8800 = (TILE_OFFSET_8800 + index as i8 as isize) as usize;
//         (
//             self.get_tile_raw_index(addressing_8000),
//             self.get_tile_raw_index(addressing_8800),
//         )
//     }

//There is two way to address/index the tile data:
//mode 8000: index from the beginning(0x8000) of the tile data with a u8 (index from 8000-8FFF)
//mode 8800: index from 0x9000 of the tile data with a signed i8 (index from 8800-8FFF)
//return the result of (mode 8000, mode 8800)
//     fn get_data(&self, index: u8) -> (u8, u8) {
//         let addressing_8000 = index as usize;
//         const TILE_OFFSET_8800: isize = (0x800 / Tile::BYTE_SIZE) as isize;
//         let addressing_8800 = TILE_OFFSET_8800 + index as i8 as isize;
//         const TEST: i8 = -127i8;
//         (self.get_t, self.get_tile_raw_index(index))
//     }
// }

pub struct Tilemap<'a> {
    tile_data: &'a [u8; Ppu::TILEDATA_LEN], //contain the actual pixel value of each pixels
    tile_map: &'a [u8; Ppu::TILEMAP_LEN],   //32*32 map of index into tile data
}

impl<'a> Tilemap<'a> {
    const X: usize = 32;
    const Y: usize = 32;
    pub fn new(tile_data: &'a [u8; Ppu::TILEDATA_LEN], tile_map: &'a [u8; 1024]) -> Tilemap<'a> {
        Tilemap {
            tile_data,
            tile_map,
        }
    }

    pub fn get_tile_index(&self, x: u8, y: u8) -> u8 {
        self.tile_map[(y as usize) * Tilemap::X + (x as usize)]
    }

    pub fn get_tile(&self, x: u8, y: u8) -> Tile {
        let tile_index = self.get_tile_index(x, y);
        Ppu::get_tile(self.tile_data, tile_index as usize)
    }
}

impl std::fmt::Display for Tilemap<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = String::new();
        for map_y in 0..32 {
            for tile_y in 0..8 {
                for map_x in 0..32 {
                    // let current = self.tile_map[map_y * 32 + map_x];
                    let current = self.get_tile(map_x, map_y);
                    for tile_x in 0..8 {
                        let pixel = current.pixels[tile_y * 8 + tile_x];
                        let c = match pixel & 0b11 {
                            0 => ' ',
                            1 => '░',
                            2 => '▒',
                            3 => '█',
                            _ => unreachable!(),
                        };
                        s.push(c);
                        s.push(c);
                    }
                }
                s.push('\n');
            }
        }

        f.write_str(&s)
    }
}

pub fn frame_linear_color() -> Frame {
    let mut frame = Frame::new();
    for y in 0..Frame::SIZE_Y {
        for x in 0..Frame::SIZE_X {
            let r = x as f32 / Frame::SIZE_X as f32;
            let g = y as f32 / Frame::SIZE_Y as f32;
            let b = f32::sqrt(x as f32 * y as f32)
                / f32::sqrt(Frame::SIZE_X as f32 * Frame::SIZE_Y as f32);
            let rgb = Pixel::rgb16(r, g, b);
            frame.set_pixels(x, y, rgb);
        }
    }
    frame
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn test_indexing_8000() {
        for index in 0..256 {
            let index_real = Ppu::index_mode_8000(index);
            assert_eq!(index_real, 0x8000 + (index * Tile::BYTE_SIZE));
        }
    }

    #[test]
    fn test_indexing_8800() {
        for index in 0..256 {
            let index_real = Ppu::index_mode_8800(index);
            let index = index as u8 as i8;
            let correct = (0x9000 + (index as isize * Tile::BYTE_SIZE as isize)) as usize;
            println!("{index_real:#X}, {correct:#X}");
            assert_eq!(index_real, correct)
        }
    }

    #[test]
    fn test_stat_line() {
        let mut ppu = Ppu::new();
        const STAT_IS_LYC: u8 = 1 << 2;
        ppu.stat_write(Ppu::STAT_FLAG_LYC);
        ppu.set_lyc(2);
        while ppu.ly != 2 {
            assert!(ppu.stat_read() & STAT_IS_LYC == 0);
            ppu.cycle_t();
        }
        assert!(ppu.stat_read() & Ppu::STAT_FLAG_LYC != 0);
    }
}
