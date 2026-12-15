use serde::{Deserialize, Serialize};

/// Every digital control on the controller. The discriminant is its bit in [`Buttons`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[repr(u8)]
pub enum Button {
    A,
    B,
    X,
    Y,
    Lb,
    Rb,
    Lt,
    Rt,
    View,
    Menu,
    L3,
    R3,
    Guide,
    Share,
    L4,
    R4,
    L5,
    R5,
    Up,
    Down,
    Left,
    Right,
}

impl Button {
    pub const ALL: [Self; 22] = [
        Self::A,
        Self::B,
        Self::X,
        Self::Y,
        Self::Lb,
        Self::Rb,
        Self::Lt,
        Self::Rt,
        Self::View,
        Self::Menu,
        Self::L3,
        Self::R3,
        Self::Guide,
        Self::Share,
        Self::L4,
        Self::R4,
        Self::L5,
        Self::R5,
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
    ];
}

/// Set of pressed buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buttons(u32);

impl Buttons {
    pub const fn contains(self, button: Button) -> bool {
        self.0 & (1 << button as u8) != 0
    }

    pub const fn with(self, button: Button) -> Self {
        Self(self.0 | (1 << button as u8))
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn iter(self) -> impl Iterator<Item = Button> {
        Button::ALL.into_iter().filter(move |b| self.contains(*b))
    }

    pub(crate) fn from_bits(value: u8, map: &[(u8, Button)]) -> Self {
        map.iter()
            .filter(|(mask, _)| value & mask != 0)
            .fold(Self::default(), |set, (_, button)| set.with(*button))
    }

    pub(crate) const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl FromIterator<Button> for Buttons {
    fn from_iter<I: IntoIterator<Item = Button>>(iter: I) -> Self {
        iter.into_iter().fold(Self::default(), Self::with)
    }
}
