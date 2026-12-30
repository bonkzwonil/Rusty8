//! Switches and keys, and what they do to a machine.

use rusty8_core::panel::Key;
use rusty8_core::Machine;

/// Position of the switches that stay where they are put.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Switches {
    pub sr: u16,
    pub df: u8,
    pub ifl: u8,
    pub sing_step: bool,
    pub sing_inst: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    /// A switch was moved; the new position of all of them
    Switches(Switches),
    /// START, LOAD ADD, DEP, EXAM, CONT or STOP was pressed
    Key(Key),
    /// The user wants to leave the panel (Esc, q, Ctrl-C, Ctrl-E)
    Leave,
}

/// Places in the switch row, from the left: 3 DF, 3 IF, 12 SR, 6 keys, SING STEP, SING INST.
pub(crate) const COUNT: usize = 26;
pub(crate) const KEYS: usize = 18;
pub(crate) const STEP: usize = 24;
pub(crate) const INST: usize = 25;
pub(crate) const KEY: [Key; 6] = [Key::Start, Key::LoadAdd, Key::Dep, Key::Exam, Key::Cont, Key::Stop];

impl Switches {
    pub fn single(&self) -> bool {
        self.sing_step || self.sing_inst
    }

    /// What CONT does: one memory cycle, one instruction, or run.
    fn cont_key(&self) -> Key {
        match (self.sing_step, self.sing_inst) {
            (true, _) => Key::SingStep,
            (_, true) => Key::SingInst,
            _ => Key::Cont,
        }
    }

    pub(crate) fn get(&self, id: usize) -> bool {
        match id {
            0..=2 => self.df >> (2 - id) & 1 != 0,
            3..=5 => self.ifl >> (5 - id) & 1 != 0,
            6..=17 => self.sr >> (17 - id) & 1 != 0,
            STEP => self.sing_step,
            INST => self.sing_inst,
            _ => false,
        }
    }

    pub(crate) fn toggle(&mut self, id: usize) {
        match id {
            0..=2 => self.df ^= 1 << (2 - id),
            3..=5 => self.ifl ^= 1 << (5 - id),
            6..=17 => self.sr ^= 1 << (17 - id),
            STEP => self.sing_step ^= true,
            INST => self.sing_inst ^= true,
            _ => {}
        }
    }

    /// An octal digit moves in from the right, into the field that place `id` belongs to.
    pub(crate) fn digit(&mut self, id: usize, d: u8) {
        match id {
            0..=2 => self.df = d,
            3..=5 => self.ifl = d,
            _ => self.sr = (self.sr << 3 | d as u16) & 0o7777,
        }
    }

    /// Do to the machine what the event means.
    pub fn apply(&self, event: Event, m: &mut Machine) {
        match event {
            Event::Switches(s) => {
                m.sr = s.sr;
                m.sw_df = s.df;
                m.sw_if = s.ifl;
                if s.single() {
                    m.key(Key::Stop);
                }
            }
            Event::Key(Key::Start) if self.single() => [Key::Start, Key::Stop, self.cont_key()].into_iter().for_each(|k| m.key(k)),
            Event::Key(Key::Cont) => m.key(self.cont_key()),
            Event::Key(k) => m.key(k),
            Event::Leave => {}
        }
    }
}
