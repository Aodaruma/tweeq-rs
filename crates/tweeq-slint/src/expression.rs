/// Parses arithmetic without executing host or script code.
pub(crate) fn number(text: &str, x: f64, i: f64) -> Option<f64> {
    if let Ok(value) = text.trim().parse::<f64>() {
        return value.is_finite().then_some(value);
    }
    expression(text, x, i, None)
}

pub(crate) fn timecode(text: &str, x: f64, i: f64, fps: u32) -> Option<f64> {
    expression(text, x, i, Some(fps))
}

fn expression(text: &str, x: f64, i: f64, fps: Option<u32>) -> Option<f64> {
    let mut parser = Parser(text.as_bytes(), x, i, fps);
    let value = parser.expression(0)?;
    (parser.peek().is_none() && value.is_finite()).then_some(value)
}

struct Parser<'a>(&'a [u8], f64, f64, Option<u32>);

impl Parser<'_> {
    fn peek(&mut self) -> Option<u8> {
        while let [b' ' | b'\t' | b'\r' | b'\n', rest @ ..] = self.0 {
            self.0 = rest;
        }
        self.0.first().copied()
    }

    fn take(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.0 = &self.0[1..];
        Some(byte)
    }

    fn expression(&mut self, depth: u8) -> Option<f64> {
        let mut value = self.product(depth)?;
        while let Some(operator @ (b'+' | b'-')) = self.peek() {
            self.take();
            let right = self.product(depth)?;
            value = if operator == b'+' {
                value + right
            } else {
                value - right
            };
        }
        Some(value)
    }

    fn product(&mut self, depth: u8) -> Option<f64> {
        let mut value = self.atom(depth)?;
        while let Some(operator @ (b'*' | b'/' | b'%')) = self.peek() {
            self.take();
            let right = self.atom(depth)?;
            value = match operator {
                b'*' => value * right,
                b'/' => value / right,
                _ => value % right,
            };
        }
        Some(value)
    }

    fn atom(&mut self, depth: u8) -> Option<f64> {
        if depth >= 48 {
            return None;
        }
        self.peek()?;
        if let Some(fps) = self.3
            && let Some(rest) = self.0.strip_prefix(b"fps")
        {
            self.0 = rest;
            return Some(f64::from(fps));
        }
        match self.peek()? {
            b'x' | b'i' => {
                let value = if self.take()? == b'x' { self.1 } else { self.2 };
                value.is_finite().then_some(value)
            }
            b'+' | b'-' => {
                let negative = self.take()? == b'-';
                let value = self.atom(depth + 1)?;
                Some(if negative { -value } else { value })
            }
            b'(' => {
                self.take();
                let value = self.expression(depth + 1)?;
                (self.take()? == b')').then_some(value)
            }
            _ => {
                let mut end = self
                    .0
                    .iter()
                    .take_while(|b| matches!(b, b'0'..=b'9' | b'.'))
                    .count();
                if matches!(self.0.get(end), Some(b'e' | b'E')) {
                    end += 1;
                    if matches!(self.0.get(end), Some(b'+' | b'-')) {
                        end += 1;
                    }
                    end += self.0[end..]
                        .iter()
                        .take_while(|b| b.is_ascii_digit())
                        .count();
                }
                if let Some(fps) = self.3
                    && end != 0
                {
                    let full = end
                        + self.0[end..]
                            .iter()
                            .take_while(|b| {
                                matches!(b, b'0'..=b'9' | b'.' | b':') || b.is_ascii_alphabetic()
                            })
                            .count();
                    if full > end {
                        let (literal, rest) = self.0.split_at(full);
                        self.0 = rest;
                        #[allow(clippy::cast_precision_loss)]
                        let frames =
                            tweeq_core::parse_timecode(str::from_utf8(literal).ok()?, fps)? as f64;
                        return Some(frames);
                    }
                }
                let (literal, rest) = self.0.split_at(end);
                self.0 = rest;
                str::from_utf8(literal).ok()?.parse().ok()
            }
        }
    }
}
