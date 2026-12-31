//! Terminal theme with explicit no-color and ASCII fallbacks.
//!
//! Meaning is always carried by text labels (`OK`, `WARN`, `ERR`, `INFO`);
//! colors and glyphs are progressive enhancement only.

use ratatui::style::{Color, Modifier, Style};

/// Glyph set chosen from environment capability.
#[derive(Debug, Clone, Copy)]
pub struct Symbols {
    pub ok: &'static str,
    pub warn: &'static str,
    pub error: &'static str,
    pub info: &'static str,
    pub bullet: &'static str,
    pub selected: &'static str,
    pub spinner: &'static [&'static str],
}

pub const UNICODE: Symbols = Symbols {
    ok: "✓",
    warn: "▲",
    error: "✗",
    info: "ℹ",
    bullet: "•",
    selected: "▸",
    spinner: &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"],
};

pub const ASCII: Symbols = Symbols {
    ok: "[OK]",
    warn: "[!]",
    error: "[X]",
    info: "[i]",
    bullet: "-",
    selected: ">",
    spinner: &["|", "/", "-", "\\"],
};

/// Color palette (all ANSI, safe on dark terminals).
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub color: bool,
    pub symbols: Symbols,
    pub title: Color,
    pub accent: Color,
    pub text: Color,
    pub muted: Color,
    pub border: Color,
    pub ok: Color,
    pub warn: Color,
    pub error: Color,
    pub info: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Self::detect()
    }
}

impl Theme {
    /// Detect `NO_COLOR`, `AGENTFIT_NO_COLOR`, `AGENTFIT_ASCII` and `TERM=dumb`.
    pub fn detect() -> Self {
        let no_color = std::env::var_os("NO_COLOR").is_some()
            || std::env::var_os("AGENTFIT_NO_COLOR").is_some()
            || std::env::var("TERM").map(|t| t == "dumb").unwrap_or(false);
        let ascii = std::env::var_os("AGENTFIT_ASCII").is_some() || no_color;
        let symbols = if ascii { ASCII } else { UNICODE };
        if no_color {
            Theme {
                color: false,
                symbols,
                title: Color::Reset,
                accent: Color::Reset,
                text: Color::Reset,
                muted: Color::Reset,
                border: Color::Reset,
                ok: Color::Reset,
                warn: Color::Reset,
                error: Color::Reset,
                info: Color::Reset,
            }
        } else {
            Theme {
                color: true,
                symbols,
                title: Color::Cyan,
                accent: Color::Magenta,
                text: Color::Gray,
                muted: Color::DarkGray,
                border: Color::DarkGray,
                ok: Color::Green,
                warn: Color::Yellow,
                error: Color::Red,
                info: Color::Blue,
            }
        }
    }

    pub fn styled(&self, color: Color) -> Style {
        if self.color {
            Style::default().fg(color)
        } else {
            Style::default()
        }
    }

    pub fn bold(&self, color: Color) -> Style {
        let base = self.styled(color);
        if self.color {
            base.add_modifier(Modifier::BOLD)
        } else {
            Style::default().add_modifier(Modifier::BOLD)
        }
    }

    pub fn title_style(&self) -> Style {
        self.bold(self.title)
    }
}
