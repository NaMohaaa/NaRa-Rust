use super::NORMAL;

/// The time until about 95 % of a change is done.
const RISE_SECONDS: f64 = 2.0;
const CALM_SECONDS: f64 = 8.0;
/// Some percent are always in use, and long before 100 % a PC is busy.
const IDLE: f64 = 0.05;
const BUSY: f64 = 0.80;
/// Smaller changes of the load are left alone.
const UNIMPORTANT: f64 = 0.06;
/// How long the loop of the film takes.
const CALM_LOOP: f64 = 3.2;
const NORMAL_LOOP: f64 = 2.4;
const WILD_LOOP: f64 = 1.7;
/// After a pause the fire goes on where it was instead of jumping.
const LONGEST_STEP: f64 = 0.25;

/// Turns how hard the PC works into a fire that flares up quickly, calms down slowly and does not twitch at every little change.
#[derive(Clone, Copy, Debug)]
pub struct Mood {
    strength: f64,
    moment: f64,
    aim: f64,
}

impl Default for Mood {
    fn default() -> Self {
        Self {
            strength: NORMAL,
            moment: 0.0,
            aim: NORMAL,
        }
    }
}

impl Mood {
    /// 0 is calm, 1 is wild.
    pub fn strength(&self) -> f64 {
        self.strength
    }

    /// Where in the loop the fire is, from 0 to 1.
    pub fn moment(&self) -> f64 {
        self.moment
    }

    /// The fire takes its strength from this load, from 0 to 1, until it hears of another one.
    pub fn feel(&mut self, load: f64) {
        let aim = ((load - IDLE) / (BUSY - IDLE)).clamp(0.0, 1.0);
        if aim == 0.0 || aim == 1.0 || (aim - self.aim).abs() >= UNIMPORTANT {
            self.aim = aim;
        }
    }

    /// The fire burns as usual, whatever the PC does.
    pub fn relax(&mut self) {
        self.aim = NORMAL;
    }

    /// `seconds` since the last step.
    pub fn step(&mut self, seconds: f64) {
        let seconds = seconds.clamp(0.0, LONGEST_STEP);
        let is_rising = self.aim > self.strength;
        let time = if is_rising {
            RISE_SECONDS
        } else {
            CALM_SECONDS
        };
        self.strength += (self.aim - self.strength) * (1.0 - (-3.0 * seconds / time).exp());
        let between = |from: f64, to: f64, share: f64| from + (to - from) * share;
        let length = if self.strength < NORMAL {
            between(CALM_LOOP, NORMAL_LOOP, self.strength / NORMAL)
        } else {
            between(
                NORMAL_LOOP,
                WILD_LOOP,
                (self.strength - NORMAL) / (1.0 - NORMAL),
            )
        };
        self.moment = (self.moment + seconds / length) % 1.0;
    }
}
