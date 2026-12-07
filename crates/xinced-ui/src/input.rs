use sdl2::controller::{Axis, Button};
use sdl2::event::Event;
use sdl2::haptic::Haptic;
use sdl2::joystick::{HatState, Joystick};
use sdl2::keyboard::Keycode;
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionEvent {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    X,
    Y,
    F1,
    F2,
    L1,
    R1,
    L2,
    R2,
    FnHoldToggle,
    VolUp,
    VolDown,
    Select,
    Start,
    QuitCombo,
}

impl ActionEvent {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Up => "Up",
            Self::Down => "Down",
            Self::Left => "Left",
            Self::Right => "Right",
            Self::A => "Confirm (A)",
            Self::B => "Back (B)",
            Self::X => "Menu (X)",
            Self::Y => "View (Y)",
            Self::F1 => "F1 (EQ)",
            Self::F2 => "F2 (Clean DAC)",
            Self::L1 => "L1 (Prev/Vol-)",
            Self::R1 => "R1 (Next/Vol+)",
            Self::L2 => "L2 (Seek-)",
            Self::R2 => "R2 (Seek+)",
            Self::FnHoldToggle => "Fn (Hold Lock)",
            Self::VolUp => "Vol+",
            Self::VolDown => "Vol-",
            Self::Select => "SELECT",
            Self::Start => "START",
            Self::QuitCombo => "Quit App",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputLayoutMode {
    TrimUiBrickPro,
    XboxSwapped,
}

impl InputLayoutMode {
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::TrimUiBrickPro => Self::XboxSwapped,
            Self::XboxSwapped => Self::TrimUiBrickPro,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::TrimUiBrickPro => "TrimUI Brick Pro (Raw)",
            Self::XboxSwapped => "PC / Xbox Swap",
        }
    }
}

const DAS_DELAY: Duration = Duration::from_millis(220);
const ARR_NORMAL: Duration = Duration::from_millis(45);
const ARR_FAST: Duration = Duration::from_millis(22);
const ARR_ACCEL_THRESHOLD: Duration = Duration::from_millis(1200);
const DEBOUNCE_WINDOW: Duration = Duration::from_millis(8);
const AXIS_THRESHOLD: i16 = 16000;

struct RepeatState {
    pressed_at: Instant,
    last_fired: Instant,
}

pub struct InputHandler {
    held: HashMap<ActionEvent, RepeatState>,
    last_release: HashMap<ActionEvent, Instant>,
    haptic: Option<Haptic>,
    _joysticks: Vec<Joystick>,
    pub layout_mode: InputLayoutMode,
    pub last_raw_diag: String,
    shift_held: bool,
    select_held: bool,
    start_held: bool,
}

impl InputHandler {
    pub fn new(sdl_ctx: &sdl2::Sdl) -> Self {
        let mut joysticks = Vec::new();
        let mut haptic = None;

        // Open raw Joysticks directly so we never depend on mismatched SDL GameController DBs
        if let Ok(joy_sub) = sdl_ctx.joystick() {
            joy_sub.set_event_state(true);
            if let Ok(count) = joy_sub.num_joysticks() {
                for id in 0..count {
                    if let Ok(joy) = joy_sub.open(id) {
                        joysticks.push(joy);
                    }
                }
            }
        }

        if let Ok(hap_sub) = sdl_ctx.haptic() {
            if let Ok(h) = hap_sub.open_from_joystick_id(0) {
                haptic = Some(h);
            }
        }

        Self {
            held: HashMap::new(),
            last_release: HashMap::new(),
            haptic,
            _joysticks: joysticks,
            layout_mode: InputLayoutMode::TrimUiBrickPro,
            last_raw_diag: "Press any button to inspect raw code".to_string(),
            shift_held: false,
            select_held: false,
            start_held: false,
        }
    }

    pub fn rumble_light(&mut self) {
        if let Some(h) = self.haptic.as_mut() {
            let _ = h.rumble_play(0.25, 12);
        }
    }

    pub fn handle_sdl_event(&mut self, ev: &Event, out: &mut Vec<ActionEvent>) {
        match ev {
            Event::KeyDown {
                keycode: Some(kc),
                repeat: false,
                ..
            } => {
                if *kc == Keycode::LShift || *kc == Keycode::RShift {
                    self.shift_held = true;
                    return;
                }
                if *kc == Keycode::Escape && self.shift_held {
                    self.last_raw_diag = "Key Shift+Esc -> Quit App".to_string();
                    out.push(ActionEvent::QuitCombo);
                    return;
                }
                if let Some(act) = map_keycode(*kc) {
                    self.last_raw_diag = format!("Key {:?} -> {}", kc, act.label());
                    self.press(act, out);
                } else {
                    self.last_raw_diag = format!("Key {:?} (unmapped)", kc);
                }
            }
            Event::KeyUp {
                keycode: Some(kc), ..
            } => {
                if *kc == Keycode::LShift || *kc == Keycode::RShift {
                    self.shift_held = false;
                    return;
                }
                if let Some(act) = map_keycode(*kc) {
                    self.release(act);
                }
            }
            Event::JoyButtonDown { button_idx, .. } => {
                if *button_idx == 8 {
                    self.select_held = true;
                }
                if *button_idx == 9 {
                    self.start_held = true;
                }
                if self.select_held && self.start_held {
                    self.last_raw_diag = "JoyBtn 8+9 (SELECT+START) -> Quit App".to_string();
                    out.push(ActionEvent::QuitCombo);
                    return;
                }
                if let Some(act) = map_joy_button(*button_idx, self.layout_mode) {
                    self.last_raw_diag = format!("JoyBtn {} -> {}", button_idx, act.label());
                    self.press(act, out);
                } else {
                    self.last_raw_diag = format!("JoyBtn {} (unmapped)", button_idx);
                }
            }
            Event::JoyButtonUp { button_idx, .. } => {
                if *button_idx == 8 {
                    self.select_held = false;
                }
                if *button_idx == 9 {
                    self.start_held = false;
                }
                if let Some(act) = map_joy_button(*button_idx, self.layout_mode) {
                    self.release(act);
                }
            }
            Event::JoyHatMotion { hat_idx, state, .. } => {
                let up = matches!(state, HatState::Up | HatState::LeftUp | HatState::RightUp);
                let down = matches!(
                    state,
                    HatState::Down | HatState::LeftDown | HatState::RightDown
                );
                let left = matches!(state, HatState::Left | HatState::LeftUp | HatState::LeftDown);
                let right = matches!(
                    state,
                    HatState::Right | HatState::RightUp | HatState::RightDown
                );
                if up || down || left || right {
                    self.last_raw_diag = format!("JoyHat {} {:?} -> D-Pad", hat_idx, state);
                }
                self.set_hat(ActionEvent::Up, up, out);
                self.set_hat(ActionEvent::Down, down, out);
                self.set_hat(ActionEvent::Left, left, out);
                self.set_hat(ActionEvent::Right, right, out);
            }
            Event::JoyAxisMotion {
                axis_idx, value, ..
            } => match *axis_idx {
                0 => {
                    if *value < -AXIS_THRESHOLD {
                        self.last_raw_diag = format!("JoyAxis 0 ({value}) -> Left");
                    } else if *value > AXIS_THRESHOLD {
                        self.last_raw_diag = format!("JoyAxis 0 ({value}) -> Right");
                    }
                    self.set_hat(ActionEvent::Left, *value < -AXIS_THRESHOLD, out);
                    self.set_hat(ActionEvent::Right, *value > AXIS_THRESHOLD, out);
                }
                1 => {
                    if *value < -AXIS_THRESHOLD {
                        self.last_raw_diag = format!("JoyAxis 1 ({value}) -> Up");
                    } else if *value > AXIS_THRESHOLD {
                        self.last_raw_diag = format!("JoyAxis 1 ({value}) -> Down");
                    }
                    self.set_hat(ActionEvent::Up, *value < -AXIS_THRESHOLD, out);
                    self.set_hat(ActionEvent::Down, *value > AXIS_THRESHOLD, out);
                }
                2 => {
                    if *value > AXIS_THRESHOLD {
                        self.last_raw_diag = format!("JoyAxis 2 ({value}) -> L2");
                    }
                    self.set_hat(ActionEvent::L2, *value > AXIS_THRESHOLD, out);
                }
                5 => {
                    if *value > AXIS_THRESHOLD {
                        self.last_raw_diag = format!("JoyAxis 5 ({value}) -> R2");
                    }
                    self.set_hat(ActionEvent::R2, *value > AXIS_THRESHOLD, out);
                }
                _ => {}
            },
            // Fallback Controller handlers only fire if a GameController device is externally opened
            Event::ControllerButtonDown { button, .. } if self._joysticks.is_empty() => {
                if *button == Button::Back {
                    self.select_held = true;
                }
                if *button == Button::Start {
                    self.start_held = true;
                }
                if self.select_held && self.start_held {
                    out.push(ActionEvent::QuitCombo);
                    return;
                }
                if let Some(act) = map_controller_button(*button) {
                    self.last_raw_diag = format!("Ctrl {:?} -> {}", button, act.label());
                    self.press(act, out);
                }
            }
            Event::ControllerButtonUp { button, .. } if self._joysticks.is_empty() => {
                if *button == Button::Back {
                    self.select_held = false;
                }
                if *button == Button::Start {
                    self.start_held = false;
                }
                if let Some(act) = map_controller_button(*button) {
                    self.release(act);
                }
            }
            Event::ControllerAxisMotion { axis, value, .. } if self._joysticks.is_empty() => {
                match axis {
                    Axis::LeftX => {
                        self.set_hat(ActionEvent::Left, *value < -AXIS_THRESHOLD, out);
                        self.set_hat(ActionEvent::Right, *value > AXIS_THRESHOLD, out);
                    }
                    Axis::LeftY => {
                        self.set_hat(ActionEvent::Up, *value < -AXIS_THRESHOLD, out);
                        self.set_hat(ActionEvent::Down, *value > AXIS_THRESHOLD, out);
                    }
                    Axis::TriggerLeft => {
                        self.set_hat(ActionEvent::L2, *value > AXIS_THRESHOLD, out);
                    }
                    Axis::TriggerRight => {
                        self.set_hat(ActionEvent::R2, *value > AXIS_THRESHOLD, out);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub fn tick_das_arr(&mut self, out: &mut Vec<ActionEvent>) {
        let now = Instant::now();
        let repeatable = [
            ActionEvent::Up,
            ActionEvent::Down,
            ActionEvent::Left,
            ActionEvent::Right,
        ];
        for act in repeatable {
            if let Some(st) = self.held.get_mut(&act) {
                let held_dur = now.duration_since(st.pressed_at);
                if held_dur < DAS_DELAY {
                    continue;
                }
                let interval = if held_dur >= ARR_ACCEL_THRESHOLD {
                    ARR_FAST
                } else {
                    ARR_NORMAL
                };
                if now.duration_since(st.last_fired) >= interval {
                    st.last_fired = now;
                    out.push(act);
                }
            }
        }
    }

    pub fn trigger_press(&mut self, act: ActionEvent, out: &mut Vec<ActionEvent>) {
        self.press(act, out);
    }

    pub fn trigger_release(&mut self, act: ActionEvent) {
        self.release(act);
    }

    fn set_hat(&mut self, act: ActionEvent, active: bool, out: &mut Vec<ActionEvent>) {
        if active {
            if !self.held.contains_key(&act) {
                self.press(act, out);
            }
        } else if self.held.contains_key(&act) {
            self.release(act);
        }
    }

    fn press(&mut self, act: ActionEvent, out: &mut Vec<ActionEvent>) {
        let now = Instant::now();
        if let Some(last_rel) = self.last_release.get(&act) {
            if now.duration_since(*last_rel) < DEBOUNCE_WINDOW {
                return;
            }
        }
        if !self.held.contains_key(&act) {
            self.held.insert(
                act,
                RepeatState {
                    pressed_at: now,
                    last_fired: now,
                },
            );
            self.rumble_light();
            out.push(act);
        }
    }

    fn release(&mut self, act: ActionEvent) {
        self.held.remove(&act);
        self.last_release.insert(act, Instant::now());
    }
}

const fn map_keycode(kc: Keycode) -> Option<ActionEvent> {
    match kc {
        Keycode::Up => Some(ActionEvent::Up),
        Keycode::Down => Some(ActionEvent::Down),
        Keycode::Left => Some(ActionEvent::Left),
        Keycode::Right => Some(ActionEvent::Right),
        Keycode::Z | Keycode::Return => Some(ActionEvent::A),
        Keycode::X | Keycode::Backspace | Keycode::Escape => Some(ActionEvent::B),
        Keycode::C => Some(ActionEvent::X),
        Keycode::V => Some(ActionEvent::Y),
        Keycode::F1 => Some(ActionEvent::F1),
        Keycode::F2 => Some(ActionEvent::F2),
        Keycode::F3 | Keycode::Mute | Keycode::AudioMute | Keycode::H => {
            Some(ActionEvent::FnHoldToggle)
        }
        Keycode::VolumeUp | Keycode::Plus | Keycode::Equals | Keycode::KpPlus => {
            Some(ActionEvent::VolUp)
        }
        Keycode::VolumeDown | Keycode::Minus | Keycode::KpMinus => Some(ActionEvent::VolDown),
        Keycode::Q => Some(ActionEvent::L1),
        Keycode::E => Some(ActionEvent::R1),
        Keycode::Num1 => Some(ActionEvent::L2),
        Keycode::Num2 => Some(ActionEvent::R2),
        Keycode::Tab => Some(ActionEvent::Select),
        Keycode::Space | Keycode::F10 => Some(ActionEvent::Start),
        _ => None,
    }
}

/// Physical TrimUI Brick Pro raw joystick button mapping (evdev / Linux joydev):
/// - `1` = Physical A (East/Right) -> Confirm (A)
/// - `0` = Physical B (South/Bottom) -> Back (B)
/// - `2` = Physical X (North/Top) -> Context Menu (X)
/// - `3` = Physical Y (West/Left) -> Cycle View (Y)
/// - `4/5/6/7` = L1 / R1 / L2 / R2
/// - `8/9/10` = SELECT / START / MENU
/// - `11..=14` = F1 / F2 / Fn Switch
const fn map_joy_button(btn_idx: u8, mode: InputLayoutMode) -> Option<ActionEvent> {
    match (mode, btn_idx) {
        (InputLayoutMode::TrimUiBrickPro, 1) | (InputLayoutMode::XboxSwapped, 0) => {
            Some(ActionEvent::A)
        }
        (InputLayoutMode::TrimUiBrickPro, 0) | (InputLayoutMode::XboxSwapped, 1) => {
            Some(ActionEvent::B)
        }
        (InputLayoutMode::TrimUiBrickPro, 2) | (InputLayoutMode::XboxSwapped, 3) => {
            Some(ActionEvent::X)
        }
        (InputLayoutMode::TrimUiBrickPro, 3) | (InputLayoutMode::XboxSwapped, 2) => {
            Some(ActionEvent::Y)
        }
        (_, 4) => Some(ActionEvent::L1),
        (_, 5) => Some(ActionEvent::R1),
        (_, 6) => Some(ActionEvent::L2),
        (_, 7) => Some(ActionEvent::R2),
        (_, 8) => Some(ActionEvent::Select),
        (_, 9) => Some(ActionEvent::Start),
        (_, 10) => Some(ActionEvent::X),
        (_, 11) => Some(ActionEvent::F1),
        (_, 12) => Some(ActionEvent::F2),
        (_, 13 | 14) => Some(ActionEvent::FnHoldToggle),
        _ => None,
    }
}

const fn map_controller_button(btn: Button) -> Option<ActionEvent> {
    match btn {
        Button::DPadUp => Some(ActionEvent::Up),
        Button::DPadDown => Some(ActionEvent::Down),
        Button::DPadLeft => Some(ActionEvent::Left),
        Button::DPadRight => Some(ActionEvent::Right),
        Button::B => Some(ActionEvent::A),
        Button::A => Some(ActionEvent::B),
        Button::Y => Some(ActionEvent::X),
        Button::X => Some(ActionEvent::Y),
        Button::LeftShoulder => Some(ActionEvent::L1),
        Button::RightShoulder => Some(ActionEvent::R1),
        Button::Back => Some(ActionEvent::Select),
        Button::Start => Some(ActionEvent::Start),
        Button::Guide => Some(ActionEvent::FnHoldToggle),
        Button::Misc1 => Some(ActionEvent::F1),
        Button::Touchpad => Some(ActionEvent::F2),
        _ => None,
    }
}
