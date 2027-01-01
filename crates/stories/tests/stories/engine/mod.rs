//! Stories through the engine as clients use it: edits, actions and the DMX values that come out.
//! Time passes in ticks, so that they do not depend on the speed of the computer.

pub mod connections;
mod desk;
mod devices;
mod fixtures;
mod functions;
mod media;
mod patterns;
mod project;
mod scenes;
mod scripts;
mod shows;
mod stage;
mod widgets;

use crate::Test;

pub fn tests() -> Vec<Test> {
    [
        project::tests(),
        fixtures::tests(),
        functions::tests(),
        scenes::tests(),
        patterns::tests(),
        media::tests(),
        scripts::tests(),
        shows::tests(),
        widgets::tests(),
        connections::tests(),
        devices::tests(),
        desk::tests(),
    ]
    .into_iter()
    .flatten()
    .collect()
}
