//! What the repository of QLC+ asks of a definition, which is more than it needs to work. This follows
//! `resources/fixtures/scripts/fixtures-tool.py` there.

use super::Needs;
use crate::{ChannelDef, ChannelGroup, FixtureDef, FixtureMode, Physical, Shows};

const CONNECTORS: [&str; 8] = [
    "3-pin",
    "5-pin",
    "3-pin and 5-pin",
    "3-pin IP65",
    "5-pin IP65",
    "3.5 mm stereo jack",
    "Wireless",
    "Other",
];

impl FixtureDef {
    /// What the developers of QLC+ would send back, in the order of the editor. It does not know which gobos they
    /// have, nor which colour they expect for a name.
    pub fn missing_for_qlc(&self) -> Vec<String> {
        let mut missing: Vec<_> = self.problems().iter().map(ToString::to_string).collect();
        if self.author.trim().is_empty() {
            missing.push("The author is missing.".into());
        } else if ["@", "://", "www"].iter().any(|it| self.author.contains(it)) {
            missing.push("The author must be a name, without an address.".into());
        }
        if self.kind.trim().is_empty() {
            missing.push("The type is missing.".into());
        }
        self.check_physical(&mut missing);
        self.channels.iter().for_each(|channel| channel.check(&mut missing));
        self.modes.iter().for_each(|mode| mode.check(&mut missing));
        missing
    }

    fn check_physical(&self, missing: &mut Vec<String>) {
        let Physical { beam_degrees, pan_degrees, tilt_degrees, .. } = self.physical;
        // One that turns without an end has no degrees.
        let turns = |group, presets: &[&str]| {
            let mut channels = self.channels.iter().filter(|it| it.group == group);
            channels.any(|it| it.preset.is_empty() || presets.contains(&&*it.preset))
        };
        let mut add = |is_missing: bool, what: &str| {
            missing.extend(is_missing.then(|| format!("Physical: {what}.")));
        };
        self.physical.check(&mut add);
        add(
            pan_degrees == 0
                && turns(ChannelGroup::Pan, &["PositionPan", "PositionPanFine", "PositionXAxis"]),
            "how far it pans is missing",
        );
        add(
            tilt_degrees == 0
                && turns(
                    ChannelGroup::Tilt,
                    &["PositionTilt", "PositionTiltFine", "PositionYAxis"],
                ),
            "how far it tilts is missing",
        );
        let zooms = self.channels.iter().any(|it| it.preset.starts_with("BeamZoom"));
        let (narrow, wide) = beam_degrees;
        add(zooms && (narrow == 0.0 || wide == 0.0), "the degrees of the zoom are missing");
    }
}

impl Physical {
    fn check(&self, add: &mut impl FnMut(bool, &str)) {
        let sizes = [self.width_mm, self.height_mm, self.depth_mm];
        add(sizes.contains(&0), "width, height or depth is missing");
        add(self.watts == 0, "the power consumption is missing");
        add(!CONNECTORS.contains(&&*self.connector), "the DMX connector is none that QLC+ knows");
    }
}

impl FixtureMode {
    fn check(&self, missing: &mut Vec<String>) {
        let mut add = |is_wrong: bool, what: &str| {
            missing.extend(is_wrong.then(|| format!("Mode {}: {what}.", self.name)));
        };
        add(
            self.name.to_lowercase().contains("mode"),
            "the word “mode” does not belong into its name",
        );
        add(self.heads.len() == 1, "a single head is not needed");
        let acts_on_itself = self.acts_on.iter().any(|(channel, other)| channel == other);
        add(acts_on_itself, "a channel acts on itself");
        if let Some(physical) = &self.physical {
            physical.check(&mut add);
        }
    }
}

impl ChannelDef {
    fn check(&self, missing: &mut Vec<String>) {
        // QLC+ knows what those do.
        if !self.preset.is_empty() {
            return;
        }
        let mut add = |what: String| missing.push(format!("Channel {}: {what}.", self.name));
        if !self.fine && self.name.contains("fine") {
            add("it is called fine, but is not the fine byte".into());
        }
        let mut ranges: Vec<_> = self.capabilities.iter().collect();
        ranges.sort_by_key(|it| it.min);
        let mut next = 0;
        for range in ranges {
            let (from, to) = (u16::from(range.min), u16::from(range.max));
            if from > next {
                add(format!("{next} to {} is not described", from - 1));
            }
            if range.name.trim().is_empty() {
                add(format!("{from} to {to} has no description"));
            }
            let colours = match &range.shows {
                Some(Shows::Colour(_, second)) => 1 + usize::from(second.is_some()),
                _ => 0,
            };
            let needed = match range.needs() {
                Needs::Colour => 1,
                Needs::Colours => 2,
                _ => 0,
            };
            if colours < needed {
                add(format!("{from} to {to} has no colour"));
            }
            if let Some(Shows::Picture(path)) = &range.shows
                && (path.starts_with('/') || path.contains(':'))
            {
                add(format!("the picture for {from} to {to} is not one of QLC+"));
            }
            next = next.max(to + 1);
        }
        if next < 256 {
            add(format!("{next} to 255 is not described"));
        }
    }
}
