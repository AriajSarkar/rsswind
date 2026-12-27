//! CSS units, angles, durations, and `calc()`/`min()`/`max()`/`clamp()` evaluator.

/// Context for resolving relative CSS units (`rem`, `em`, `vw`, `vh`, `dvw`, `dvh`, `%`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitContext {
    pub root_font_size: f32,
    pub font_size: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub container_width: f32,
    pub container_height: f32,
}

impl Default for UnitContext {
    fn default() -> Self {
        Self {
            root_font_size: 16.0,
            font_size: 16.0,
            viewport_width: 1280.0,
            viewport_height: 720.0,
            container_width: 1280.0,
            container_height: 720.0,
        }
    }
}

/// Parses a CSS length or math expression into logical pixels.
#[must_use]
pub fn parse_length(input: &str, ctx: UnitContext) -> Option<f32> {
    parse_length_or_pct(input, None, ctx)
}

/// Parses a CSS length, percentage (against `basis`), or math expression into logical pixels.
#[must_use]
pub fn parse_length_or_pct(input: &str, basis: Option<f32>, ctx: UnitContext) -> Option<f32> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parser = MathParser::new(trimmed, basis, ctx);
    let val = parser.parse_expr()?;
    parser.skip_ws();
    if parser.is_eof() {
        val.is_finite().then_some(val)
    } else {
        None
    }
}

/// Parses a CSS angle (`deg`, `rad`, `turn`, `grad`) into degrees.
#[must_use]
pub fn parse_angle_deg(input: &str) -> Option<f32> {
    let t = input.trim().to_ascii_lowercase();
    if let Some(v) = t.strip_suffix("deg") {
        v.trim().parse::<f32>().ok()
    } else if let Some(v) = t.strip_suffix("turn") {
        Some(v.trim().parse::<f32>().ok()? * 360.0)
    } else if let Some(v) = t.strip_suffix("rad") {
        Some(v.trim().parse::<f32>().ok()?.to_degrees())
    } else if let Some(v) = t.strip_suffix("grad") {
        Some(v.trim().parse::<f32>().ok()? * 0.9)
    } else if t == "0" {
        Some(0.0)
    } else {
        None
    }
}

/// Parses a CSS duration (`ms` or `s`) into milliseconds.
#[must_use]
pub fn parse_time_ms(input: &str) -> Option<f32> {
    let t = input.trim().to_ascii_lowercase();
    if let Some(v) = t.strip_suffix("ms") {
        v.trim().parse::<f32>().ok()
    } else if let Some(v) = t.strip_suffix('s') {
        Some(v.trim().parse::<f32>().ok()? * 1000.0)
    } else if t == "0" {
        Some(0.0)
    } else {
        None
    }
}

/// Parses a bare finite number.
#[must_use]
pub fn parse_number(input: &str) -> Option<f32> {
    let val = input.trim().parse::<f32>().ok()?;
    val.is_finite().then_some(val)
}

struct MathParser<'a> {
    src: &'a [u8],
    pos: usize,
    basis: Option<f32>,
    ctx: UnitContext,
}

impl<'a> MathParser<'a> {
    fn new(input: &'a str, basis: Option<f32>, ctx: UnitContext) -> Self {
        Self {
            src: input.as_bytes(),
            pos: 0,
            basis,
            ctx,
        }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.src.len()
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse_expr(&mut self) -> Option<f32> {
        let mut lhs = self.parse_term()?;
        loop {
            let saved = self.pos;
            self.skip_ws();
            let op = self.peek();
            match op {
                Some(b'+') => {
                    self.pos += 1;
                    lhs += self.parse_term()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    lhs -= self.parse_term()?;
                }
                _ => {
                    self.pos = saved;
                    break;
                }
            }
        }
        Some(lhs)
    }

    fn parse_term(&mut self) -> Option<f32> {
        let mut lhs = self.parse_factor()?;
        loop {
            let saved = self.pos;
            self.skip_ws();
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    lhs *= self.parse_factor()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let rhs = self.parse_factor()?;
                    if rhs.abs() <= f32::EPSILON {
                        return None;
                    }
                    lhs /= rhs;
                }
                _ => {
                    self.pos = saved;
                    break;
                }
            }
        }
        Some(lhs)
    }

    fn parse_factor(&mut self) -> Option<f32> {
        self.skip_ws();
        match self.peek()? {
            b'+' => {
                self.pos += 1;
                self.parse_factor()
            }
            b'-' => {
                self.pos += 1;
                Some(-self.parse_factor()?)
            }
            b'(' => {
                self.pos += 1;
                let v = self.parse_expr()?;
                self.skip_ws();
                if self.peek() == Some(b')') {
                    self.pos += 1;
                    Some(v)
                } else {
                    None
                }
            }
            b'a'..=b'z' | b'A'..=b'Z' => self.parse_function(),
            b'0'..=b'9' | b'.' => self.parse_dimension(),
            _ => None,
        }
    }

    fn parse_function(&mut self) -> Option<f32> {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || b == b'-' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let name = std::str::from_utf8(&self.src[start..self.pos]).ok()?.to_ascii_lowercase();
        self.skip_ws();
        if self.peek() != Some(b'(') {
            return None;
        }
        self.pos += 1;
        let args = self.parse_args()?;
        match name.as_str() {
            "calc" if args.len() == 1 => Some(args[0]),
            "min" if !args.is_empty() => args.into_iter().reduce(f32::min),
            "max" if !args.is_empty() => args.into_iter().reduce(f32::max),
            "clamp" if args.len() == 3 => Some(args[1].max(args[0]).min(args[2])),
            _ => None,
        }
    }

    fn parse_args(&mut self) -> Option<Vec<f32>> {
        let mut args = Vec::new();
        loop {
            args.push(self.parse_expr()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b')') => {
                    self.pos += 1;
                    return Some(args);
                }
                _ => return None,
            }
        }
    }

    fn parse_dimension(&mut self) -> Option<f32> {
        let num_start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() || b == b'.' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let num_str = std::str::from_utf8(&self.src[num_start..self.pos]).ok()?;
        let val = num_str.parse::<f32>().ok()?;
        let unit_start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphabetic() || b == b'%' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let unit = std::str::from_utf8(&self.src[unit_start..self.pos]).ok()?.to_ascii_lowercase();
        let px = match unit.as_str() {
            "" | "px" => val,
            "rem" => val * self.ctx.root_font_size,
            "em" => val * self.ctx.font_size,
            "vw" | "dvw" | "svw" | "lvw" => val * self.ctx.viewport_width / 100.0,
            "vh" | "dvh" | "svh" | "lvh" => val * self.ctx.viewport_height / 100.0,
            "vmin" => val * self.ctx.viewport_width.min(self.ctx.viewport_height) / 100.0,
            "vmax" => val * self.ctx.viewport_width.max(self.ctx.viewport_height) / 100.0,
            "ch" | "ex" => val * self.ctx.font_size * 0.5,
            "cqw" | "cqi" => val * self.ctx.container_width / 100.0,
            "cqh" | "cqb" => val * self.ctx.container_height / 100.0,
            "pt" => val * (96.0 / 72.0),
            "pc" => val * 16.0,
            "in" => val * 96.0,
            "cm" => val * (96.0 / 2.54),
            "mm" => val * (96.0 / 25.4),
            "%" => (val / 100.0) * self.basis?,
            _ => return None,
        };
        Some(px)
    }
}
