//! Pointer gestures for a background guest: a click, a drag and the wheel, each as a list of steps
//! that the QEMU monitor and the Apple helper replay in order.
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Middle,
    Right,
}

impl PointerButton {
    pub const NAMES: [&str; 3] = ["left", "middle", "right"];
    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

impl FromStr for PointerButton {
    type Err = String;
    fn from_str(name: &str) -> Result<Self, String> {
        [Self::Left, Self::Middle, Self::Right]
            .into_iter()
            .find(|button| button.name() == name)
            .ok_or_else(|| format!("Choose a pointer button from {}", Self::NAMES.join(", ")))
    }
}

/// One thing the pointer does. Positions are pixels of the guest display from its top left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerStep {
    Move(u16, u16),
    Button(PointerButton, bool),
    /// One notch of the wheel, down when true.
    Wheel(bool),
}

/// How long a step is left to take effect before the next one.
pub const STEP_PAUSE: std::time::Duration = std::time::Duration::from_millis(50);
/// Most presses [`click`] makes at one point: a triple click selects a line or paragraph.
pub const CLICK_LIMIT: u8 = 3;
/// Most wheel notches [`scroll`] turns in one call.
pub const SCROLL_LIMIT: u32 = 30;
/// Positions a [`drag`] passes through after the press, the last being its end, so a guest sees
/// the pointer travel and not jump.
const DRAG_POINTS: i32 = 8;

/// Press and release `button` `count` times at one point.
pub fn click(x: u16, y: u16, button: PointerButton, count: u8) -> Result<Vec<PointerStep>, String> {
    if !(1..=CLICK_LIMIT).contains(&count) {
        return Err(format!("Click between 1 and {CLICK_LIMIT} times"));
    }
    let presses = (0..count).flat_map(|_| [PointerStep::Button(button, true), PointerStep::Button(button, false)]);
    Ok(std::iter::once(PointerStep::Move(x, y)).chain(presses).collect())
}

/// Press the primary button at `from`, move to `to` and release there.
pub fn drag(from: (u16, u16), to: (u16, u16)) -> Result<Vec<PointerStep>, String> {
    if from == to {
        return Err("A drag needs two different points".into());
    }
    let between = |start: u16, end: u16, point: i32| {
        let at = i32::from(start) + (i32::from(end) - i32::from(start)) * point / DRAG_POINTS;
        // Always between two u16 values.
        u16::try_from(at).unwrap_or(end)
    };
    let mut steps = vec![PointerStep::Move(from.0, from.1), PointerStep::Button(PointerButton::Left, true)];
    steps.extend(
        (1..=DRAG_POINTS).map(|point| PointerStep::Move(between(from.0, to.0, point), between(from.1, to.1, point))),
    );
    steps.push(PointerStep::Button(PointerButton::Left, false));
    Ok(steps)
}

/// Turn the wheel over a point: `notches` down when positive, up when negative.
pub fn scroll(x: u16, y: u16, notches: i32) -> Result<Vec<PointerStep>, String> {
    if notches == 0 || notches.unsigned_abs() > SCROLL_LIMIT {
        return Err(format!("Scroll between 1 and {SCROLL_LIMIT} notches, down when positive and up when negative"));
    }
    let turns = (0..notches.unsigned_abs()).map(|_| PointerStep::Wheel(notches > 0));
    Ok(std::iter::once(PointerStep::Move(x, y)).chain(turns).collect())
}

/// Refuse a gesture with any position outside a display `width` by `height` pixels, before its first step.
pub fn inside(steps: &[PointerStep], width: usize, height: usize) -> Result<(), String> {
    let outside = |step: &PointerStep| matches!(*step, PointerStep::Move(x, y) if usize::from(x) >= width || usize::from(y) >= height);
    if steps.iter().any(outside) {
        return Err(format!("The point is outside the guest display of {width} by {height} pixels"));
    }
    Ok(())
}

#[test]
fn gestures_press_and_release_in_order_inside_the_display() {
    use PointerButton::{Left, Right};
    use PointerStep::{Button, Move, Wheel};
    assert_eq!(click(5, 6, Left, 1).unwrap(), [Move(5, 6), Button(Left, true), Button(Left, false)]);
    let double = click(5, 6, Right, 2).unwrap();
    assert_eq!(
        double,
        [Move(5, 6), Button(Right, true), Button(Right, false), Button(Right, true), Button(Right, false)]
    );
    assert!(click(5, 6, Left, 0).is_err());
    assert!(click(5, 6, Left, CLICK_LIMIT + 1).is_err());

    // A drag presses at its start, releases at its end and never leaves the box between them,
    // in either direction.
    for (from, to) in [((10, 700), (900, 20)), ((900, 20), (10, 700)), ((3, 3), (4, 3))] {
        let steps = drag(from, to).unwrap();
        assert_eq!(steps[..2], [Move(from.0, from.1), Button(Left, true)]);
        assert_eq!(steps[steps.len() - 2..], [Move(to.0, to.1), Button(Left, false)]);
        assert!(steps.len() > 4, "the pointer travels");
        let within = |value: u16, a: u16, b: u16| (a.min(b)..=a.max(b)).contains(&value);
        assert!(steps.iter().all(|step| match *step {
            Move(x, y) => within(x, from.0, to.0) && within(y, from.1, to.1),
            _ => true,
        }));
    }
    assert!(drag((7, 7), (7, 7)).is_err());

    assert_eq!(scroll(1, 2, 2).unwrap(), [Move(1, 2), Wheel(true), Wheel(true)]);
    assert_eq!(scroll(1, 2, -1).unwrap(), [Move(1, 2), Wheel(false)]);
    for refused in [0, 31, -31, i32::MIN] {
        assert!(scroll(1, 2, refused).is_err(), "{refused}");
    }

    assert!(inside(&click(1279, 799, Left, 1).unwrap(), 1280, 800).is_ok());
    assert!(inside(&click(1280, 0, Left, 1).unwrap(), 1280, 800).is_err());
    assert!(inside(&drag((0, 0), (10, 800)).unwrap(), 1280, 800).unwrap_err().contains("1280 by 800"));
    assert!("middle".parse::<PointerButton>().is_ok());
    assert!("primary".parse::<PointerButton>().is_err());
}
