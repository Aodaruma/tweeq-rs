use tweeq_core::{apply_channel_ratio, hsva_to_rgba, rgba_to_hsva};

const DRAG_WIDTH: f32 = 240.0;

/// Channel edited by the Slint color controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorChannel {
    Red,
    Green,
    Blue,
    Alpha,
    Hue,
    Saturation,
    Value,
}

/// Channels affected by one relative color gesture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ColorMode {
    #[default]
    SaturationValue,
    Channel(ColorChannel),
}

/// A color gesture expressed as cumulative logical-pixel displacement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorAdjustment {
    pub mode: ColorMode,
    pub motion: [f32; 2],
}

impl ColorAdjustment {
    /// Applies the same displacement to one color captured at edit start.
    #[must_use]
    pub fn apply(self, rgba: [f32; 4]) -> [f32; 4] {
        self.transform(ColorParameter::new(rgba)).rgba
    }

    pub(crate) fn transform(self, mut color: ColorParameter) -> ColorParameter {
        if !self.motion.into_iter().all(f32::is_finite) {
            return color;
        }
        let [horizontal, vertical] = [self.motion[0] / DRAG_WIDTH, -self.motion[1] / DRAG_WIDTH];
        match self.mode {
            ColorMode::SaturationValue => {
                let [h, s, v, a] = color.hsva();
                color.set_hsva([h, s + horizontal, v + vertical, a]);
            }
            ColorMode::Channel(channel) => {
                let initial = color.channel(channel);
                let value = match channel {
                    ColorChannel::Hue => (initial + horizontal).rem_euclid(1.0),
                    ColorChannel::Value => initial + vertical,
                    _ => initial + horizontal,
                };
                color.change(channel, value);
            }
        }
        color
    }

    pub(crate) fn clamp_motion(&mut self, source: ColorParameter) {
        let clamp_x =
            |dx: f32, initial: f32| dx.clamp(-initial * DRAG_WIDTH, (1.0 - initial) * DRAG_WIDTH);
        let clamp_y = |dy: f32, initial| -clamp_x(-dy, initial);
        match self.mode {
            ColorMode::SaturationValue => {
                let [_, s, v, _] = source.hsva();
                self.motion = [clamp_x(self.motion[0], s), clamp_y(self.motion[1], v)];
            }
            ColorMode::Channel(ColorChannel::Hue) => {}
            ColorMode::Channel(ColorChannel::Value) => {
                self.motion[1] = clamp_y(self.motion[1], source.channel(ColorChannel::Value));
            }
            ColorMode::Channel(channel) => {
                self.motion[0] = clamp_x(self.motion[0], source.channel(channel));
            }
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    pub(crate) fn propagate(
        self,
        source: ColorParameter,
        current: ColorParameter,
        mut target: ColorParameter,
    ) -> ColorParameter {
        let [_, initial_s, initial_v, _] = source.hsva();
        let [_, current_s, current_v, _] = current.hsva();
        match self.mode {
            ColorMode::SaturationValue => {
                let [h, s, v, a] = target.hsva();
                target.set_hsva([
                    h,
                    apply_channel_ratio(initial_s, current_s, s),
                    apply_channel_ratio(initial_v, current_v, v),
                    a,
                ]);
            }
            ColorMode::Channel(ColorChannel::Hue) => return self.transform(target),
            ColorMode::Channel(channel) => {
                let initial = source.channel(channel);
                let current = current.channel(channel);
                let value = target.channel(channel);
                let next = match channel {
                    ColorChannel::Saturation | ColorChannel::Value => {
                        apply_channel_ratio(initial, current, value)
                    }
                    _ if initial > 0.0 => {
                        let scaled = f64::from(value) * f64::from(current) / f64::from(initial);
                        scaled.min(1.0) as f32
                    }
                    _ => apply_channel_ratio(initial, current, value),
                };
                target.change(channel, next);
            }
        }
        target
    }
}

/// The color and channel values shown by the Slint controls.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorView {
    pub rgba: [f32; 4],
    pub hsva: [f32; 4],
    pub hex: String,
    pub selected: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ColorParameter {
    pub(crate) rgba: [f32; 4],
    pub(crate) hue: f32,
    saturation: f32,
}

impl ColorParameter {
    pub(crate) fn new(rgba: [f32; 4]) -> Self {
        let mut parameter = Self {
            rgba: [0.0, 0.0, 0.0, 1.0],
            hue: 0.0,
            saturation: 0.0,
        };
        parameter.set(rgba);
        parameter
    }

    pub(crate) fn set(&mut self, rgba: [f32; 4]) {
        if !rgba.into_iter().all(f32::is_finite) {
            return;
        }
        self.rgba = rgba.map(|value| value.clamp(0.0, 1.0));
        let [hue, saturation, value, _] = rgba_to_hsva(self.rgba);
        if saturation > f32::EPSILON {
            self.hue = hue;
        }
        if value > 0.0 {
            self.saturation = saturation;
        }
    }

    pub(crate) fn hsva(self) -> [f32; 4] {
        let mut hsva = rgba_to_hsva(self.rgba);
        hsva[0] = self.hue;
        hsva[1] = self.saturation;
        hsva
    }

    pub(crate) fn set_hsva(&mut self, hsva: [f32; 4]) {
        self.hue = hsva[0].rem_euclid(1.0);
        self.saturation = hsva[1].clamp(0.0, 1.0);
        self.rgba = hsva_to_rgba(hsva);
    }

    fn channel(self, channel: ColorChannel) -> f32 {
        match channel {
            ColorChannel::Red => self.rgba[0],
            ColorChannel::Green => self.rgba[1],
            ColorChannel::Blue => self.rgba[2],
            ColorChannel::Alpha => self.rgba[3],
            ColorChannel::Hue => self.hue,
            ColorChannel::Saturation => self.saturation,
            ColorChannel::Value => self.rgba[0].max(self.rgba[1]).max(self.rgba[2]),
        }
    }

    pub(crate) fn change(&mut self, channel: ColorChannel, value: f32) {
        let value = value.clamp(0.0, 1.0);
        let [hue, saturation, brightness, alpha] = self.hsva();
        let [red, green, blue, _] = self.rgba;
        match channel {
            ColorChannel::Red => self.set([value, green, blue, alpha]),
            ColorChannel::Green => self.set([red, value, blue, alpha]),
            ColorChannel::Blue => self.set([red, green, value, alpha]),
            ColorChannel::Alpha => self.rgba[3] = value,
            ColorChannel::Hue => self.set_hsva([value, saturation, brightness, alpha]),
            ColorChannel::Saturation => self.set_hsva([hue, value, brightness, alpha]),
            ColorChannel::Value => self.set_hsva([hue, saturation, value, alpha]),
        }
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn format_hex(rgba: [f32; 4]) -> String {
    let [red, green, blue, alpha] = rgba.map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8);
    if alpha == 255 {
        format!("#{red:02X}{green:02X}{blue:02X}")
    } else {
        format!("#{red:02X}{green:02X}{blue:02X}{alpha:02X}")
    }
}

pub(crate) fn parse_hex(text: &str) -> Option<[f32; 4]> {
    let text = text.trim();
    let text = text.strip_prefix('#').unwrap_or(text);
    if !matches!(text.len(), 6 | 8) || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut rgba = [1.0; 4];
    for (index, channel) in rgba.iter_mut().enumerate().take(text.len() / 2) {
        *channel = f32::from(u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?) / 255.0;
    }
    Some(rgba)
}
