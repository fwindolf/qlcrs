//! Which editor a function gets, and where on the page it stands.

use gpui_kit::*;
use qlcrs_core::{Function, FunctionId, FunctionKind};

use crate::functions::player::Player;
use crate::functions::scene::SceneEditor;
use crate::session::Session;
use crate::shared::name_field::NameField;

pub enum Editor {
    Scene(Entity<SceneEditor>),
    /// For everything that has no editor of its own yet.
    Other(Entity<Player>),
}

impl Editor {
    /// `is_shown` says whether the page is the one in front.
    pub fn open(
        session: Entity<Session>,
        id: FunctionId,
        function: &Function,
        is_shown: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        match function.kind {
            FunctionKind::Scene(_) => {
                Self::Scene(cx.new(|cx| SceneEditor::new(session, id, is_shown, window, cx)))
            }
            _ => Self::Other(cx.new(|cx| Player::new(session, id, window, cx))),
        }
    }

    /// Whether it can still show the function, which others may have replaced.
    pub fn fits(&self, function: &Function) -> bool {
        matches!(self, Self::Scene(_)) == function.scene().is_some()
    }

    pub fn name(&self, cx: &App) -> Entity<NameField> {
        match self {
            Self::Scene(editor) => editor.read(cx).name.clone(),
            Self::Other(player) => player.read(cx).name.clone(),
        }
    }

    /// Takes what is typed right now, before something depends on it.
    pub fn finish_typing(&self, cx: &mut App) {
        match self {
            Self::Scene(editor) => editor.update(cx, |editor, cx| editor.finish_typing(cx)),
            Self::Other(_) => self.name(cx).update(cx, |name, cx| name.finish(cx)),
        }
    }

    /// Ends what it shows on stage without a function.
    pub fn go_blind(&self, cx: &mut App) {
        if let Self::Scene(editor) = self {
            editor.update(cx, |editor, cx| editor.go_blind(cx));
        }
    }

    /// What is edited is only on stage as long as somebody sees the editor.
    pub fn show_on_stage(&self, is_shown: bool, cx: &mut App) {
        if let Self::Scene(editor) = self {
            editor.update(cx, |editor, cx| editor.show_on_stage(is_shown, cx));
        }
    }

    /// Below the list and not beside it, as in QLC+: faders need the whole width.
    pub fn is_below(&self) -> bool {
        matches!(self, Self::Scene(_))
    }

    pub fn view(&self) -> AnyView {
        match self {
            Self::Scene(editor) => editor.clone().into(),
            Self::Other(player) => player.clone().into(),
        }
    }
}
