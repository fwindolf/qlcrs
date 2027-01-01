use qlcrs_core::{
    Cue, CueStack, CueStackId, DmxChannel, FOREVER, LiveAction, Show, SimpleDeskAction, Speed,
    UNIVERSE_SIZE,
};

use crate::console::Random;
use crate::{Error, Step, Timed, choose_functions};

const USES: usize = 150;
const PAUSE: usize = 5;
/// How many of the functions play below, one after the other.
const FUNCTIONS: usize = 15;

const STACKS: u32 = 4;
const CUES: usize = 4;
/// So few channels that the cues share many of them.
const CHANNELS: usize = 24;

/// Hardly any public show has cues that fade.
pub fn add_cues(show: &mut Show) {
    let channels = channels(show);
    if channels.is_empty() {
        return;
    }
    let mut random = Random(2);
    let shared: Vec<_> = (0..CHANNELS).map(|_| channels[random.below(channels.len())]).collect();
    for id in 0..STACKS {
        let mut time = || [0, 30, 100, 700][random.below(4)];
        let mut speed = || Speed { fade_in: time(), fade_out: time(), duration: FOREVER };
        let mut added = CueStack { speed: speed(), cues: Vec::new() };
        added.cues.extend((0..CUES).map(|_| Cue { speed: speed(), ..Cue::default() }));
        for cue in &mut added.cues {
            cue.values = (0..CHANNELS / 3)
                .map(|_| (shared[random.below(CHANNELS)], random.below(256) as u8))
                .collect();
        }
        show.cue_stacks.insert(CueStackId(id), added);
    }
}

fn channels(show: &Show) -> Vec<DmxChannel> {
    let mut channels = Vec::new();
    for fixture in show.fixtures.values() {
        let count = show.channel_count(fixture) as u16;
        let last = (fixture.address + count).min(UNIVERSE_SIZE as u16);
        channels.extend((fixture.address..last).map(|at| DmxChannel::new(fixture.universe, at)));
        // One that may have no fixture.
        if usize::from(last) < UNIVERSE_SIZE {
            channels.push(DmxChannel::new(fixture.universe, last));
        }
    }
    channels
}

/// Uses Simple Desk in a random order that is the same in every run. Also returns how many things it
/// can use.
pub fn choose_steps(show: &Show, qlc4: bool) -> (usize, Vec<Timed>) {
    let channels = channels(show);
    let stacks: Vec<CueStackId> = show
        .cue_stacks
        .iter()
        .filter(|(_, stack)| !stack.cues.is_empty())
        .map(|(id, _)| *id)
        .collect();
    if channels.is_empty() {
        return (0, Vec::new());
    }

    let mut random = Random(1);
    let mut steps = Vec::new();
    let functions = choose_functions(show, qlc4);
    let every = functions.len().div_ceil(FUNCTIONS).max(1);
    let length = USES * PAUSE / FUNCTIONS;
    for (index, id) in functions.iter().step_by(every).enumerate() {
        steps.push((index * length, Step::Live(LiveAction::Start(*id))));
        steps.push(((index + 2) * length, Step::Live(LiveAction::Stop(*id))));
    }

    let mut held = Vec::new();
    // QLC+ shows nothing for the flash of a playback that runs, and then ends it.
    let mut runs = vec![false; stacks.len()];
    for use_ in 0..USES {
        let at = (use_ + 1) * PAUSE;
        let mut add = |after, action| steps.push((at + after, Step::SimpleDesk(action)));
        if stacks.is_empty() || random.below(2) == 0 {
            match random.below(8) {
                0 => {
                    let universe = channels[random.below(channels.len())].universe();
                    held.retain(|channel: &DmxChannel| channel.universe() != universe);
                    add(0, SimpleDeskAction::ResetUniverse(universe as u16));
                }
                1..3 if !held.is_empty() => {
                    add(0, SimpleDeskAction::Reset(held.swap_remove(random.below(held.len()))));
                }
                _ => {
                    let mut channel = || channels[random.below(channels.len())];
                    let chosen = [channel(), channel(), channel()];
                    held.retain(|channel| !chosen.contains(channel));
                    let values = chosen.map(|channel| (channel, random.below(256) as u8)).into();
                    add(0, SimpleDeskAction::Set(values));
                    held.extend(std::collections::BTreeSet::from(chosen));
                }
            }
            continue;
        }
        let index = random.below(stacks.len());
        let id = stacks[index];
        match random.below(8) {
            0..3 => add(0, SimpleDeskAction::NextCue(id)),
            3 => add(0, SimpleDeskAction::PreviousCue(id)),
            4 => {
                add(0, SimpleDeskAction::StopCues(id));
                runs[index] = false;
                continue;
            }
            5.. if !runs[index] => {
                add(0, SimpleDeskAction::Flash(id, true));
                add(1, SimpleDeskAction::Flash(id, false));
                // While it still fades out.
                add(2, SimpleDeskAction::Flash(id, true));
                add(PAUSE - 1, SimpleDeskAction::Flash(id, false));
                continue;
            }
            _ => {
                let level = [0, 40, 128, 255][random.below(4)];
                add(0, SimpleDeskAction::MovePlayback(id, level));
                runs[index] = level > 0;
                continue;
            }
        }
        runs[index] = true;
    }
    (channels.len() + stacks.len(), steps)
}

/// What the reference program calls it.
pub fn arguments(action: &SimpleDeskAction) -> Result<Vec<String>, Error> {
    let one = match action {
        SimpleDeskAction::Set(values) => {
            let set = values.iter().map(|(channel, value)| format!("set:{}:{value}", channel.0));
            return Ok(set.map(|text| format!("simpledesk:{text}")).collect());
        }
        SimpleDeskAction::Reset(channel) => format!("reset:{}", channel.0),
        SimpleDeskAction::ResetUniverse(universe) => format!("universe:{universe}"),
        SimpleDeskAction::NextCue(id) => format!("next:{}", id.0),
        SimpleDeskAction::PreviousCue(id) => format!("previous:{}", id.0),
        SimpleDeskAction::StopCues(id) => format!("stop:{}", id.0),
        SimpleDeskAction::MovePlayback(id, level) => format!("level:{}:{level}", id.0),
        SimpleDeskAction::Flash(id, on) => format!("flash:{}:{}", id.0, u8::from(*on)),
        other => return Err(format!("the reference cannot do {other:?}").into()),
    };
    Ok(vec![format!("simpledesk:{one}")])
}
