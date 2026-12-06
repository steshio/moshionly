//! Repeating an action: a number of times, or forever, back and forth, with
//! a pause between.
//!
//! The settings live on [`Timing`](super::Timing), so every action with a
//! length has them. [`Cycles`] is the arithmetic: where a moment falls among
//! the plays of an action.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// How many times an action plays.
///
/// In files this is a whole number, or the word `"forever"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    /// Plays this many times in all; 1 is once.
    Times(u32),
    /// Plays again and again until the end of the scene.
    Forever,
}

impl Default for Repeat {
    fn default() -> Self {
        Repeat::Times(1)
    }
}

impl Repeat {
    /// How many plays there are, or `None` for forever. A count of 0 is
    /// read as 1: an action always plays once.
    pub fn count(self) -> Option<u64> {
        match self {
            Repeat::Times(times) => Some(u64::from(times.max(1))),
            Repeat::Forever => None,
        }
    }

    /// Whether the action plays only once.
    pub fn is_once(self) -> bool {
        self.count() == Some(1)
    }
}

impl Serialize for Repeat {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Repeat::Times(times) => serializer.serialize_u32(*times),
            Repeat::Forever => serializer.serialize_str("forever"),
        }
    }
}

impl<'de> Deserialize<'de> for Repeat {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RepeatVisitor;

        impl Visitor<'_> for RepeatVisitor {
            type Value = Repeat;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a number of plays (a whole number) or \"forever\"")
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Repeat, E> {
                u32::try_from(value)
                    .map(Repeat::Times)
                    .map_err(|_| E::custom("that is more plays than can be counted"))
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Repeat, E> {
                // A negative count is read as 0, which validation refuses
                // with a message of its own.
                self.visit_u64(value.max(0) as u64)
            }

            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Repeat, E> {
                if value.fract() == 0.0 && value >= 0.0 {
                    self.visit_u64(value as u64)
                } else {
                    Err(E::invalid_value(de::Unexpected::Float(value), &self))
                }
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Repeat, E> {
                if value.eq_ignore_ascii_case("forever") {
                    Ok(Repeat::Forever)
                } else {
                    Err(E::invalid_value(de::Unexpected::Str(value), &self))
                }
            }
        }

        deserializer.deserialize_any(RepeatVisitor)
    }
}

impl JsonSchema for Repeat {
    fn schema_name() -> Cow<'static, str> {
        "Repeat".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "How many times an action plays: a whole number, or \"forever\".",
            "anyOf": [
                {
                    "description": "Plays this many times in all; 1 plays once.",
                    "type": "integer",
                    "minimum": 1
                },
                {
                    "description": "Plays again and again until the end of the scene.",
                    "const": "forever"
                }
            ]
        })
    }
}

/// The plays of a repeating action in time.
///
/// An action that plays several times has one *play* after the other, each
/// [`length`](Self::length) long with [`gap`](Self::gap) between. Time is
/// worked out in the frame of the first play: a moment in a later play is
/// matched with the moment of the first play it looks like, which is the
/// same one for a play that runs forward and the mirrored one for a play
/// that runs back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cycles {
    /// When the first play starts, in milliseconds.
    pub start: f64,
    /// How long one play lasts, in milliseconds. More than 0.
    pub length: f64,
    /// The pause between one play and the next, in milliseconds. 0 or more.
    pub gap: f64,
    /// How many plays there are.
    pub plays: Repeat,
    /// Whether every other play runs backwards.
    pub alternate: bool,
}

/// Where a moment falls among the plays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moment {
    /// How many plays came before the one this moment is in. For a moment
    /// after the last play, that is all but the last.
    pub before: u64,
    /// The matching moment in the frame of the first play, between `start`
    /// and `start + length`. In a play that runs backwards it is mirrored.
    /// In a pause it is where the play before it ended; before the start,
    /// the moment itself.
    pub local: f64,
    /// Whether a play is under way: not before the start, in a pause or
    /// after the last play. The very end of a play counts as under way.
    pub playing: bool,
}

/// One play of a repeating action.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Play {
    /// When it starts, in milliseconds.
    pub start: f64,
    /// When it ends, in milliseconds.
    pub end: f64,
    /// Whether it runs backwards.
    pub backwards: bool,
}

/// The most plays [`Cycles::plays_until`] lists, so that a very short action
/// that repeats forever cannot make a list of millions.
pub const MOST_PLAYS_LISTED: usize = 20_000;

impl Cycles {
    /// The time from the start of one play to the start of the next.
    pub fn period(&self) -> f64 {
        self.length + self.gap
    }

    /// When the last play ends, or `None` when there is no last one.
    pub fn last_end(&self) -> Option<f64> {
        let plays = self.plays.count()?;
        Some(self.start + self.period() * (plays - 1) as f64 + self.length)
    }

    /// Where `time` falls among the plays.
    pub fn moment(&self, time: f64) -> Moment {
        let elapsed = time - self.start;
        if elapsed < 0.0 || elapsed.is_nan() {
            return Moment {
                before: 0,
                local: time,
                playing: false,
            };
        }
        let period = self.period();
        let mut before = (elapsed / period).floor() as u64;
        let mut inside = elapsed - before as f64 * period;
        if let Some(plays) = self.plays.count()
            && before >= plays
        {
            // After the last play: it holds where it ended.
            before = plays - 1;
            inside = elapsed - before as f64 * period;
        }
        let playing = inside <= self.length;
        let inside = inside.clamp(0.0, self.length);
        let backwards = self.alternate && before % 2 == 1;
        Moment {
            before,
            local: self.start
                + if backwards {
                    self.length - inside
                } else {
                    inside
                },
            playing,
        }
    }

    /// The plays that start before `limit`, in order, at most
    /// [`MOST_PLAYS_LISTED`] of them.
    pub fn plays_until(&self, limit: f64) -> impl Iterator<Item = Play> + '_ {
        let count = self.plays.count().unwrap_or(u64::MAX);
        (0..count)
            .map(|index| {
                let start = self.start + self.period() * index as f64;
                Play {
                    start,
                    end: start + self.length,
                    backwards: self.alternate && index % 2 == 1,
                }
            })
            .take_while(move |play| play.start < limit)
            .take(MOST_PLAYS_LISTED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plays_of(plays: Repeat, alternate: bool, gap: f64) -> Cycles {
        Cycles {
            start: 1000.0,
            length: 500.0,
            gap,
            plays,
            alternate,
        }
    }

    #[test]
    fn a_repeat_is_a_number_or_the_word_forever() {
        let read = |text: &str| serde_json::from_str::<Repeat>(text);
        assert_eq!(read("3").unwrap(), Repeat::Times(3));
        assert_eq!(read("3.0").unwrap(), Repeat::Times(3));
        assert_eq!(read("\"forever\"").unwrap(), Repeat::Forever);
        assert_eq!(read("\"Forever\"").unwrap(), Repeat::Forever);
        assert!(read("2.5").is_err());
        assert!(read("\"always\"").is_err());
        assert!(read("true").is_err());
        assert_eq!(serde_json::to_string(&Repeat::Times(4)).unwrap(), "4");
        assert_eq!(
            serde_json::to_string(&Repeat::Forever).unwrap(),
            "\"forever\""
        );
    }

    #[test]
    fn plays_run_one_after_the_other() {
        let cycles = plays_of(Repeat::Times(3), false, 0.0);
        let at = |time: f64| cycles.moment(time);
        // Before the start nothing plays.
        assert!(!at(900.0).playing);
        assert_eq!(at(900.0).local, 900.0);
        // The first play.
        assert_eq!((at(1000.0).before, at(1000.0).local), (0, 1000.0));
        assert_eq!((at(1250.0).before, at(1250.0).local), (0, 1250.0));
        // The second play starts over: the same local moments.
        assert_eq!((at(1500.0).before, at(1500.0).local), (1, 1000.0));
        assert_eq!((at(1750.0).before, at(1750.0).local), (1, 1250.0));
        assert_eq!((at(2250.0).before, at(2250.0).local), (2, 1250.0));
        // After the third and last play it holds where it ended.
        assert_eq!((at(2500.0).before, at(2500.0).local), (2, 1500.0));
        assert_eq!((at(9000.0).before, at(9000.0).local), (2, 1500.0));
        assert!(!at(9000.0).playing);
        assert_eq!(cycles.last_end(), Some(2500.0));
    }

    #[test]
    fn forever_has_no_last_play() {
        let cycles = plays_of(Repeat::Forever, false, 0.0);
        assert_eq!(cycles.last_end(), None);
        let moment = cycles.moment(1000.0 + 500.0 * 1000.0 + 125.0);
        assert_eq!((moment.before, moment.local), (1000, 1125.0));
        assert!(moment.playing);
    }

    #[test]
    fn back_and_forth_mirrors_every_other_play() {
        let cycles = plays_of(Repeat::Times(3), true, 0.0);
        let at = |time: f64| cycles.moment(time).local;
        assert_eq!(at(1100.0), 1100.0);
        // The second play runs back: a quarter in is three quarters of the
        // way along the first play.
        assert_eq!(at(1500.0), 1500.0);
        assert_eq!(at(1625.0), 1375.0);
        assert_eq!(at(1999.0), 1001.0);
        // The third runs forward again.
        assert_eq!(at(2125.0), 1125.0);
    }

    #[test]
    fn a_gap_holds_where_the_play_before_ended() {
        let cycles = plays_of(Repeat::Times(3), false, 200.0);
        let at = |time: f64| cycles.moment(time);
        // The first play ends at 1500; the second starts at 1700.
        assert_eq!(at(1500.0).local, 1500.0);
        assert!(at(1500.0).playing);
        assert_eq!((at(1600.0).before, at(1600.0).local), (0, 1500.0));
        assert!(!at(1600.0).playing);
        assert_eq!((at(1700.0).before, at(1700.0).local), (1, 1000.0));
        assert!(at(1700.0).playing);
        assert_eq!(cycles.last_end(), Some(1000.0 + 700.0 * 2.0 + 500.0));
        // A pause after a play that ran back holds where that one ended:
        // at the start.
        let back = plays_of(Repeat::Times(3), true, 200.0);
        assert_eq!(back.moment(2300.0).local, 1000.0);
        assert!(!back.moment(2300.0).playing);
    }

    #[test]
    fn plays_are_listed_up_to_a_limit() {
        let cycles = plays_of(Repeat::Forever, true, 100.0);
        let plays: Vec<Play> = cycles.plays_until(2900.0).collect();
        assert_eq!(plays.len(), 4);
        assert_eq!((plays[1].start, plays[1].end), (1600.0, 2100.0));
        assert_eq!(
            plays.iter().map(|p| p.backwards).collect::<Vec<_>>(),
            [false, true, false, true]
        );
        let finite = plays_of(Repeat::Times(2), false, 0.0);
        assert_eq!(finite.plays_until(100_000.0).count(), 2);
        // A tiny action that never stops does not make a huge list.
        let tiny = Cycles {
            length: 0.001,
            ..cycles
        };
        assert_eq!(tiny.plays_until(1e12).count(), MOST_PLAYS_LISTED);
    }
}
