//! Extent of SVG path data, used to fit an outline to its node's box.

/// `[x, y, width, height]` of the drawn outline; `None` if `d` is malformed.
pub fn bounds(d: &str) -> Option<[f32; 4]> {
    let mut reader = Reader {
        rest: d.as_bytes(),
        at: 0,
    };
    let mut extent = Extent::default();
    let (mut x, mut y) = (0.0_f32, 0.0_f32);
    let (mut start_x, mut start_y) = (0.0, 0.0);
    // Last control point, for the smooth variants.
    let mut control: Option<(char, f32, f32)> = None;
    let mut command = None;
    loop {
        if let Some(next) = reader.command() {
            command = Some(next);
        } else if reader.is_done() {
            break;
        }
        let letter = command?;
        let upper = letter.to_ascii_uppercase();
        let (ox, oy) = if letter.is_ascii_lowercase() {
            (x, y)
        } else {
            (0.0, 0.0)
        };
        let from = (x, y);
        let mut next_control = None;
        match upper {
            'M' => {
                (x, y) = (reader.number()? + ox, reader.number()? + oy);
                (start_x, start_y) = (x, y);
                extent.add(x, y);
                // Further pairs after a move are lines.
                command = Some(if letter == 'm' { 'l' } else { 'L' });
            }
            'L' => (x, y) = (reader.number()? + ox, reader.number()? + oy),
            'H' => x = reader.number()? + ox,
            'V' => y = reader.number()? + oy,
            'Z' => {
                (x, y) = (start_x, start_y);
                command = None;
            }
            'C' | 'S' => {
                let first = if upper == 'C' {
                    (reader.number()? + ox, reader.number()? + oy)
                } else {
                    match control {
                        Some(('C', cx, cy)) => (2.0 * x - cx, 2.0 * y - cy),
                        _ => from,
                    }
                };
                let second = (reader.number()? + ox, reader.number()? + oy);
                (x, y) = (reader.number()? + ox, reader.number()? + oy);
                extent.cubic(from, first, second, (x, y));
                next_control = Some(('C', second.0, second.1));
            }
            'Q' | 'T' => {
                let middle = if upper == 'Q' {
                    (reader.number()? + ox, reader.number()? + oy)
                } else {
                    match control {
                        Some(('Q', cx, cy)) => (2.0 * x - cx, 2.0 * y - cy),
                        _ => from,
                    }
                };
                (x, y) = (reader.number()? + ox, reader.number()? + oy);
                let lift = |end: (f32, f32)| {
                    (
                        end.0 + (middle.0 - end.0) * 2.0 / 3.0,
                        end.1 + (middle.1 - end.1) * 2.0 / 3.0,
                    )
                };
                extent.cubic(from, lift(from), lift((x, y)), (x, y));
                next_control = Some(('Q', middle.0, middle.1));
            }
            'A' => {
                let (rx, ry, turn) = (reader.number()?, reader.number()?, reader.number()?);
                let (large, sweep) = (reader.flag()?, reader.flag()?);
                (x, y) = (reader.number()? + ox, reader.number()? + oy);
                extent.arc(from, (rx, ry), turn, large, sweep, (x, y));
            }
            _ => return None,
        }
        control = next_control;
        extent.add(x, y);
    }
    extent.finish()
}

#[derive(Default)]
struct Extent(Option<[f32; 4]>);

impl Extent {
    fn add(&mut self, x: f32, y: f32) {
        let [x0, y0, x1, y1] = self.0.unwrap_or([x, y, x, y]);
        self.0 = Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)]);
    }

    fn cubic(&mut self, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)) {
        let at = |a: f32, b: f32, c: f32, d: f32, t: f32| {
            let s = 1.0 - t;
            s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d
        };
        // The curve turns where its derivative is zero.
        let turns = |a: f32, b: f32, c: f32, d: f32| {
            let (qa, qb, qc) = (d - 3.0 * c + 3.0 * b - a, 2.0 * (c - 2.0 * b + a), b - a);
            if qa.abs() < 1e-6 {
                return [if qb.abs() < 1e-6 { 0.0 } else { -qc / qb }, 0.0];
            }
            let root = (qb * qb - 4.0 * qa * qc).max(0.0).sqrt();
            [(-qb + root) / (2.0 * qa), (-qb - root) / (2.0 * qa)]
        };
        let roots = turns(p0.0, p1.0, p2.0, p3.0)
            .into_iter()
            .chain(turns(p0.1, p1.1, p2.1, p3.1));
        for t in roots.filter(|t| *t > 0.0 && *t < 1.0) {
            self.add(at(p0.0, p1.0, p2.0, p3.0, t), at(p0.1, p1.1, p2.1, p3.1, t));
        }
    }

    /// Endpoint-to-centre conversion from the SVG specification, appendix B.2.4.
    fn arc(
        &mut self,
        from: (f32, f32),
        radii: (f32, f32),
        turn: f32,
        large: bool,
        sweep: bool,
        to: (f32, f32),
    ) {
        let (mut rx, mut ry) = (radii.0.abs(), radii.1.abs());
        if rx < 1e-6 || ry < 1e-6 || from == to {
            return;
        }
        let (sin, cos) = turn.to_radians().sin_cos();
        let (hx, hy) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
        let (px, py) = (cos * hx + sin * hy, -sin * hx + cos * hy);
        let excess = (px / rx).powi(2) + (py / ry).powi(2);
        if excess > 1.0 {
            rx *= excess.sqrt();
            ry *= excess.sqrt();
        }
        let (rx2, ry2) = (rx * rx, ry * ry);
        let below = rx2 * py * py + ry2 * px * px;
        let scale =
            ((rx2 * ry2 - below).max(0.0) / below).sqrt() * if large == sweep { -1.0 } else { 1.0 };
        let (ux, uy) = (scale * rx * py / ry, -scale * ry * px / rx);
        let cx = cos * ux - sin * uy + (from.0 + to.0) / 2.0;
        let cy = sin * ux + cos * uy + (from.1 + to.1) / 2.0;
        let start = ((py - uy) / ry).atan2((px - ux) / rx);
        let end = ((-py - uy) / ry).atan2((-px - ux) / rx);
        let mut span = end - start;
        if sweep && span < 0.0 {
            span += std::f32::consts::TAU;
        } else if !sweep && span > 0.0 {
            span -= std::f32::consts::TAU;
        }
        for step in 1..32 {
            let (s, c) = (start + span * step as f32 / 32.0).sin_cos();
            self.add(
                cx + rx * c * cos - ry * s * sin,
                cy + rx * c * sin + ry * s * cos,
            );
        }
    }

    fn finish(self) -> Option<[f32; 4]> {
        let [x0, y0, x1, y1] = self.0?;
        [x0, y0, x1, y1]
            .iter()
            .all(|v| v.is_finite())
            .then_some([x0, y0, x1 - x0, y1 - y0])
    }
}

struct Reader<'a> {
    rest: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.rest.get(self.at).copied()
    }

    fn skip(&mut self) {
        while self
            .peek()
            .is_some_and(|b| b.is_ascii_whitespace() || b == b',')
        {
            self.at += 1;
        }
    }

    fn is_done(&mut self) -> bool {
        self.skip();
        self.peek().is_none()
    }

    fn command(&mut self) -> Option<char> {
        self.skip();
        let byte = self.peek().filter(|b| b.is_ascii_alphabetic())?;
        self.at += 1;
        Some(byte as char)
    }

    /// Arc flags may be written without separators, as in `0 01`.
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let byte = self.peek()?;
        self.at += 1;
        match byte {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }

    fn number(&mut self) -> Option<f32> {
        self.skip();
        let start = self.at;
        if matches!(self.peek(), Some(b'+' | b'-')) {
            self.at += 1;
        }
        let mut dot = false;
        while let Some(byte) = self.peek() {
            match byte {
                b'0'..=b'9' => {}
                b'.' if !dot => dot = true,
                b'e' | b'E' if self.at > start => {
                    if matches!(self.rest.get(self.at + 1), Some(b'+' | b'-')) {
                        self.at += 1;
                    }
                    dot = true;
                }
                _ => break,
            }
            self.at += 1;
        }
        std::str::from_utf8(&self.rest[start..self.at])
            .ok()?
            .parse()
            .ok()
    }
}
