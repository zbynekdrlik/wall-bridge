//! What the icon beside the clock has of its own: where the program is, and a picture. The rest is
//! `wstack-tray`'s.

use serde::Deserialize;

/// What the icon needs of `config.toml`; the program itself complains of mistakes in it.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Config {
    port: Option<u16>,
    machine: Machine,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Machine {
    addresses: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub struct Place {
    /// As this computer asks it.
    pub server: String,
    /// The page as other computers open it, when `config.toml` says what the address is.
    pub page: Option<String>,
}

pub fn place(config: &str) -> Place {
    let config: Config = toml::from_str(config).unwrap_or_default();
    let port = config.port.unwrap_or(wall_api::PORT);
    let address = config.machine.addresses.first();
    Place {
        server: format!("127.0.0.1:{port}"),
        page: address.map(|address| format!("http://{address}:{port}/")),
    }
}

/// A pixel of 32 by 32: the three screens of the wall, as in the icon of the page.
pub fn picture(x: u32, y: u32) -> Option<[u8; 3]> {
    const GREEN: [u8; 3] = [0x1a, 0x7f, 0x37];
    const WHITE: [u8; 3] = [0xff; 3];
    let to_edge = |at: u32| at.min(31 - at);
    if to_edge(x) + to_edge(y) < 4 {
        return None;
    }
    let is_screen = (11..21).contains(&y) && matches!(x, 4..10 | 13..19 | 22..28);
    Some(if is_screen { WHITE } else { GREEN })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_is_the_one_of_the_settings() {
        let place = |text| {
            let Place { server, page } = place(text);
            (server, page.unwrap_or_default())
        };
        let usual = ("127.0.0.1:8930".to_owned(), String::new());
        assert_eq!(place(""), usual);
        // What is wrong in them the log of the program says.
        assert_eq!(place("port = 'x'"), usual);
        let all = "port = 81\ncard = 'x'\n[machine]\nname = 'a'\naddresses = ['10.0.0.1', 'b']";
        assert_eq!(
            place(all),
            ("127.0.0.1:81".into(), "http://10.0.0.1:81/".into())
        );
    }

    #[test]
    fn the_picture_is_three_screens_side_by_side() {
        let row = |y| -> String {
            let letter = |x| match picture(x, y) {
                None => ' ',
                Some([0xff, 0xff, 0xff]) => '#',
                Some(_) => '.',
            };
            (0..32).map(letter).collect()
        };
        let screens = "....######...######...######....";
        for y in 0..32 {
            let wanted = match y {
                0 | 31 => format!("    {}    ", ".".repeat(24)),
                1 | 30 => format!("   {}   ", ".".repeat(26)),
                2 | 29 => format!("  {}  ", ".".repeat(28)),
                3 | 28 => format!(" {} ", ".".repeat(30)),
                11..=20 => screens.into(),
                _ => ".".repeat(32),
            };
            assert_eq!(row(y), wanted, "row {y}");
        }
    }
}
