//! Plain text patches. Lines starting with ';' are `; name value` settings and
//! everything else is the grid, in the spirit of an .orca file.

use crate::engine::Command;
use crate::nox::{MAX_H, MAX_W};
use crate::params::{self, Values};

pub const DEMOS: &[(&str, &str)] = &[
    ("minima", include_str!("../patches/minima.nox")),
    ("fifth", include_str!("../patches/fifth.nox")),
    ("spiral", include_str!("../patches/spiral.nox")),
    ("slits", include_str!("../patches/slits.nox")),
];

pub fn demo(name: &str) -> Option<&'static str> {
    DEMOS.iter().find(|d| d.0 == name).map(|d| d.1)
}

pub struct Patch {
    pub settings: Vec<(usize, f64)>,
    pub w: usize,
    pub rows: Vec<Vec<u8>>,
}

pub fn parse(text: &str) -> Patch {
    let mut settings = vec![];
    let mut rows: Vec<Vec<u8>> = vec![];
    for line in text.lines() {
        let line = line.trim_end();
        if let Some(rest) = line.strip_prefix(';') {
            let mut it = rest.split_whitespace();
            if let (Some(k), Some(v)) = (it.next(), it.next()) {
                if let (Some(i), Ok(v)) = (params::find(k), v.parse()) {
                    settings.push((i, v));
                }
            }
        } else if !line.is_empty() && rows.len() < MAX_H {
            rows.push(line.bytes().take(MAX_W).collect());
        }
    }
    let w = rows.iter().map(Vec::len).max().unwrap_or(0);
    Patch { settings, w, rows }
}

impl Patch {
    pub fn commands(&self) -> Vec<Command> {
        let mut out = vec![Command::Clear];
        if self.w >= 4 && self.rows.len() >= 4 {
            out.push(Command::Size(self.w as u8, self.rows.len() as u8));
        }
        out.extend(self.settings.iter().map(|&(i, v)| Command::Param(i as u8, v)));
        for (y, row) in self.rows.iter().enumerate() {
            for (x, &g) in row.iter().enumerate() {
                if g != b'.' {
                    out.push(Command::Set(x as u8, y as u8, g));
                }
            }
        }
        out
    }
}

pub fn serialize(values: &Values, grid: &str) -> String {
    let mut s = String::new();
    for (d, v) in params::all().iter().zip(values) {
        s.push_str(&format!("; {} {}\n", d.name, v));
    }
    s.push_str(grid);
    s
}
