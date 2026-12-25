//! Boards: a plate with its mounting holes, and what stands on it, each
//! said in a table by where it is from the board's lower left corner.
//! Microcontrollers, single-board computers, flight controllers, motor
//! drivers, converters, receivers and sensors are all of this form.

use workpiece_core::math::{Point2, Point3};

use super::kit::{BLACK, BLUE, GREEN, GREY, Kit, RED, Ring, STEEL, Stuff, WHITE};

/// The way something at a board's edge faces.
#[derive(Debug, Clone, Copy)]
pub enum Way {
    /// To the right.
    E,
    /// Up the board.
    N,
    /// To the left.
    W,
    /// Down the board.
    S,
    /// Straight up from it.
    Up,
}

impl Way {
    fn out(self) -> Point3 {
        match self {
            Way::E => Point3::X,
            Way::N => Point3::Y,
            Way::W => -Point3::X,
            Way::S => -Point3::Y,
            Way::Up => Point3::Z,
        }
    }
}

use Way::{E, N, S, Up, W};

/// Which way a row runs on a board.
#[derive(Debug, Clone, Copy)]
pub enum Row {
    /// To the right.
    Right,
    /// To the left.
    Left,
    /// Up the board.
    Upward,
    /// Down the board.
    Downward,
}

use Row::{Downward, Left, Right, Upward};

impl Row {
    fn x(self) -> Point3 {
        match self {
            Right => Point3::X,
            Left => -Point3::X,
            Upward => Point3::Y,
            Downward => -Point3::Y,
        }
    }
}

/// Something on a board, by where its middle is.
#[derive(Debug, Clone, Copy)]
pub enum On {
    /// A chip: where, and its size.
    Chip([f64; 2], [f64; 3]),
    /// A block of another stuff.
    Block([f64; 2], [f64; 3], Stuff),
    /// Something round: where, how wide, how high.
    Round([f64; 2], f64, f64, Stuff),
    /// A pin header, male: its port's name, where, which way its pins
    /// run, them, and in how many rows.
    Pins(&'static str, [f64; 2], Row, &'static str, usize),
    /// A male pin header on the underside, one row.
    Below(&'static str, [f64; 2], Row, &'static str),
    /// A male pin header at an edge, its pins bent to stick out over it:
    /// its port's name, where, the way they stick out, which way its pins
    /// run, them.
    Angled(&'static str, [f64; 2], Way, Row, &'static str),
    /// A header of sockets.
    Sockets(&'static str, [f64; 2], Row, &'static str, usize),
    /// Holes or pads to solder to, 2.54 apart unless said: its port's
    /// name, where, which way they run, the step, the way a wire leaves,
    /// and the pins.
    Pads(&'static str, [f64; 2], Row, f64, Way, &'static str),
    /// A connector at an edge: its port's name, the middle of its mouth,
    /// the way it faces, its size (along the edge, back from its mouth,
    /// high), the connector and its pins.
    Plug(
        &'static str,
        [f64; 2],
        Way,
        [f64; 3],
        Stuff,
        &'static str,
        &'static str,
    ),
    /// A screw terminal: its port's name, the middle of its mouth, the
    /// way it faces, the pitch, the pins.
    Screws(&'static str, [f64; 2], Way, f64, &'static str),
}

use On::{Angled, Below, Block, Chip, Pads, Pins, Plug, Round, Screws, Sockets};

/// A board.
#[derive(Debug)]
pub struct Board {
    /// What it is called.
    pub size: &'static str,
    /// How large it is, and how thick.
    pub across: [f64; 3],
    /// The radius of its corners.
    pub corner: f64,
    /// Its colour.
    pub stuff: Stuff,
    /// Its mounting holes, and how wide they are.
    pub holes: (&'static [[f64; 2]], f64),
    /// What is on it.
    pub on: &'static [On],
}

/// Solder resist, green.
const PCB_GREEN: Stuff = ("ABS", [28, 104, 62]);
/// Solder resist, blue.
const PCB_BLUE: Stuff = ("ABS", [22, 62, 138]);
/// Solder resist, black.
const PCB_BLACK: Stuff = ("ABS, black", [30, 32, 36]);
/// Solder resist, red.
const PCB_RED: Stuff = ("ABS", [150, 32, 34]);
/// Solder resist, purple.
const PCB_PURPLE: Stuff = ("ABS", [82, 40, 118]);
/// The teal of Arduino's boards.
const PCB_TEAL: Stuff = ("ABS", [0, 110, 122]);

/// Puts `board` together, its underside on the xy plane, its middle at
/// the origin.
pub fn build(kit: &mut Kit, board: &Board) -> anyhow::Result<()> {
    let half = Point2::new(board.across[0], board.across[1]) / 2.0;
    let thick = board.across[2];
    let at = |p: [f64; 2]| (Point2::from_array(p) - half).to_array();
    let holes: Vec<[f64; 2]> = board.holes.0.iter().map(|h| at(*h)).collect();
    let rings: Vec<Ring> = holes
        .iter()
        .map(|h| Ring::Circle(*h, board.holes.1 / 2.0))
        .collect();
    kit.plate(
        "board",
        Ring::Rect([0.0; 2], [board.across[0], board.across[1]], board.corner),
        &rings,
        (0.0, thick),
        board.stuff,
    )?;
    kit.holes(&holes, thick);
    for on in board.on {
        match *on {
            Chip(p, size) => {
                let [x, y] = at(p);
                kit.block("chip", [x, y, thick], size, BLACK)?;
            }
            Block(p, size, stuff) => {
                let [x, y] = at(p);
                kit.block("block", [x, y, thick], size, stuff)?;
            }
            Round(p, across, high, stuff) => {
                kit.plate(
                    "round",
                    Ring::Circle(at(p), across / 2.0),
                    &[],
                    (thick, thick + high),
                    stuff,
                )?;
            }
            Pins(name, p, row, pins, rows) => {
                let [x, y] = at(p);
                kit.header(name, [x, y, thick], Point3::Z, row.x(), pins, rows, false)?;
            }
            Below(name, p, row, pins) => {
                let [x, y] = at(p);
                kit.header(name, [x, y, 0.0], -Point3::Z, row.x(), pins, 1, false)?;
            }
            Angled(name, p, way, row, pins) => {
                let [x, y] = at(p);
                let z = thick + 1.27;
                kit.header(name, [x, y, z], way.out(), row.x(), pins, 1, false)?;
            }
            Sockets(name, p, row, pins, rows) => {
                let [x, y] = at(p);
                kit.header(name, [x, y, thick], Point3::Z, row.x(), pins, rows, true)?;
            }
            Pads(name, p, row, step, way, pins) => {
                kit.pads(name, at(p), thick, (row.x(), step), way.out(), pins)?;
            }
            Plug(name, p, way, size, stuff, connector, pins) => {
                kit.socket(name, at(p), thick, way.out(), size, stuff, connector, pins)?;
            }
            Screws(name, p, way, pitch, pins) => {
                kit.terminal(name, at(p), thick, way.out(), pitch, pins, GREEN)?;
            }
        }
    }
    Ok(())
}

/// The pins of a USB connector that powers a board.
const USB_IN: &str = "VBUS 5V in, D-, D+, GND";
/// The pins of a USB connector that powers what is plugged in.
const USB_OUT: &str = "VBUS 5V out, D-, D+, GND";
/// The pins of an HDMI connector: those a harness is concerned with.
const HDMI: &str = "HDMI";
const USB_B: [f64; 3] = [12.0, 16.0, 10.9];
const USB_C: [f64; 3] = [8.94, 7.3, 3.2];
const USB_MICRO: [f64; 3] = [7.5, 5.6, 2.7];
const USB_MINI: [f64; 3] = [7.7, 9.2, 3.9];

/// The 40 pins of a Raspberry Pi, pin 1 first, the odd ones in the row
/// towards the middle of the board.
const GPIO: &str = "3V3 out, 5V, GPIO2 SDA, 5V, GPIO3 SCL, GND, GPIO4, GPIO14 TX, GND, GPIO15 RX, \
GPIO17, GPIO18, GPIO27, GND, GPIO22, GPIO23, 3V3 out, GPIO24, GPIO10 MOSI, GND, GPIO9 MISO, GPIO25, \
GPIO11 SCLK, GPIO8, GND, GPIO7, GPIO0, GPIO1, GPIO5, GND, GPIO6, GPIO12, GPIO13, GND, GPIO19, \
GPIO16, GPIO26, GPIO20, GND, GPIO21";

/// The left row of a Raspberry Pi Pico, from its USB connector down.
const PICO_LEFT: &str = "GP0, GP1, GND, GP2, GP3, GP4, GP5, GND, GP6, GP7, GP8, GP9, GND, GP10, \
GP11, GP12, GP13, GND, GP14, GP15";
/// Its right row, from the USB connector down.
const PICO_RIGHT: &str = "VBUS 5V out, VSYS 1.8-5.5V in, GND, EN, 3V3 out, VREF, GP28, AGND, GP27, \
GP26, RUN, GP22, GND, GP21, GP20, GP19, GP18, GND, GP17, GP16";

/// Microcontroller boards and single-board computers. The outlines, the
/// holes and the connectors of the Raspberry Pis are their mechanical
/// drawings', of the Uno, the Mega and the Pico their published
/// drawings'; of the others the outline and the pins are the makers',
/// the rest typical.
pub const CONTROLLERS: &[Board] = &[
    Board {
        size: "Arduino Uno",
        across: [68.58, 53.34, 1.6],
        corner: 1.0,
        stuff: PCB_TEAL,
        holes: (
            &[[13.97, 2.54], [15.24, 50.8], [66.04, 7.62], [66.04, 35.56]],
            3.2,
        ),
        on: &[
            Plug("usb", [-6.2, 38.1], W, USB_B, STEEL, "USB-B female", USB_IN),
            Plug(
                "power jack",
                [-1.8, 7.62],
                W,
                [9.0, 13.2, 10.9],
                BLACK,
                "Barrel 5.5 x 2.1 female",
                "VIN 7-12V in, GND",
            ),
            Sockets(
                "digital low",
                [54.61, 50.8],
                Left,
                "D7, D6, D5, D4, D3, D2, D1 TX, D0 RX",
                1,
            ),
            Sockets(
                "digital high",
                [30.226, 50.8],
                Left,
                "D8, D9, D10, D11 MOSI, D12 MISO, D13 SCK, GND, AREF, SDA, SCL",
                1,
            ),
            Sockets(
                "power",
                [36.83, 2.54],
                Right,
                "NC, IOREF, RESET, 3V3 out, 5V out, GND, GND, VIN 7-12V in",
                1,
            ),
            Sockets(
                "analog",
                [57.15, 2.54],
                Right,
                "A0, A1, A2, A3, A4 SDA, A5 SCL",
                1,
            ),
            Chip([46.0, 16.0], [35.6, 7.5, 4.0]),
            Round([18.0, 14.0], 6.3, 5.5, STEEL),
        ],
    },
    Board {
        size: "Arduino Mega 2560",
        across: [101.6, 53.34, 1.6],
        corner: 1.0,
        stuff: PCB_TEAL,
        holes: (
            &[
                [13.97, 2.54],
                [15.24, 50.8],
                [66.04, 7.62],
                [66.04, 35.56],
                [90.17, 50.8],
                [96.52, 2.54],
            ],
            3.2,
        ),
        on: &[
            Plug("usb", [-6.2, 38.1], W, USB_B, STEEL, "USB-B female", USB_IN),
            Plug(
                "power jack",
                [-1.8, 7.62],
                W,
                [9.0, 13.2, 10.9],
                BLACK,
                "Barrel 5.5 x 2.1 female",
                "VIN 7-12V in, GND",
            ),
            Sockets(
                "digital low",
                [54.61, 50.8],
                Left,
                "D7, D6, D5, D4, D3, D2, D1 TX, D0 RX",
                1,
            ),
            Sockets(
                "digital high",
                [30.226, 50.8],
                Left,
                "D8, D9, D10, D11, D12, D13, GND, AREF, SDA, SCL",
                1,
            ),
            Sockets(
                "serial",
                [77.47, 50.8],
                Right,
                "D14 TX, D15 RX, D16 TX, D17 RX, D18 TX, D19 RX, D20 SDA, D21 SCL",
                1,
            ),
            Sockets(
                "power",
                [36.83, 2.54],
                Right,
                "NC, IOREF, RESET, 3V3 out, 5V out, GND, GND, VIN 7-12V in",
                1,
            ),
            Sockets(
                "analog low",
                [59.69, 2.54],
                Right,
                "A0, A1, A2, A3, A4, A5, A6, A7",
                1,
            ),
            Sockets(
                "analog high",
                [82.55, 2.54],
                Right,
                "A8, A9, A10, A11, A12, A13, A14, A15",
                1,
            ),
            Sockets(
                "digital block",
                [95.25, 27.94],
                Upward,
                "GND, GND, D53, D52, D51, D50, D49, D48, D47, D46, D45, D44, D43, D42, D41, D40, \
                 D39, D38, D37, D36, D35, D34, D33, D32, D31, D30, D29, D28, D27, D26, D25, D24, \
                 D23, D22, 5V out, 5V out",
                2,
            ),
            Chip([52.0, 25.0], [14.0, 14.0, 1.2]),
        ],
    },
    // (45 × 18 as Arduino gives it; its holes are typical.)
    Board {
        size: "Arduino Nano",
        across: [45.0, 18.0, 1.6],
        corner: 0.5,
        stuff: PCB_BLUE,
        holes: (&[[1.6, 1.6], [1.6, 16.4], [43.4, 1.6], [43.4, 16.4]], 1.7),
        on: &[
            Plug(
                "usb",
                [-1.4, 9.0],
                W,
                USB_MINI,
                STEEL,
                "Mini-USB female",
                USB_IN,
            ),
            Pads(
                "digital",
                [22.5, 1.4],
                Left,
                2.54,
                Up,
                "D1 TX, D0 RX, RESET, GND, D2, D3, D4, D5, D6, D7, D8, D9, D10, D11, D12",
            ),
            Pads(
                "analog",
                [22.5, 16.6],
                Left,
                2.54,
                Up,
                "VIN 7-12V in, GND, RESET, 5V out, A7, A6, A5 SCL, A4 SDA, A3, A2, A1, A0, AREF, 3V3 out, D13",
            ),
            Chip([24.0, 9.0], [7.0, 7.0, 1.0]),
        ],
    },
    Board {
        size: "Arduino Pro Mini",
        across: [33.0, 18.0, 1.6],
        corner: 0.3,
        stuff: PCB_BLUE,
        holes: (&[], 1.0),
        on: &[
            Pads(
                "left",
                [15.5, 1.4],
                Right,
                2.54,
                Up,
                "TX, RX, RESET, GND, D2, D3, D4, D5, D6, D7, D8, D9",
            ),
            Pads(
                "right",
                [15.5, 16.6],
                Right,
                2.54,
                Up,
                "RAW 5-12V in, GND, RESET, VCC, A3, A2, A1, A0, D13, D12, D11, D10",
            ),
            Pads(
                "programming",
                [1.4, 9.0],
                Upward,
                2.54,
                Up,
                "DTR, TX, RX, VCC, GND, GND",
            ),
            Chip([16.0, 9.0], [7.0, 7.0, 1.0]),
        ],
    },
    Board {
        size: "Raspberry Pi 5",
        across: [85.0, 56.0, 1.4],
        corner: 3.0,
        stuff: PCB_GREEN,
        holes: (&[[3.5, 3.5], [61.5, 3.5], [3.5, 52.5], [61.5, 52.5]], 2.7),
        on: &[
            Pins("gpio", [32.5, 52.5], Right, GPIO, 2),
            Plug(
                "power",
                [11.2, -1.0],
                S,
                USB_C,
                STEEL,
                "USB-C female",
                "VBUS 5V in, D-, D+, GND",
            ),
            Plug(
                "hdmi 0",
                [25.8, -1.5],
                S,
                [6.5, 8.0, 3.4],
                STEEL,
                "Micro-HDMI female",
                HDMI,
            ),
            Plug(
                "hdmi 1",
                [39.2, -1.5],
                S,
                [6.5, 8.0, 3.4],
                STEEL,
                "Micro-HDMI female",
                HDMI,
            ),
            Plug(
                "ethernet",
                [88.0, 10.2],
                E,
                [16.0, 21.3, 13.5],
                STEEL,
                "RJ45 female",
                "Ethernet",
            ),
            Plug(
                "usb 3",
                [88.0, 29.1],
                E,
                [13.1, 17.4, 16.0],
                STEEL,
                "USB-A female",
                USB_OUT,
            ),
            Plug(
                "usb 2",
                [88.0, 47.0],
                E,
                [13.1, 17.4, 16.0],
                STEEL,
                "USB-A female",
                USB_OUT,
            ),
            Plug(
                "camera 0",
                [49.0, 8.0],
                Up,
                [2.6, 16.0, 4.4],
                BLACK,
                "FFC 22-pin female",
                "MIPI",
            ),
            Plug(
                "camera 1",
                [55.4, 8.0],
                Up,
                [2.6, 16.0, 4.4],
                BLACK,
                "FFC 22-pin female",
                "MIPI",
            ),
            Block([33.0, 23.0], [17.0, 17.0, 2.2], STEEL),
            Chip([33.0, 39.0], [14.5, 10.0, 1.0]),
        ],
    },
    Board {
        size: "Raspberry Pi 4 B",
        across: [85.0, 56.0, 1.4],
        corner: 3.0,
        stuff: PCB_GREEN,
        holes: (&[[3.5, 3.5], [61.5, 3.5], [3.5, 52.5], [61.5, 52.5]], 2.7),
        on: &[
            Pins("gpio", [32.5, 52.5], Right, GPIO, 2),
            Plug(
                "power",
                [11.2, -1.3],
                S,
                USB_C,
                STEEL,
                "USB-C female",
                "VBUS 5V in, D-, D+, GND",
            ),
            Plug(
                "hdmi 0",
                [26.0, -1.5],
                S,
                [6.5, 8.0, 3.0],
                STEEL,
                "Micro-HDMI female",
                HDMI,
            ),
            Plug(
                "hdmi 1",
                [39.5, -1.5],
                S,
                [6.5, 8.0, 3.0],
                STEEL,
                "Micro-HDMI female",
                HDMI,
            ),
            Plug(
                "usb 2",
                [88.0, 9.0],
                E,
                [13.1, 17.4, 16.0],
                STEEL,
                "USB-A female",
                USB_OUT,
            ),
            Plug(
                "usb 3",
                [88.0, 27.0],
                E,
                [13.1, 17.4, 16.0],
                STEEL,
                "USB-A female",
                USB_OUT,
            ),
            Plug(
                "ethernet",
                [88.0, 45.75],
                E,
                [16.0, 21.3, 13.5],
                STEEL,
                "RJ45 female",
                "Ethernet",
            ),
            Plug(
                "camera",
                [46.5, 11.5],
                Up,
                [2.6, 22.0, 5.5],
                BLACK,
                "FFC 15-pin female",
                "MIPI",
            ),
            Block([29.25, 32.5], [15.0, 15.0, 2.4], STEEL),
            Chip([45.0, 32.5], [11.5, 15.0, 1.0]),
        ],
    },
    Board {
        size: "Raspberry Pi Zero 2 W",
        across: [65.0, 30.0, 1.4],
        corner: 3.0,
        stuff: PCB_GREEN,
        holes: (&[[3.5, 3.5], [61.5, 3.5], [3.5, 26.5], [61.5, 26.5]], 2.7),
        on: &[
            Pins("gpio", [32.5, 26.5], Right, GPIO, 2),
            Plug(
                "hdmi",
                [12.4, -0.6],
                S,
                [11.2, 7.5, 3.3],
                STEEL,
                "HDMI female",
                HDMI,
            ),
            Plug(
                "usb",
                [41.4, -0.9],
                S,
                USB_MICRO,
                STEEL,
                "Micro-USB female",
                USB_OUT,
            ),
            Plug(
                "power",
                [54.0, -0.9],
                S,
                USB_MICRO,
                STEEL,
                "Micro-USB female",
                USB_IN,
            ),
            Chip([26.5, 14.0], [15.0, 15.0, 1.2]),
        ],
    },
    // (The Pico's datasheet: 51 × 21, its holes 2.1 at 47 × 11.4, its
    // USB connector 1.3 out over the edge.)
    Board {
        size: "Raspberry Pi Pico",
        across: [51.0, 21.0, 1.0],
        corner: 0.5,
        stuff: PCB_GREEN,
        holes: (&[[2.0, 4.8], [2.0, 16.2], [49.0, 4.8], [49.0, 16.2]], 2.1),
        on: &[
            Plug(
                "usb",
                [-1.3, 10.5],
                W,
                USB_MICRO,
                STEEL,
                "Micro-USB female",
                USB_IN,
            ),
            Pads("left", [25.5, 1.61], Right, 2.54, Up, PICO_LEFT),
            Pads("right", [25.5, 19.39], Right, 2.54, Up, PICO_RIGHT),
            Chip([26.0, 10.5], [7.0, 7.0, 0.9]),
        ],
    },
    Board {
        size: "ESP32 DevKit 38-pin",
        across: [54.4, 27.9, 1.6],
        corner: 0.5,
        stuff: PCB_BLACK,
        holes: (&[], 3.0),
        on: &[
            Plug(
                "usb",
                [-0.8, 13.95],
                W,
                USB_MICRO,
                STEEL,
                "Micro-USB female",
                USB_IN,
            ),
            Pads(
                "left",
                [26.0, 1.27],
                Left,
                2.54,
                Up,
                "3V3 out, EN, IO36, IO39, IO34, IO35, IO32, IO33, IO25, IO26, IO27, IO14, IO12, GND, IO13, \
                 IO9, IO10, IO11, 5V in",
            ),
            Pads(
                "right",
                [26.0, 26.63],
                Left,
                2.54,
                Up,
                "GND, IO23, IO22 SCL, IO1 TX, IO3 RX, IO21 SDA, GND, IO19, IO18, IO5, IO17, IO16, IO4, IO0, IO2, \
                 IO15, IO8, IO7, IO6",
            ),
            Block([41.0, 13.95], [18.0, 16.0, 3.1], STEEL),
        ],
    },
    Board {
        size: "ESP32-CAM",
        across: [40.5, 27.0, 1.6],
        corner: 0.5,
        stuff: PCB_BLACK,
        holes: (&[], 3.0),
        on: &[
            Pads(
                "left",
                [10.5, 2.1],
                Right,
                2.54,
                Up,
                "5V in, GND, IO12, IO13, IO15, IO14, IO2, IO4",
            ),
            Pads(
                "right",
                [10.5, 24.9],
                Right,
                2.54,
                Up,
                "3V3 out, IO16, IO0, GND, VCC, IO3 RX, IO1 TX, GND",
            ),
            Block([12.0, 13.5], [8.5, 8.5, 5.5], BLACK),
            Round([33.0, 6.0], 5.0, 1.5, WHITE),
        ],
    },
    Board {
        size: "ESP8266 NodeMCU",
        across: [48.0, 26.0, 1.6],
        corner: 2.0,
        stuff: PCB_BLACK,
        holes: (&[[2.5, 2.5], [2.5, 23.5], [45.5, 2.5], [45.5, 23.5]], 3.0),
        on: &[
            Plug(
                "usb",
                [-0.8, 13.0],
                W,
                USB_MICRO,
                STEEL,
                "Micro-USB female",
                USB_IN,
            ),
            Pads(
                "left",
                [24.0, 1.4],
                Left,
                2.54,
                Up,
                "A0, RSV, RSV, SD3, SD2, SD1, CMD, SD0, CLK, GND, 3V3 out, EN, RST, GND, VIN 5-10V in",
            ),
            Pads(
                "right",
                [24.0, 24.6],
                Left,
                2.54,
                Up,
                "D0, D1 SCL, D2 SDA, D3, D4, 3V3 out, GND, D5, D6, D7, D8, RX, TX, GND, 3V3 out",
            ),
            Block([35.0, 13.0], [15.0, 12.0, 3.0], STEEL),
        ],
    },
    Board {
        size: "BBC micro:bit",
        across: [52.0, 42.0, 1.6],
        corner: 3.0,
        stuff: PCB_BLACK,
        holes: (&[], 4.0),
        on: &[
            Plug(
                "usb",
                [26.0, 42.4],
                N,
                USB_MICRO,
                STEEL,
                "Micro-USB female",
                USB_IN,
            ),
            Plug(
                "battery",
                [40.0, 42.0],
                N,
                [7.9, 7.6, 4.8],
                WHITE,
                "JST-PH 2-pin male",
                "GND, V+ 2-3.3V in",
            ),
            Pads(
                "edge",
                [26.0, 3.0],
                Right,
                9.5,
                S,
                "P0, P1, P2, 3V out, GND",
            ),
            Block([6.0, 21.0], [6.0, 6.0, 3.5], BLACK),
            Block([46.0, 21.0], [6.0, 6.0, 3.5], BLACK),
            Block([26.0, 23.0], [18.0, 18.0, 0.6], RED),
        ],
    },
    Board {
        size: "Teensy 4.0",
        across: [35.56, 17.78, 1.6],
        corner: 0.3,
        stuff: PCB_GREEN,
        holes: (&[], 1.0),
        on: &[
            Plug(
                "usb",
                [-0.8, 8.89],
                W,
                USB_MICRO,
                STEEL,
                "Micro-USB female",
                USB_IN,
            ),
            Pads(
                "left",
                [17.78, 1.27],
                Right,
                2.54,
                Up,
                "GND, D0 RX, D1 TX, D2, D3, D4, D5, D6, D7, D8, D9, D10, D11, D12",
            ),
            Pads(
                "right",
                [17.78, 16.51],
                Right,
                2.54,
                Up,
                "VIN 3.6-5.5V in, GND, 3V3 out, D23, D22, D21, D20, D19 SCL, D18 SDA, D17, D16, D15, D14, D13",
            ),
            Chip([18.0, 8.89], [10.0, 10.0, 1.2]),
        ],
    },
    Board {
        size: "STM32 Blue Pill",
        across: [53.0, 22.5, 1.6],
        corner: 0.3,
        stuff: PCB_BLUE,
        holes: (&[], 1.0),
        on: &[
            Plug(
                "usb",
                [-0.8, 11.25],
                W,
                USB_MICRO,
                STEEL,
                "Micro-USB female",
                USB_IN,
            ),
            Pads(
                "left",
                [26.5, 3.63],
                Right,
                2.54,
                Up,
                "PB12, PB13, PB14, PB15, PA8, PA9 TX, PA10 RX, PA11, PA12, PA15, PB3, PB4, PB5, PB6 SCL, \
                 PB7 SDA, PB8, PB9, 5V out, GND, 3V3 out",
            ),
            Pads(
                "right",
                [26.5, 18.87],
                Right,
                2.54,
                Up,
                "GND, GND, 3V3 out, RESET, PB11, PB10, PB1, PB0, PA7, PA6, PA5, PA4, PA3, PA2, PA1, PA0, \
                 PC15, PC14, PC13, VB",
            ),
            Chip([28.0, 11.25], [7.0, 7.0, 1.4]),
        ],
    },
    Board {
        size: "Seeed XIAO",
        across: [21.0, 17.8, 1.2],
        corner: 1.5,
        stuff: PCB_BLACK,
        holes: (&[], 1.0),
        on: &[
            Plug("usb", [-1.4, 8.9], W, USB_C, STEEL, "USB-C female", USB_IN),
            Pads(
                "left",
                [10.5, 1.27],
                Right,
                2.54,
                Up,
                "D0, D1, D2, D3, D4 SDA, D5 SCL, D6 TX",
            ),
            Pads(
                "right",
                [10.5, 16.53],
                Right,
                2.54,
                Up,
                "5V out, GND, 3V3 out, D10, D9, D8, D7 RX",
            ),
            Block([14.0, 8.9], [11.0, 10.0, 1.6], STEEL),
        ],
    },
    Board {
        size: "Jetson Nano",
        across: [100.0, 80.0, 1.6],
        corner: 2.0,
        stuff: PCB_GREEN,
        holes: (&[[4.0, 18.0], [90.0, 18.0], [4.0, 76.0], [90.0, 76.0]], 2.7),
        on: &[
            Plug(
                "power jack",
                [10.0, -1.0],
                S,
                [9.0, 13.0, 11.0],
                BLACK,
                "Barrel 5.5 x 2.1 female",
                "VIN 5V in, GND",
            ),
            Plug(
                "hdmi",
                [29.0, -1.0],
                S,
                [15.0, 12.0, 6.5],
                STEEL,
                "HDMI female",
                HDMI,
            ),
            Plug(
                "usb",
                [49.0, -1.0],
                S,
                [13.1, 17.4, 16.0],
                STEEL,
                "USB-A female",
                USB_OUT,
            ),
            Plug(
                "ethernet",
                [69.0, -1.0],
                S,
                [16.0, 17.0, 13.5],
                STEEL,
                "RJ45 female",
                "Ethernet",
            ),
            Pins("gpio", [47.0, 76.0], Right, GPIO, 2),
            Block([47.0, 42.0], [60.0, 40.0, 24.0], GREY),
        ],
    },
];

/// The signals of a flight controller's plug to a 4-in-1 speed
/// controller: a common order; makers differ, so it is to be checked.
const ESC_PLUG: &str = "VBAT 7-26V in, GND, CUR, TLM, M1, M2, M3, M4";

/// Flight controllers and autopilots. Their hole patterns (30.5 × 30.5
/// and 20 × 20) are what they are sold by; the rest is typical.
pub const FLIGHT: &[Board] = &[
    Board {
        size: "FC 30.5x30.5",
        across: [36.0, 36.0, 1.6],
        corner: 4.0,
        stuff: PCB_BLACK,
        holes: (
            &[[2.75, 2.75], [33.25, 2.75], [2.75, 33.25], [33.25, 33.25]],
            4.0,
        ),
        on: &[
            Plug("usb", [36.6, 18.0], E, USB_C, STEEL, "USB-C female", USB_IN),
            Plug(
                "esc",
                [18.0, 0.0],
                S,
                [10.5, 4.3, 2.9],
                WHITE,
                "JST-SH 8-pin male",
                ESC_PLUG,
            ),
            Plug(
                "receiver",
                [0.0, 12.0],
                W,
                [6.0, 4.3, 2.9],
                WHITE,
                "JST-SH 4-pin male",
                "5V out, GND, RX, TX",
            ),
            Plug(
                "gps",
                [0.0, 23.0],
                W,
                [8.0, 4.3, 2.9],
                WHITE,
                "JST-SH 6-pin male",
                "5V out, GND, RX, TX, SCL, SDA",
            ),
            Plug(
                "video",
                [18.0, 36.0],
                N,
                [8.0, 4.3, 2.9],
                WHITE,
                "JST-SH 6-pin male",
                "VBAT 10V out, GND, TX, RX, GND, SBUS",
            ),
            Pads("camera", [9.0, 31.0], Right, 2.0, N, "5V out, GND, VID"),
            Chip([18.0, 18.0], [10.0, 10.0, 1.4]),
            Chip([26.0, 26.0], [3.0, 3.0, 0.9]),
        ],
    },
    Board {
        size: "FC 20x20",
        across: [26.0, 26.0, 1.2],
        corner: 3.0,
        stuff: PCB_BLACK,
        holes: (&[[3.0, 3.0], [23.0, 3.0], [3.0, 23.0], [23.0, 23.0]], 3.2),
        on: &[
            Plug("usb", [26.6, 13.0], E, USB_C, STEEL, "USB-C female", USB_IN),
            Plug(
                "esc",
                [13.0, 0.0],
                S,
                [10.5, 4.3, 2.9],
                WHITE,
                "JST-SH 8-pin male",
                ESC_PLUG,
            ),
            Pads(
                "receiver",
                [1.5, 13.0],
                Upward,
                2.0,
                W,
                "5V out, GND, RX, TX",
            ),
            Pads(
                "video",
                [13.0, 24.5],
                Right,
                2.0,
                N,
                "VBAT 10V out, GND, TX, RX",
            ),
            Chip([13.0, 13.0], [7.0, 7.0, 1.0]),
        ],
    },
    // (An autopilot in its case, about 44 × 84 × 12: typical.)
    Board {
        size: "Autopilot in a case",
        across: [84.0, 44.0, 12.0],
        corner: 4.0,
        stuff: BLACK,
        holes: (&[], 3.0),
        on: &[
            Pins(
                "servo outputs",
                [6.0, 22.0],
                Upward,
                "M1, M2, M3, M4, M5, M6, M7, M8, A1, A2, A3, A4, A5, A6",
                1,
            ),
            Plug(
                "power",
                [75.0, 0.0],
                S,
                [10.0, 5.0, 4.5],
                WHITE,
                "JST-GH 6-pin male",
                "VCC 5V in, VCC2 5V in, CUR, VOLT, GND, GND",
            ),
            Plug(
                "telemetry",
                [60.0, 0.0],
                S,
                [10.0, 5.0, 4.5],
                WHITE,
                "JST-GH 6-pin male",
                "5V out, TX, RX, CTS, RTS, GND",
            ),
            Plug(
                "gps",
                [45.0, 0.0],
                S,
                [15.0, 5.0, 4.5],
                WHITE,
                "JST-GH 10-pin male",
                "5V out, TX, RX, SCL, SDA, SW, LED, 3V3 out, BUZ, GND",
            ),
            Plug(
                "can",
                [28.0, 0.0],
                S,
                [7.0, 5.0, 4.5],
                WHITE,
                "JST-GH 4-pin male",
                "5V out, CANH, CANL, GND",
            ),
        ],
    },
];

/// Motor drivers and relays: outlines, holes and pins as these modules
/// are commonly sold.
pub const DRIVERS: &[Board] = &[
    Board {
        size: "L298N dual H-bridge",
        across: [43.0, 43.0, 1.6],
        corner: 1.0,
        stuff: PCB_RED,
        holes: (&[[3.0, 3.0], [40.0, 3.0], [3.0, 40.0], [40.0, 40.0]], 3.0),
        on: &[
            Screws("motor a", [0.0, 19.0], W, 5.08, "MOTOR OUT1, MOTOR OUT2"),
            Screws("motor b", [43.0, 19.0], E, 5.08, "MOTOR OUT3, MOTOR OUT4"),
            Screws("power", [13.0, 0.0], S, 5.08, "VM 5-35V in, GND, 5V out"),
            Pins(
                "control",
                [30.0, 2.8],
                Right,
                "ENA, IN1, IN2, IN3, IN4, ENB",
                1,
            ),
            Block([21.5, 33.0], [23.0, 16.0, 25.0], BLACK),
            Round([12.5, 14.0], 8.0, 10.0, STEEL),
        ],
    },
    Board {
        size: "TB6612 dual H-bridge",
        across: [20.5, 20.5, 1.6],
        corner: 0.5,
        stuff: PCB_RED,
        holes: (&[], 2.0),
        on: &[
            Pads(
                "motor",
                [10.25, 1.4],
                Right,
                2.54,
                S,
                "VM 4.5-13.5V in, VCC 2.7-5.5V in, GND, MOTOR A1, MOTOR A2, MOTOR B2, MOTOR B1, GND",
            ),
            Pads(
                "control",
                [10.25, 19.1],
                Right,
                2.54,
                N,
                "PWMA, AIN2, AIN1, STBY, BIN1, BIN2, PWMB, GND",
            ),
            Chip([10.25, 10.25], [8.0, 8.0, 1.6]),
        ],
    },
    // (The StepStick form: 0.6 × 0.8 inch.)
    Board {
        size: "Stepper driver StepStick",
        across: [20.32, 15.24, 1.6],
        corner: 0.3,
        stuff: PCB_PURPLE,
        holes: (&[], 2.0),
        on: &[
            Pads(
                "control",
                [10.16, 1.27],
                Right,
                2.54,
                S,
                "EN, MS1, MS2, MS3, RESET, SLEEP, STEP, DIR",
            ),
            Pads(
                "motor",
                [10.16, 13.97],
                Right,
                2.54,
                N,
                "VM 8-35V in, GND, MOTOR 2B, MOTOR 2A, MOTOR 1A, MOTOR 1B, VDD 3-5.5V in, GND",
            ),
            Block([10.16, 7.62], [9.0, 9.0, 5.0], STEEL),
        ],
    },
    Board {
        size: "Servo driver 16-channel",
        across: [62.5, 25.4, 1.6],
        corner: 1.0,
        stuff: PCB_BLUE,
        holes: (&[[3.3, 3.2], [59.2, 3.2], [3.3, 22.2], [59.2, 22.2]], 2.5),
        on: &[
            Screws("power", [31.25, 25.4], N, 5.08, "GND, V+ 5-6V in"),
            Pins(
                "logic",
                [2.0, 12.7],
                Upward,
                "GND, OE, SCL, SDA, VCC 3-5V in, V+ 5-6V out",
                1,
            ),
            Pins("servo 0", [10.0, 6.0], Downward, "PWM, V+ 5-6V out, GND", 1),
            Pins("servo 1", [12.6, 6.0], Downward, "PWM, V+ 5-6V out, GND", 1),
            Pins("servo 2", [15.2, 6.0], Downward, "PWM, V+ 5-6V out, GND", 1),
            Pins("servo 3", [17.8, 6.0], Downward, "PWM, V+ 5-6V out, GND", 1),
            Pins("servo 4", [23.0, 6.0], Downward, "PWM, V+ 5-6V out, GND", 1),
            Pins("servo 5", [25.6, 6.0], Downward, "PWM, V+ 5-6V out, GND", 1),
            Pins("servo 6", [28.2, 6.0], Downward, "PWM, V+ 5-6V out, GND", 1),
            Pins("servo 7", [30.8, 6.0], Downward, "PWM, V+ 5-6V out, GND", 1),
            Pins("servo 8", [36.0, 6.0], Downward, "PWM, V+ 5-6V out, GND", 1),
            Pins("servo 9", [38.6, 6.0], Downward, "PWM, V+ 5-6V out, GND", 1),
            Pins(
                "servo 10",
                [41.2, 6.0],
                Downward,
                "PWM, V+ 5-6V out, GND",
                1,
            ),
            Pins(
                "servo 11",
                [43.8, 6.0],
                Downward,
                "PWM, V+ 5-6V out, GND",
                1,
            ),
            Pins(
                "servo 12",
                [49.0, 6.0],
                Downward,
                "PWM, V+ 5-6V out, GND",
                1,
            ),
            Pins(
                "servo 13",
                [51.6, 6.0],
                Downward,
                "PWM, V+ 5-6V out, GND",
                1,
            ),
            Pins(
                "servo 14",
                [54.2, 6.0],
                Downward,
                "PWM, V+ 5-6V out, GND",
                1,
            ),
            Pins(
                "servo 15",
                [56.8, 6.0],
                Downward,
                "PWM, V+ 5-6V out, GND",
                1,
            ),
            Chip([15.0, 16.0], [9.7, 4.4, 1.1]),
        ],
    },
    Board {
        size: "Relay 1-channel",
        across: [50.0, 26.0, 1.6],
        corner: 0.5,
        stuff: PCB_BLUE,
        holes: (&[[2.8, 2.8], [47.2, 2.8], [2.8, 23.2], [47.2, 23.2]], 3.1),
        on: &[
            Screws("contacts", [50.0, 13.0], E, 5.08, "NO, COM, NCL"),
            Pins("control", [2.6, 13.0], Upward, "VCC 5V in, GND, IN", 1),
            Block([32.0, 13.0], [19.0, 15.5, 15.0], BLUE),
        ],
    },
];

/// Voltage converters, chargers and power distribution: outlines and
/// holes as these modules are commonly sold.
pub const CONVERTERS: &[Board] = &[
    Board {
        size: "Buck LM2596 3 A",
        across: [43.2, 21.0, 1.6],
        corner: 0.5,
        stuff: PCB_BLUE,
        holes: (&[[6.6, 2.6], [36.6, 18.4]], 3.0),
        on: &[
            Pads("input", [1.9, 10.5], Upward, 16.0, W, "IN+ 4-35V in, IN-"),
            Pads(
                "output",
                [41.3, 10.5],
                Upward,
                16.0,
                E,
                "OUT+ 1.5-30V out, OUT-",
            ),
            Round([7.5, 10.5], 8.0, 11.0, STEEL),
            Round([36.0, 9.0], 8.0, 11.0, STEEL),
            Block([25.5, 14.0], [12.0, 12.0, 7.0], BLACK),
            Chip([16.5, 9.0], [10.2, 9.0, 4.5]),
            Block([26.0, 4.0], [9.5, 4.8, 10.0], BLUE),
        ],
    },
    Board {
        size: "Buck MP1584 mini",
        across: [22.0, 17.0, 1.6],
        corner: 0.3,
        stuff: PCB_BLUE,
        holes: (&[], 2.0),
        on: &[
            Pads("input", [1.4, 8.5], Upward, 13.0, W, "IN+ 4.5-28V in, IN-"),
            Pads(
                "output",
                [20.6, 8.5],
                Upward,
                13.0,
                E,
                "OUT+ 0.8-20V out, OUT-",
            ),
            Block([13.0, 8.5], [6.5, 6.5, 3.0], BLACK),
            Chip([7.0, 8.5], [5.0, 4.0, 1.5]),
        ],
    },
    Board {
        size: "Boost MT3608",
        across: [36.0, 17.0, 1.6],
        corner: 0.3,
        stuff: PCB_BLUE,
        holes: (&[], 2.0),
        on: &[
            Pads("input", [1.6, 8.5], Upward, 12.0, W, "IN+ 2-24V in, IN-"),
            Pads(
                "output",
                [34.4, 8.5],
                Upward,
                12.0,
                E,
                "OUT+ 5-28V out, OUT-",
            ),
            Block([12.0, 8.5], [7.0, 7.0, 4.0], BLACK),
            Block([24.0, 13.0], [9.5, 4.8, 10.0], BLUE),
        ],
    },
    Board {
        size: "LiPo charger TP4056",
        across: [28.0, 17.0, 1.6],
        corner: 0.3,
        stuff: PCB_BLUE,
        holes: (&[], 2.0),
        on: &[
            Plug("usb", [-0.8, 8.5], W, USB_C, STEEL, "USB-C female", USB_IN),
            Pads(
                "battery",
                [26.6, 8.5],
                Upward,
                6.0,
                E,
                "BAT+ 3.7-4.2V out, BAT-",
            ),
            Pads(
                "output",
                [22.0, 8.5],
                Upward,
                14.0,
                E,
                "OUT+ 2.5-4.2V out, OUT-",
            ),
            Chip([13.0, 8.5], [5.0, 4.0, 1.5]),
        ],
    },
    // (A distribution board for four speed controllers, by the pattern
    // of a flight controller's holes.)
    Board {
        size: "Power distribution 36x36",
        across: [36.0, 36.0, 1.6],
        corner: 3.0,
        stuff: PCB_BLACK,
        holes: (
            &[[2.75, 2.75], [33.25, 2.75], [2.75, 33.25], [33.25, 33.25]],
            3.2,
        ),
        on: &[
            Pads("battery", [18.0, 2.5], Right, 7.0, S, "VBAT 7-26V in, GND"),
            Pads("esc 1", [2.5, 11.0], Upward, 4.5, W, "VBAT 7-26V out, GND"),
            Pads("esc 2", [2.5, 24.0], Upward, 4.5, W, "VBAT 7-26V out, GND"),
            Pads("esc 3", [33.5, 11.0], Upward, 4.5, E, "VBAT 7-26V out, GND"),
            Pads("esc 4", [33.5, 24.0], Upward, 4.5, E, "VBAT 7-26V out, GND"),
            Pads("5 V", [13.0, 33.5], Right, 3.0, N, "5V out, GND"),
            Pads("12 V", [23.0, 33.5], Right, 3.0, N, "12V out, GND"),
            Block([18.0, 18.0], [7.0, 7.0, 4.0], BLACK),
        ],
    },
];

/// Radio modules, receivers and satellite navigation: typical sizes of
/// their kinds.
pub const RADIO: &[Board] = &[
    Board {
        size: "Receiver ELRS nano",
        across: [18.0, 11.0, 1.0],
        corner: 0.3,
        stuff: PCB_BLACK,
        holes: (&[], 1.0),
        on: &[
            Pads("serial", [1.3, 5.5], Upward, 2.3, W, "GND, 5V in, RX, TX"),
            Plug(
                "antenna",
                [16.0, 5.5],
                Up,
                [2.6, 2.6, 1.2],
                STEEL,
                "U.FL male",
                "RF",
            ),
            Chip([9.0, 5.5], [5.0, 5.0, 0.9]),
        ],
    },
    Board {
        size: "Receiver 6-channel PWM",
        across: [47.0, 26.0, 13.0],
        corner: 2.0,
        stuff: BLACK,
        holes: (&[], 1.0),
        on: &[
            Pins(
                "channel 1",
                [6.0, 7.0],
                Upward,
                "PWM, V+ 4.8-6V out, GND",
                1,
            ),
            Pins(
                "channel 2",
                [8.54, 7.0],
                Upward,
                "PWM, V+ 4.8-6V out, GND",
                1,
            ),
            Pins(
                "channel 3",
                [11.08, 7.0],
                Upward,
                "PWM, V+ 4.8-6V out, GND",
                1,
            ),
            Pins(
                "channel 4",
                [13.62, 7.0],
                Upward,
                "PWM, V+ 4.8-6V out, GND",
                1,
            ),
            Pins(
                "channel 5",
                [16.16, 7.0],
                Upward,
                "PWM, V+ 4.8-6V out, GND",
                1,
            ),
            Pins(
                "channel 6",
                [18.7, 7.0],
                Upward,
                "PWM, V+ 4.8-6V out, GND",
                1,
            ),
            Pins("battery", [21.24, 7.0], Upward, "NC, V+ 4.8-6V in, GND", 1),
        ],
    },
    Board {
        size: "Bluetooth HC-05",
        across: [37.0, 15.5, 1.6],
        corner: 0.3,
        stuff: PCB_BLUE,
        holes: (&[], 1.0),
        on: &[
            Pins(
                "serial",
                [2.0, 7.75],
                Upward,
                "STATE, RX, TX, GND, VCC 3.6-6V in, EN",
                1,
            ),
            Block([22.0, 7.75], [27.0, 13.0, 2.2], GREEN),
        ],
    },
    Board {
        size: "Radio nRF24L01",
        across: [29.0, 15.2, 1.2],
        corner: 0.3,
        stuff: PCB_BLACK,
        holes: (&[], 1.0),
        on: &[
            Pins(
                "spi",
                [3.0, 7.6],
                Upward,
                "GND, VCC 1.9-3.6V in, CE, CSN, SCK, MOSI, MISO, IRQ",
                2,
            ),
            Chip([14.0, 8.0], [4.0, 4.0, 0.9]),
        ],
    },
    Board {
        size: "Video transmitter 5.8 GHz 20x20",
        across: [29.0, 29.0, 1.2],
        corner: 2.0,
        stuff: PCB_BLACK,
        holes: (&[[4.5, 4.5], [24.5, 4.5], [4.5, 24.5], [24.5, 24.5]], 2.2),
        on: &[
            Plug(
                "signal",
                [14.5, 0.0],
                S,
                [8.0, 4.3, 2.9],
                WHITE,
                "JST-SH 6-pin male",
                "VBAT 7-26V in, GND, RX, TX, 5V out, VID",
            ),
            Plug(
                "antenna",
                [14.5, 26.0],
                Up,
                [2.6, 2.6, 1.2],
                STEEL,
                "U.FL male",
                "RF",
            ),
            Block([14.5, 14.5], [14.0, 14.0, 4.0], STEEL),
        ],
    },
    Board {
        size: "GPS with ceramic antenna 25x25",
        across: [25.0, 25.0, 1.6],
        corner: 1.0,
        stuff: PCB_BLACK,
        holes: (&[], 1.0),
        on: &[
            Plug(
                "serial",
                [12.5, 0.0],
                S,
                [8.0, 4.3, 2.9],
                WHITE,
                "JST-SH 6-pin male",
                "VCC 3.3-5V in, GND, TX, RX, SCL, SDA",
            ),
            Block(
                [12.5, 15.0],
                [18.4, 18.4, 4.0],
                ("Concrete", [206, 190, 160]),
            ),
        ],
    },
];

/// Sensor modules, as they are commonly sold.
pub const SENSORS: &[Board] = &[
    Board {
        size: "Ultrasonic HC-SR04",
        across: [45.0, 20.0, 1.6],
        corner: 0.5,
        stuff: PCB_BLUE,
        holes: (&[[1.5, 1.5], [43.5, 1.5], [1.5, 18.5], [43.5, 18.5]], 1.6),
        on: &[
            Round([9.5, 10.0], 16.0, 12.0, STEEL),
            Round([35.5, 10.0], 16.0, 12.0, STEEL),
            Angled("pins", [22.5, 1.0], S, Right, "VCC 5V in, TRIG, ECHO, GND"),
            Block([22.5, 16.0], [10.0, 4.0, 3.5], STEEL),
        ],
    },
    Board {
        size: "Accelerometer and gyro GY-521",
        across: [21.2, 16.4, 1.6],
        corner: 0.5,
        stuff: PCB_BLUE,
        holes: (&[[3.0, 13.4], [18.2, 13.4]], 3.0),
        on: &[
            Pads(
                "pins",
                [10.6, 1.6],
                Right,
                2.54,
                S,
                "VCC 3-5V in, GND, SCL, SDA, XDA, XCL, AD0, INT",
            ),
            Chip([10.6, 8.0], [4.0, 4.0, 0.9]),
        ],
    },
    Board {
        size: "Time-of-flight VL53L0X",
        across: [25.0, 10.7, 1.6],
        corner: 0.5,
        stuff: PCB_PURPLE,
        holes: (&[[2.6, 8.0], [22.4, 8.0]], 3.0),
        on: &[
            Pads(
                "pins",
                [12.5, 1.6],
                Right,
                2.54,
                S,
                "VIN 2.6-5.5V in, GND, SCL, SDA, GPIO1, XSHUT",
            ),
            Chip([12.5, 7.0], [4.4, 2.4, 1.0]),
        ],
    },
    Board {
        size: "Line sensor TCRT5000",
        across: [32.0, 14.0, 1.6],
        corner: 0.5,
        stuff: PCB_BLUE,
        holes: (&[[22.0, 7.0]], 3.0),
        on: &[
            Pins("pins", [2.0, 7.0], Upward, "VCC 3.3-5V in, GND, DO, AO", 1),
            Block([28.0, 7.0], [5.8, 10.2, 7.0], BLACK),
            Block([11.0, 7.0], [6.8, 7.0, 5.0], BLUE),
        ],
    },
    Board {
        size: "Infrared obstacle sensor",
        across: [32.0, 14.0, 1.6],
        corner: 0.5,
        stuff: PCB_BLUE,
        holes: (&[[22.0, 7.0]], 3.0),
        on: &[
            Pins("pins", [2.0, 7.0], Upward, "VCC 3.3-5V in, GND, OUT", 1),
            Round([29.0, 3.8], 5.0, 5.0, WHITE),
            Round([29.0, 10.2], 5.0, 5.0, BLACK),
            Block([11.0, 7.0], [6.8, 7.0, 5.0], BLUE),
        ],
    },
    Board {
        size: "Pressure and temperature BMP280",
        across: [15.0, 11.5, 1.6],
        corner: 0.5,
        stuff: PCB_PURPLE,
        holes: (&[], 3.0),
        on: &[
            Pads(
                "pins",
                [7.5, 1.4],
                Right,
                2.2,
                S,
                "VCC 1.8-3.6V in, GND, SCL, SDA, CSB, SDO",
            ),
            Block([7.5, 7.0], [2.5, 2.0, 0.95], STEEL),
        ],
    },
    Board {
        size: "Motion sensor HC-SR501",
        across: [32.6, 24.0, 1.6],
        corner: 0.5,
        stuff: PCB_GREEN,
        holes: (&[[2.3, 12.0], [30.3, 12.0]], 2.0),
        on: &[
            Block([16.3, 12.0], [23.0, 23.0, 3.4], WHITE),
            Below("pins", [16.3, 2.0], Right, "VCC 5-20V in, OUT, GND"),
        ],
    },
    Board {
        size: "Load cell amplifier HX711",
        across: [34.0, 21.0, 1.6],
        corner: 0.5,
        stuff: PCB_GREEN,
        holes: (&[[12.0, 3.0], [12.0, 18.0]], 3.0),
        on: &[
            Pads(
                "cell",
                [2.0, 10.5],
                Upward,
                2.54,
                W,
                "E+ out, E- out, A-, A+, B-, B+",
            ),
            Pads(
                "pins",
                [32.0, 10.5],
                Upward,
                2.54,
                E,
                "GND, DT, SCK, VCC 2.7-5V in",
            ),
            Chip([20.0, 10.5], [10.0, 4.0, 1.5]),
        ],
    },
    Board {
        size: "Current and voltage INA219",
        across: [25.5, 22.3, 1.6],
        corner: 0.5,
        stuff: PCB_PURPLE,
        holes: (&[[2.5, 2.5], [23.0, 2.5], [2.5, 19.8], [23.0, 19.8]], 2.2),
        on: &[
            Screws("load", [12.75, 22.3], N, 3.5, "SHUNT+, SHUNT-"),
            Pads(
                "pins",
                [12.75, 1.4],
                Right,
                2.54,
                S,
                "VCC 3-5.5V in, GND, SCL, SDA",
            ),
            Chip([12.75, 8.0], [3.0, 3.0, 1.2]),
        ],
    },
    // (The camera module 2: 25 × 24, its holes 21 × 12.5, 2.2 wide.)
    Board {
        size: "Raspberry Pi camera",
        across: [25.0, 23.862, 1.0],
        corner: 2.0,
        stuff: PCB_GREEN,
        holes: (&[[2.0, 9.5], [23.0, 9.5], [2.0, 22.0], [23.0, 22.0]], 2.2),
        on: &[
            Block([12.5, 9.4], [8.5, 8.5, 3.0], BLACK),
            Plug(
                "ribbon",
                [12.5, 0.0],
                S,
                [20.8, 5.5, 2.7],
                BLACK,
                "FFC 15-pin female",
                "MIPI",
            ),
        ],
    },
];

/// Displays, as they are commonly sold.
pub const DISPLAYS: &[Board] = &[
    Board {
        size: "OLED 0.96 in I2C",
        across: [27.3, 27.8, 1.2],
        corner: 1.0,
        stuff: PCB_BLUE,
        holes: (&[[2.0, 2.0], [25.3, 2.0], [2.0, 25.8], [25.3, 25.8]], 2.0),
        on: &[
            Block([13.65, 14.0], [26.7, 19.3, 1.5], BLACK),
            Pads(
                "pins",
                [13.65, 26.3],
                Right,
                2.54,
                N,
                "GND, VCC 3.3-5V in, SCL, SDA",
            ),
        ],
    },
    Board {
        size: "LCD 16x2 character",
        across: [80.0, 36.0, 1.6],
        corner: 0.5,
        stuff: PCB_GREEN,
        holes: (&[[2.5, 2.5], [77.5, 2.5], [2.5, 33.5], [77.5, 33.5]], 3.0),
        on: &[
            Block([40.0, 17.0], [71.3, 24.0, 7.0], BLACK),
            Pads(
                "pins",
                [27.05, 33.5],
                Right,
                2.54,
                N,
                "VSS, VDD 5V in, VO, RS, RW, E, D0, D1, D2, D3, D4, D5, D6, D7, LED+ 5V in, LED-",
            ),
        ],
    },
];
