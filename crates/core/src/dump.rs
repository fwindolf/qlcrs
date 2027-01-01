use std::collections::BTreeSet;

use crate::{
    Blend, ButtonAction, ChaserStep, Command, FixtureId, Function, FunctionId, FunctionKind, Scene,
    Show, SliderDrives, Speed, Tempo, Values, Widget, WidgetId, WidgetKind,
};

/// Keeps what is on stage in a scene, see [`Dump::commands`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dump {
    pub scene: FunctionId,
    /// The name of a new scene. `None` writes into the one that is there, whose other channels
    /// stay as they are.
    pub name: Option<String>,
    /// As positions in their fixture. `None` for all of them.
    pub channels: Option<BTreeSet<(FixtureId, u16)>>,
    /// Leaves out channels that are 0.
    pub only_lit: bool,
    /// Chasers that get the scene as their last step.
    pub chasers: BTreeSet<FunctionId>,
    /// Buttons and sliders that get the scene and its name. Those that start no function stay as
    /// they are. QLC+ renames them, although they never use the scene.
    pub widgets: BTreeSet<WidgetId>,
}

impl Dump {
    /// Whether it can give the widget a scene.
    pub fn fits(widget: &Widget) -> bool {
        started(&mut widget.clone()).is_some()
    }

    /// The edit that does it. `stage` is [`crate::Playback::stage_values`]. What is no longer in
    /// the show is left out. `None` if the scene is not there.
    pub fn commands(&self, show: &Show, stage: &Values) -> Option<Vec<Command>> {
        let mut function = match &self.name {
            Some(name) => Function {
                name: name.clone(),
                folder: String::new(),
                hidden: false,
                speed: Speed::default(),
                tempo: Tempo::default(),
                blend: Blend::default(),
                kind: FunctionKind::Scene(Scene::default()),
            },
            None => show.functions.get(&self.scene)?.clone(),
        };
        let FunctionKind::Scene(scene) = &mut function.kind else { return None };
        for (&fixture, channels) in stage {
            // Somebody may have edited the show since.
            let count = show.fixtures.get(&fixture).map_or(0, |it| show.channel_count(it));
            for (&channel, &value) in channels.iter().filter(|(at, _)| usize::from(**at) < count) {
                let is_chosen = |chosen: &BTreeSet<_>| chosen.contains(&(fixture, channel));
                if self.channels.as_ref().is_none_or(is_chosen) && (value > 0 || !self.only_lit) {
                    scene.values.entry(fixture).or_default().insert(channel, value);
                }
            }
        }
        let name = function.name.clone();
        let mut commands = vec![Command::PutFunction(self.scene, function)];
        for &id in &self.chasers {
            let Some(mut function) = show.functions.get(&id).cloned() else { continue };
            let FunctionKind::Chaser(chaser) = &mut function.kind else { continue };
            chaser.steps.push(ChaserStep {
                function: self.scene,
                speed: Speed::default(),
                note: String::new(),
            });
            commands.push(Command::PutFunction(id, function));
        }
        for &id in &self.widgets {
            let Some(mut widget) = show.console.get(&id).cloned() else { continue };
            let Some(function) = started(&mut widget) else { continue };
            *function = Some(self.scene);
            widget.caption.clone_from(&name);
            commands.push(Command::PutWidget(id, widget));
        }
        Some(commands)
    }
}

/// The function that a button or slider starts.
fn started(widget: &mut Widget) -> Option<&mut Option<FunctionId>> {
    match &mut widget.kind {
        WidgetKind::Button(button) => match &mut button.action {
            ButtonAction::Toggle { function, .. } | ButtonAction::Flash { function, .. } => {
                Some(function)
            }
            ButtonAction::Blackout | ButtonAction::StopAll { .. } => None,
        },
        WidgetKind::Slider(slider) => match &mut slider.drives {
            SliderDrives::Function { function, .. } => Some(function),
            SliderDrives::Level(_) | SliderDrives::Submaster { .. } | SliderDrives::GrandMaster => {
                None
            }
        },
        _ => None,
    }
}
