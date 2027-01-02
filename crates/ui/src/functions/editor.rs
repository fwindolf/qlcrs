//! Which editor a function gets, and where on the page it stands.

use gpui_kit::*;
use qlcrs_core::{Function, FunctionId, FunctionKind};

use crate::functions::collection::CollectionEditor;
use crate::functions::efx::EfxEditor;
use crate::functions::matrix::MatrixEditor;
use crate::functions::media::{MediaEditor, Medium};
use crate::functions::scene::{Edited, SceneEditor};
use crate::functions::script::ScriptEditor;
use crate::functions::show::ShowEditor;
use crate::functions::steps::StepsEditor;
use crate::session::Session;
use crate::shared::name_field::NameField;

pub enum Editor {
    Scene(Entity<SceneEditor>),
    Chaser(Entity<StepsEditor>),
    Sequence(Entity<StepsEditor>),
    Collection(Entity<CollectionEditor>),
    Matrix(Entity<MatrixEditor>),
    Efx(Entity<EfxEditor>),
    Script(Entity<ScriptEditor>),
    Sound(Entity<MediaEditor>),
    Video(Entity<MediaEditor>),
    Show(Entity<ShowEditor>),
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
                let edited = Edited::Scene(id);
                Self::Scene(cx.new(|cx| SceneEditor::new(session, edited, is_shown, window, cx)))
            }
            FunctionKind::Chaser(_) => {
                Self::Chaser(cx.new(|cx| StepsEditor::new(session, id, None, window, cx)))
            }
            FunctionKind::Sequence(_) => {
                let edited = Edited::Step { sequence: id, step: None };
                let of = session.clone();
                let values = cx.new(|cx| SceneEditor::new(of, edited, is_shown, window, cx));
                Self::Sequence(cx.new(|cx| StepsEditor::new(session, id, Some(values), window, cx)))
            }
            FunctionKind::Collection(_) => {
                Self::Collection(cx.new(|cx| CollectionEditor::new(session, id, window, cx)))
            }
            FunctionKind::Matrix(_) => {
                Self::Matrix(cx.new(|cx| MatrixEditor::new(session, id, is_shown, window, cx)))
            }
            FunctionKind::Efx(_) => {
                Self::Efx(cx.new(|cx| EfxEditor::new(session, id, is_shown, window, cx)))
            }
            FunctionKind::Script(_) => {
                Self::Script(cx.new(|cx| ScriptEditor::new(session, id, window, cx)))
            }
            FunctionKind::Audio(_) => {
                Self::Sound(cx.new(|cx| MediaEditor::new(session, id, Medium::Sound, window, cx)))
            }
            FunctionKind::Video(_) => {
                Self::Video(cx.new(|cx| MediaEditor::new(session, id, Medium::Video, window, cx)))
            }
            FunctionKind::Timeline(_) => {
                Self::Show(cx.new(|cx| ShowEditor::new(session, id, window, cx)))
            }
        }
    }

    /// Whether it can still show the function, which others may have replaced.
    pub fn fits(&self, function: &Function) -> bool {
        match function.kind {
            FunctionKind::Scene(_) => matches!(self, Self::Scene(_)),
            FunctionKind::Chaser(_) => matches!(self, Self::Chaser(_)),
            FunctionKind::Sequence(_) => matches!(self, Self::Sequence(_)),
            FunctionKind::Collection(_) => matches!(self, Self::Collection(_)),
            FunctionKind::Matrix(_) => matches!(self, Self::Matrix(_)),
            FunctionKind::Efx(_) => matches!(self, Self::Efx(_)),
            FunctionKind::Script(_) => matches!(self, Self::Script(_)),
            FunctionKind::Audio(_) => matches!(self, Self::Sound(_)),
            FunctionKind::Video(_) => matches!(self, Self::Video(_)),
            FunctionKind::Timeline(_) => matches!(self, Self::Show(_)),
        }
    }

    pub fn name(&self, cx: &App) -> Entity<NameField> {
        match self {
            Self::Scene(editor) => editor.read(cx).name.clone(),
            Self::Chaser(editor) | Self::Sequence(editor) => editor.read(cx).name.clone(),
            Self::Collection(editor) => editor.read(cx).name.clone(),
            Self::Matrix(editor) => editor.read(cx).name.clone(),
            Self::Efx(editor) => editor.read(cx).name.clone(),
            Self::Script(editor) => editor.read(cx).name.clone(),
            Self::Sound(editor) | Self::Video(editor) => editor.read(cx).name.clone(),
            Self::Show(editor) => editor.read(cx).name.clone(),
        }
    }

    /// Takes what is typed right now, before something depends on it.
    pub fn finish_typing(&self, cx: &mut App) {
        match self {
            Self::Scene(editor) => editor.update(cx, |editor, cx| editor.finish_typing(cx)),
            Self::Chaser(editor) | Self::Sequence(editor) => {
                editor.update(cx, |editor, cx| editor.finish_typing(cx));
            }
            Self::Matrix(editor) => editor.update(cx, |editor, cx| editor.finish_typing(cx)),
            Self::Efx(editor) => editor.update(cx, |editor, cx| editor.finish_typing(cx)),
            Self::Script(editor) => editor.update(cx, |editor, cx| editor.finish_typing(cx)),
            Self::Sound(editor) | Self::Video(editor) => {
                editor.update(cx, |editor, cx| editor.finish_typing(cx));
            }
            Self::Collection(_) | Self::Show(_) => {
                self.name(cx).update(cx, |name, cx| name.finish(cx));
            }
        }
    }

    /// The faders, if it has some.
    fn faders(&self, cx: &App) -> Option<Entity<SceneEditor>> {
        match self {
            Self::Scene(editor) => Some(editor.clone()),
            Self::Sequence(editor) => editor.read(cx).values.clone(),
            _ => None,
        }
    }

    /// Shows the next tab, if it has some with faders.
    pub fn turn_tab(&self, forward: bool, cx: &mut App) -> bool {
        let faders = self.faders(cx);
        faders.map(|it| it.update(cx, |it, cx| it.turn_tab(forward, cx))).is_some()
    }

    /// The fixtures of a scene in their colors, whatever it showed before.
    pub fn show_tiles(&self, cx: &mut App) {
        if let Self::Scene(editor) = self {
            editor.update(cx, |editor, cx| editor.show_tiles(cx));
        }
    }

    /// Ends what it shows on stage without a function.
    pub fn go_blind(&self, cx: &mut App) {
        if let Some(faders) = self.faders(cx) {
            faders.update(cx, |faders, cx| faders.go_blind(cx));
        }
    }

    /// What is edited is only on stage as long as somebody sees the editor.
    pub fn show_on_stage(&self, is_shown: bool, cx: &mut App) {
        if let Some(faders) = self.faders(cx) {
            faders.update(cx, |faders, cx| faders.show_on_stage(is_shown, cx));
        }
        match self {
            Self::Matrix(editor) => {
                editor.update(cx, |editor, cx| editor.show_on_page(is_shown, cx));
            }
            Self::Efx(editor) => editor.update(cx, |editor, cx| editor.show_on_page(is_shown, cx)),
            _ => {}
        }
    }

    /// Leaves out what only has room on a page of its own.
    pub fn stand_beside(&self, window: &mut Window, cx: &mut App) {
        match self {
            Self::Chaser(it) | Self::Sequence(it) => {
                it.update(cx, |it, cx| it.stand_beside(window, cx));
            }
            Self::Collection(it) => it.update(cx, |it, cx| it.stand_beside(window, cx)),
            Self::Matrix(it) => it.update(cx, |it, cx| it.stand_beside(window, cx)),
            Self::Efx(it) => it.update(cx, |it, cx| it.stand_beside(window, cx)),
            Self::Script(it) => it.update(cx, |it, cx| it.stand_beside(window, cx)),
            Self::Sound(it) | Self::Video(it) => {
                it.update(cx, |it, cx| it.stand_beside(window, cx));
            }
            Self::Scene(it) => it.update(cx, |it, cx| it.stand_beside(window, cx)),
            Self::Show(_) => {}
        }
    }

    /// What it does not show itself, because the page around has a place for it on the right.
    pub fn about(&self, window: &mut Window, cx: &mut App) -> Option<Vec<AnyElement>> {
        match self {
            Self::Scene(it) => it.update(cx, |it, cx| {
                it.has_inspector_elsewhere().then(|| it.inspector_parts(window, cx))
            }),
            Self::Chaser(it) | Self::Sequence(it) => {
                it.update(cx, |it, cx| it.has_cards.then(|| it.about_steps(window, cx)))
            }
            _ => None,
        }
    }

    /// The list of steps, if it has one.
    pub fn steps(&self) -> Option<&Entity<StepsEditor>> {
        match self {
            Self::Chaser(editor) | Self::Sequence(editor) => Some(editor),
            _ => None,
        }
    }

    pub fn beside(&self) -> Option<AnyView> {
        match self {
            Self::Scene(_) => None,
            Self::Chaser(editor) | Self::Sequence(editor) => Some(editor.clone().into()),
            Self::Collection(editor) => Some(editor.clone().into()),
            Self::Matrix(editor) => Some(editor.clone().into()),
            Self::Efx(editor) => Some(editor.clone().into()),
            Self::Script(editor) => Some(editor.clone().into()),
            Self::Sound(editor) | Self::Video(editor) => Some(editor.clone().into()),
            Self::Show(editor) => Some(editor.clone().into()),
        }
    }

    /// Below the list and not beside it, as in QLC+: faders need the whole width.
    pub fn below(&self, cx: &App) -> Option<AnyView> {
        self.faders(cx).map(Into::into)
    }
}
