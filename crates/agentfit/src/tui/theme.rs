//! Terminal theme with explicit no-color and ASCII fallbacks.
//!
//! Contrast strategy: primary text uses the terminal's default foreground
//! (`Color::Reset`), so it stays readable on both dark and light backgrounds.
//! Secondary metadata uses the `DIM` attribute rather than a fixed dark-gray
//! palette color. Semantic colors are reserved for status only. Selection is
//! rendered with `REVERSED`, producing a solid highlight bar from the
//! terminal's own foreground/background — unmistakable on any theme.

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

/// Semantic palette. `text`/`muted` intentionally resolve to the terminal
/// default foreground; use the dedicated style helpers for DIM/reverse.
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
                // Bright, conventional ANSI that stays legible on dark backgrounds
                // and remains distinguishable on light ones when bold.
                title: Color::Cyan,
                accent: Color::Magenta,
                text: Color::Reset,
                muted: Color::Reset,
                border: Color::DarkGray,
                ok: Color::Green,
                warn: Color::Yellow,
                error: Color::Red,
                info: Color::Cyan,
            }
        }
    }

    /// Primary readable text (terminal default foreground).
    pub fn text_style(&self) -> Style {
        Style::default().fg(self.text)
    }

    /// Secondary metadata: default foreground with DIM (background-adaptive).
    pub fn muted_style(&self) -> Style {
        let base = Style::default().fg(self.muted);
        if self.color {
            base.add_modifier(Modifier::DIM)
        } else {
            // DIM is ignored by some dumb terminals; underline-free but still
            // subordinate via no bold. Keep plain.
            base
        }
    }

    /// Semantic colored text.
    pub fn styled(&self, color: Color) -> Style {
        if self.color {
            Style::default().fg(color)
        } else {
            Style::default()
        }
    }

    /// Bold semantic/title text.
    pub fn bold(&self, color: Color) -> Style {
        let base = self.styled(color);
        base.add_modifier(Modifier::BOLD)
    }

    /// Brand wordmark style.
    pub fn wordmark(&self) -> Style {
        self.bold(self.title).add_modifier(Modifier::BOLD)
    }

    pub fn title_style(&self) -> Style {
        self.bold(self.title)
    }

    /// Solid, background-independent selection bar. REVERSED swaps the
    /// terminal's own foreground/background, so it stays visible on any theme.
    pub fn selection(&self) -> Style {
        Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
    }
}
