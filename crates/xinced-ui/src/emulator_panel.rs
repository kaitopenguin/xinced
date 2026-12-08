use crate::input::ActionEvent;
use crate::text::{FontEngine, FontFace};
use crate::theme::{
    draw_rounded_border, fill_rounded_rect_aa, ACCENT_AMBER, ACCENT_CYAN, ACCENT_PURPLE, BG_CARD,
    BG_ELEVATED, TEXT_DIM, TEXT_MUTED, TEXT_PRIMARY,
};
use crate::ui::WIN_W;
use sdl2::pixels::Color;
use sdl2::rect::Rect;
use sdl2::render::Canvas;
use sdl2::video::Window;

pub const PANEL_W: i32 = 320;

#[derive(Debug, Clone, Copy)]
pub struct EmuButton {
    pub action: ActionEvent,
    pub label: &'static str,
    pub sublabel: &'static str,
    pub rect: Rect,
    pub accent: Option<Color>,
    pub round: bool,
}

#[must_use]
pub fn build_buttons() -> Vec<EmuButton> {
    let px = WIN_W; // 1024
    vec![
        // Shoulder buttons (L2/L1 | R1/R2)
        EmuButton {
            action: ActionEvent::L2,
            label: "L2",
            sublabel: "1",
            rect: Rect::new(px + 20, 74, 62, 34),
            accent: None,
            round: false,
        },
        EmuButton {
            action: ActionEvent::L1,
            label: "L1",
            sublabel: "Q",
            rect: Rect::new(px + 88, 74, 62, 34),
            accent: None,
            round: false,
        },
        EmuButton {
            action: ActionEvent::R1,
            label: "R1",
            sublabel: "E",
            rect: Rect::new(px + 170, 74, 62, 34),
            accent: None,
            round: false,
        },
        EmuButton {
            action: ActionEvent::R2,
            label: "R2",
            sublabel: "2",
            rect: Rect::new(px + 238, 74, 62, 34),
            accent: None,
            round: false,
        },
        // D-Pad (Left side of console)
        EmuButton {
            action: ActionEvent::Up,
            label: "▲",
            sublabel: "",
            rect: Rect::new(px + 62, 162, 44, 44),
            accent: None,
            round: false,
        },
        EmuButton {
            action: ActionEvent::Down,
            label: "▼",
            sublabel: "",
            rect: Rect::new(px + 62, 254, 44, 44),
            accent: None,
            round: false,
        },
        EmuButton {
            action: ActionEvent::Left,
            label: "◀",
            sublabel: "",
            rect: Rect::new(px + 16, 208, 44, 44),
            accent: None,
            round: false,
        },
        EmuButton {
            action: ActionEvent::Right,
            label: "▶",
            sublabel: "",
            rect: Rect::new(px + 108, 208, 44, 44),
            accent: None,
            round: false,
        },
        // Nintendo A/B/X/Y Face Buttons (Right side of console)
        EmuButton {
            action: ActionEvent::X,
            label: "X",
            sublabel: "Menu",
            rect: Rect::new(px + 214, 162, 46, 46),
            accent: Some(ACCENT_CYAN),
            round: true,
        },
        EmuButton {
            action: ActionEvent::Y,
            label: "Y",
            sublabel: "View",
            rect: Rect::new(px + 166, 208, 46, 46),
            accent: Some(ACCENT_PURPLE),
            round: true,
        },
        EmuButton {
            action: ActionEvent::A,
            label: "A",
            sublabel: "OK",
            rect: Rect::new(px + 260, 208, 46, 46),
            accent: Some(Color::RGB(74, 222, 128)),
            round: true,
        },
        EmuButton {
            action: ActionEvent::B,
            label: "B",
            sublabel: "Back",
            rect: Rect::new(px + 214, 254, 46, 46),
            accent: Some(Color::RGB(248, 113, 113)),
            round: true,
        },
        // F1 / F2 small round buttons below screen
        EmuButton {
            action: ActionEvent::F1,
            label: "F1",
            sublabel: "EQ / DSP",
            rect: Rect::new(px + 34, 344, 116, 42),
            accent: Some(ACCENT_PURPLE),
            round: false,
        },
        EmuButton {
            action: ActionEvent::F2,
            label: "F2",
            sublabel: "Screen Off",
            rect: Rect::new(px + 170, 344, 116, 42),
            accent: None,
            round: false,
        },
        // SELECT / START
        EmuButton {
            action: ActionEvent::Select,
            label: "SELECT",
            sublabel: "Sort/Find",
            rect: Rect::new(px + 34, 404, 116, 44),
            accent: None,
            round: false,
        },
        EmuButton {
            action: ActionEvent::Start,
            label: "START",
            sublabel: "BG Mode",
            rect: Rect::new(px + 170, 404, 116, 44),
            accent: None,
            round: false,
        },
        // Fn HOLD Switch
        EmuButton {
            action: ActionEvent::FnHoldToggle,
            label: "Fn HOLD",
            sublabel: "Lock Keys",
            rect: Rect::new(px + 34, 468, 252, 42),
            accent: Some(ACCENT_AMBER),
            round: false,
        },
        // SELECT + START (Quit Daemon + UI)
        EmuButton {
            action: ActionEvent::QuitCombo,
            label: "SELECT + START",
            sublabel: "Stop Audio & Exit All",
            rect: Rect::new(px + 34, 528, 252, 42),
            accent: Some(Color::RGB(239, 68, 68)),
            round: false,
        },
    ]
}

#[must_use]
pub fn hit_test(buttons: &[EmuButton], mx: i32, my: i32) -> Option<ActionEvent> {
    buttons
        .iter()
        .find(|b| {
            mx >= b.rect.x()
                && mx < b.rect.x() + b.rect.width() as i32
                && my >= b.rect.y()
                && my < b.rect.y() + b.rect.height() as i32
        })
        .map(|b| b.action)
}

pub fn render_panel<'a>(
    canvas: &mut Canvas<Window>,
    fonts: &mut FontEngine<'a>,
    buttons: &[EmuButton],
    hovered: Option<ActionEvent>,
    pressed: Option<ActionEvent>,
    hold_locked: bool,
) {
    let px = WIN_W;
    canvas.set_clip_rect(None);

    // Panel background
    canvas.set_draw_color(Color::RGB(11, 12, 15));
    let _ = canvas.fill_rect(Rect::new(px, 0, PANEL_W as u32, 768));

    // Subtle vertical divider
    canvas.set_draw_color(Color::RGBA(255, 255, 255, 22));
    let _ = canvas.fill_rect(Rect::new(px, 0, 1, 768));

    // Header
    fonts.draw_text(
        canvas,
        FontFace::InterBold,
        16,
        "TrimUI Brick Pro",
        px + 22,
        20,
        TEXT_PRIMARY,
    );
    fonts.draw_text(
        canvas,
        FontFace::JetBrainsMono,
        11,
        "MOUSE SIMULATOR",
        px + 22,
        44,
        ACCENT_CYAN,
    );

    // Console body frame behind D-pad & Face buttons
    fill_rounded_rect_aa(canvas, px + 10, 134, PANEL_W - 20, 188, 16, BG_ELEVATED);
    draw_rounded_border(
        canvas,
        px + 10,
        134,
        PANEL_W - 20,
        188,
        16,
        Color::RGBA(255, 255, 255, 20),
    );
    // D-pad center hub
    fill_rounded_rect_aa(canvas, px + 62, 208, 44, 44, 6, BG_CARD);

    for btn in buttons {
        let is_pressed = pressed == Some(btn.action);
        let is_hovered = hovered == Some(btn.action);
        let is_hold_active = btn.action == ActionEvent::FnHoldToggle && hold_locked;

        let bg = if is_pressed || is_hold_active {
            btn.accent.unwrap_or(ACCENT_PURPLE)
        } else if is_hovered {
            Color::RGB(44, 47, 58)
        } else {
            BG_CARD
        };

        let radius = if btn.round {
            (btn.rect.width() / 2) as i32
        } else {
            10
        };

        fill_rounded_rect_aa(
            canvas,
            btn.rect.x(),
            btn.rect.y(),
            btn.rect.width() as i32,
            btn.rect.height() as i32,
            radius,
            bg,
        );
        if !is_pressed && !is_hold_active {
            draw_rounded_border(
                canvas,
                btn.rect.x(),
                btn.rect.y(),
                btn.rect.width() as i32,
                btn.rect.height() as i32,
                radius,
                Color::RGBA(255, 255, 255, if is_hovered { 42 } else { 18 }),
            );
        }

        let text_col = if is_pressed || is_hold_active {
            Color::RGB(14, 15, 18)
        } else if let Some(acc) = btn.accent {
            acc
        } else {
            TEXT_PRIMARY
        };

        if btn.round {
            fonts.draw_text_centered_xy(
                canvas,
                FontFace::InterBold,
                16,
                btn.label,
                btn.rect.x(),
                btn.rect.y(),
                btn.rect.width() as i32,
                btn.rect.height() as i32,
                text_col,
            );
        } else if btn.sublabel.is_empty() {
            fonts.draw_text_centered_xy(
                canvas,
                FontFace::InterBold,
                15,
                btn.label,
                btn.rect.x(),
                btn.rect.y(),
                btn.rect.width() as i32,
                btn.rect.height() as i32,
                text_col,
            );
        } else {
            fonts.draw_text_centered_y(
                canvas,
                FontFace::InterSemiBold,
                13,
                btn.label,
                btn.rect.x() + 12,
                btn.rect.y() + 4,
                18,
                text_col,
            );
            fonts.draw_text_centered_y(
                canvas,
                FontFace::InterRegular,
                11,
                btn.sublabel,
                btn.rect.x() + 12,
                btn.rect.y() + 22,
                17,
                if is_pressed || is_hold_active {
                    Color::RGB(20, 22, 28)
                } else {
                    TEXT_MUTED
                },
            );
        }
    }

    // Bottom quick legend
    fonts.draw_text(
        canvas,
        FontFace::InterSemiBold,
        12,
        "Click buttons or use keyboard",
        px + 24,
        604,
        TEXT_MUTED,
    );
    let tips = [
        "D-Pad / Arrows : Move & Seek",
        "A (Z) / B (X)  : Confirm / Back",
        "Y (V)          : Split / Lyrics / Tape",
        "X (C)          : Context & Rescan",
        "F1 / F2        : EQ & Screen Off",
    ];
    for (i, tip) in tips.iter().enumerate() {
        fonts.draw_text(
            canvas,
            FontFace::JetBrainsMono,
            11,
            tip,
            px + 24,
            630 + i as i32 * 22,
            TEXT_DIM,
        );
    }
}
